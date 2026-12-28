// Пульт Likdom — лёгкий лаунчер программ для Windows на чистом Rust.
// Окно: tao, интерфейс: системный WebView2 через wry. HTML/CSS/JS вшиты в .exe.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use std::ffi::{c_void, OsStr};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use wry::http::{header::CONTENT_TYPE, Request, Response};
use wry::{WebContext, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const ORIGIN: &str = "http://likdom.localhost/";
const SW_SHOWNORMAL: i32 = 1;

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
}

/// События, которые Rust отправляет обратно в интерфейс.
enum UserEvent {
    Js(String),
    /// Новая версия запущена — закрываемся.
    Exit,
}

/// Команды из JavaScript: window.ipc.postMessage(JSON.stringify({cmd: ...}))
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Cmd {
    /// version — отметка apps.json, с которой окно загрузило список (см. apps_version).
    Save { apps: Value, version: String },
    Launch { path: String },
    Open { path: String },
    /// «Завершить полностью»: путь обязан быть в apps.json, имя процесса из IPC не принимается.
    Kill { path: String },
    /// «Проверка на майнеры»: завершить процесс по PID — только если он в последнем списке подозрительных.
    KillPid { pid: u32 },
    /// Убрать со стола ярлыки, которые Пульт уже скопировал к себе (список хранит Rust, пути из IPC не принимаются).
    TidyDesktop { remove: bool },
    /// Новые ярлыки со стола разобраны: больше их не предлагать (какие именно — помнит Rust).
    DesktopSeen,
    /// «Проверить обновления»: только спросить GitHub, ничего не скачивать и не ставить.
    CheckUpdate,
    /// «Обновить»: скачать новую версию с GitHub и перезапуститься.
    Update,
}

mod desktop;
mod guard;
mod icon;
mod installed;
mod miners;
mod procs;
mod stats;
mod sysinfo;
mod categorize;
mod sign;
mod single;
mod specs;
mod update;
mod win;
use procs::{kill_target, status_json, target_for, KillReport};

/// Запись программы из apps.json по точному пути. Запуск, папка и закрытие принимают только такие пути.
fn app_entry(base: &Path, path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(base.join("apps.json")).map_err(|e| format!("apps.json не читается: {e}"))?;
    let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    apps.into_iter()
        .find(|a| a.get("path").and_then(Value::as_str) == Some(path))
        .ok_or_else(|| "такой программы нет в apps.json".into())
}

/// Запуск «Завершить полностью» в отдельном потоке: окно не зависает, пока процессы закрываются.
fn start_kill(base: &Path, path: &str, proxy: &EventLoopProxy<UserEvent>) -> Result<(), String> {
    let app = app_entry(base, path)?;
    let target = target_for(&app).ok_or("для этой программы нельзя определить процесс")?;
    if !target.killable {
        return Err("эту программу Пульт не закрывает принудительно (защищённый процесс)".into());
    }
    let proxy = proxy.clone();
    let path = path.to_owned();
    std::thread::spawn(move || {
        let KillReport { found, remaining, denied, elevated, cancelled } = kill_target(&target);
        let payload = serde_json::json!({ "path": path, "found": found, "remaining": remaining, "denied": denied, "elevated": elevated, "cancelled": cancelled });
        let _ = proxy.send_event(UserEvent::Js(format!("window.killDone({payload})")));
    });
    Ok(())
}

/// Завершение подозрительного процесса из «Проверки на майнеры» в отдельном потоке.
fn start_kill_pid(pid: u32, proxy: &EventLoopProxy<UserEvent>) -> Result<(), String> {
    if !sysinfo::flagged_pid(pid) {
        return Err("этого процесса нет в списке подозрительных".into());
    }
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        let KillReport { found, remaining, denied, elevated, cancelled } = procs::kill_pid(pid);
        let payload = serde_json::json!({ "pid": pid, "found": found, "remaining": remaining, "denied": denied, "elevated": elevated, "cancelled": cancelled });
        let _ = proxy.send_event(UserEvent::Js(format!("window.pidKillDone({payload})")));
    });
    Ok(())
}

/// Папка, где лежит likdom-hub.exe (рядом apps.json и icons/).
fn base_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Строка → UTF-16 с завершающим нулём для WinAPI.
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Путь допустим, только если в нём нет NUL/управляющих символов и файл реально существует.
fn checked_path(path: &str) -> io::Result<&Path> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "недопустимые символы в пути"));
    }
    let p = Path::new(path);
    if !p.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "файл не найден"));
    }
    Ok(p)
}

/// Список программ + поле exists (есть ли файл на диске).
fn read_apps(base: &Path) -> Result<Vec<Value>, String> {
    let text = match std::fs::read_to_string(base.join("apps.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| e.to_string())?;
    if apps.iter().any(|a| !a.is_object()) {
        return Err("некорректная запись программы".into());
    }
    Ok(apps)
}

fn apps_json(base: &Path) -> Result<Vec<u8>, String> {
    let mut apps = read_apps(base)?;
    for app in apps.iter_mut() {
        let exists = app
            .get("path")
            .and_then(Value::as_str)
            .map(|p| !p.chars().any(char::is_control) && Path::new(p).exists() && procs::lnk_target_missing(Path::new(p)).is_none())
            .unwrap_or(false);
        if let Some(obj) = app.as_object_mut() {
            obj.insert("exists".into(), Value::Bool(exists));
        }
    }
    serde_json::to_vec(&apps).map_err(|e| e.to_string())
}

/// Отметка версии apps.json: время изменения (нс) и размер. Нет файла — "0-0".
fn apps_version(base: &Path) -> String {
    let Ok(m) = std::fs::metadata(base.join("apps.json")) else { return "0-0".into() };
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    format!("{t}-{}", m.len())
}

/// «C%3A%5C…» → «C:\…» (адрес собирает encodeURIComponent).
fn percent_decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        out.push(if b == b'%' {
            let d = |c: Option<u8>| (c? as char).to_digit(16);
            (d(it.next())? * 16 + d(it.next())?) as u8
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}

/// Имя иконки: только [A-Za-z0-9._-], расширение .png, без "..".
fn safe_icon_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.to_ascii_lowercase().ends_with(".png")
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

fn read_icon(base: &Path, name: &str) -> Option<Vec<u8>> {
    if !safe_icon_name(name) {
        return None;
    }
    let dir = base.join("icons").canonicalize().ok()?;
    let file = dir.join(name).canonicalize().ok()?;
    if !file.starts_with(&dir) {
        return None;
    }
    std::fs::read(file).ok()
}

fn reply(base: &Path, path: &str) -> Response<Cow<'static, [u8]>> {
    let (status, mime, body) = route(base, path);
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

/// Отдаём интерфейсу страницу, данные и иконки по адресу http://likdom.localhost/...
fn route(base: &Path, path: &str) -> (u16, &'static str, Vec<u8>) {
    match path {
        "/" | "/index.html" => (200, "text/html; charset=utf-8", INDEX_HTML.as_bytes().to_vec()),
        "/api/apps" => match apps_json(base) {
            Ok(data) => (200, "application/json; charset=utf-8", data),
            Err(_) => (500, "text/plain", b"Invalid apps.json".to_vec()),
        },
        "/apps-version" => (200, "text/plain; charset=utf-8", apps_version(base).into_bytes()),
        "/status.json" => (200, "application/json; charset=utf-8", status_json(base)),
        "/system-specs.json" => (200, "application/json; charset=utf-8", sysinfo::specs_json()),
        "/system-live.json" => (200, "application/json; charset=utf-8", sysinfo::live_json()),
        "/miners.json" => (200, "application/json; charset=utf-8", sysinfo::miners_json()),
        "/update.json" => (200, "application/json; charset=utf-8", update::status_json()),
        "/stats.json" => (200, "application/json; charset=utf-8", stats::stats_json()),
        "/installed.json" | "/installed-refresh.json" => {
            let mut v = sysinfo::installed_json(path == "/installed-refresh.json");
            if let Some(d) = v.get_mut("data") {
                categorize::annotate(d);
            }
            (200, "application/json; charset=utf-8", serde_json::to_vec(&v).unwrap_or_default())
        }
        "/desktop-new.json" => (200, "application/json; charset=utf-8", serde_json::to_vec(&desktop::new_links(base, &desktop::dirs())).unwrap_or_default()),
        // Иконку берём только у программ из списка.
        p if p.starts_with("/appicon/") => match percent_decode(&p["/appicon/".len()..]).filter(|p| app_entry(base, p).is_ok()).and_then(|p| icon::for_path(&p)) {
            Some(bytes) => (200, "image/bmp", bytes),
            None => (404, "text/plain", Vec::new()),
        },
        p if p.starts_with("/icons/") => match read_icon(base, &p["/icons/".len()..]) {
            Some(bytes) => (200, "image/png", bytes),
            None => (404, "text/plain", Vec::new()),
        },
        _ => (404, "text/plain", Vec::new()),
    }
}

/// Сохраняем apps.json атомарно: сначала apps.json.tmp, потом замена.
/// Если файл изменился после загрузки окна (его дописала другая программа), отказываем —
/// иначе устаревший список сотрёт чужие записи. Возвращаем новую отметку версии.
fn save_apps(base: &Path, mut apps: Value, version: &str) -> Result<(String, usize), String> {
    if apps_version(base) != version {
        return Err("список программ изменили в другом месте. Окно уже подхватывает новый список — повторите правку".into());
    }
    read_apps(base)?; // Не затирать повреждённый или недоступный файл.
    let list = apps.as_array_mut().ok_or("ожидался массив программ")?;
    for app in list.iter_mut() {
        if let Some(obj) = app.as_object_mut() {
            obj.remove("exists");
        }
    }
    let copied = desktop::adopt(base, list, &desktop::dirs());
    let text = serde_json::to_string_pretty(&apps).map_err(|e| e.to_string())?;
    let tmp = base.join("apps.json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, base.join("apps.json")).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    let n = copied.len();
    desktop::remember(copied);
    Ok((apps_version(base), n))
}

/// Запуск .exe / .lnk / документа или открытие папки через ShellExecuteW — без cmd и без разбора строки оболочкой.
fn launch(path: &str) -> io::Result<()> {
    let p = checked_path(path)?;
    if let Some(t) = procs::lnk_target_missing(p) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("ярлык ведёт на файл, которого больше нет: {t}")));
    }
    let op = wide(OsStr::new("open"));
    let file = wide(p.as_os_str());
    // Для папки рабочий каталог не нужен (Проводник откроет её сам); для файла — его папка.
    let dir = if p.is_dir() { None } else { p.parent().filter(|d| d.is_dir()).map(|d| wide(d.as_os_str())) };
    let dir_ptr = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    // SAFETY: все строки — валидные UTF-16 с завершающим нулём и живут до конца вызова.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), dir_ptr, SW_SHOWNORMAL)
    };
    if code <= 32 {
        return Err(io::Error::other(format!("ShellExecuteW вернул код {code}")));
    }
    Ok(())
}

/// Показать файл в Проводнике. Аргумент передаётся через .arg() — без оболочки.
fn open_folder(path: &str) -> io::Result<()> {
    checked_path(path)?;
    std::process::Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn()
        .map(|_| ())
}

fn handle_ipc(base: &Path, body: &str, proxy: &EventLoopProxy<UserEvent>) -> Option<String> {
    let cmd: Cmd = match serde_json::from_str(body) {
        Ok(c) => c,
        Err(e) => return Some(format!("Ошибка команды: {e}")),
    };
    let result = match cmd {
        Cmd::Save { apps, version } => save_apps(base, apps, &version)
            .map(|(v, copied)| {
                let _ = proxy.send_event(UserEvent::Js(format!("window.appsSaved({},{copied})", serde_json::to_string(&v).unwrap_or_default())));
            })
            .map_err(|e| format!("Не удалось сохранить apps.json: {e}")),
        Cmd::Launch { path } => app_entry(base, &path)
            .and_then(|_| launch(&path).map_err(|e| e.to_string()))
            .map_err(|e| format!("Не удалось запустить: {e}")),
        Cmd::Open { path } => app_entry(base, &path)
            .and_then(|_| open_folder(&path).map_err(|e| e.to_string()))
            .map_err(|e| format!("Не удалось открыть папку: {e}")),
        Cmd::Kill { path } => start_kill(base, &path, proxy),
        Cmd::KillPid { pid } => start_kill_pid(pid, proxy),
        Cmd::DesktopSeen => desktop::mark_seen(base).map_err(|e| format!("Не удалось запомнить ярлыки стола: {e}")),
        Cmd::TidyDesktop { remove } => desktop::tidy(remove).map_err(|e| format!("Не удалось убрать ярлыки со стола: {e}")),
        Cmd::CheckUpdate => {
            update::check_now();
            Ok(())
        }
        Cmd::Update => update::install(proxy),
    };
    result.err()
}

fn main() -> wry::Result<()> {
    if !single::acquire() {
        return Ok(()); // панель уже открыта — её окно развёрнуто, вторую не запускаем
    }
    let base = base_dir();
    categorize::first_run(&base);
    sysinfo::start();
    stats::start(base.clone());
    update::start();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    guard::protect();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(single::TITLE)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(980.0, 600.0))
        .with_maximized(true)
        .with_theme(Some(Theme::Dark))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&event_loop)
        .expect("не удалось создать окно");
    guard::forward_to(window.hwnd());

    // Профиль WebView2 держим в %LOCALAPPDATA%\LikdomHub, а не рядом с .exe.
    let data_dir = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("LikdomHub").join("WebView2"))
        .unwrap_or_else(|| base.join("webview-data"));
    let mut web_context = WebContext::new(Some(data_dir));

    let proto_base = base.clone();
    let ipc_base = base.clone();
    let ipc_proxy = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_background_color((9, 11, 16, 255))
        .with_asynchronous_custom_protocol("likdom".into(), move |_id, request: Request<Vec<u8>>, responder| {
            let path = request.uri().path().to_string();
            // Иконки, состояние программ и показатели компьютера Windows иногда отдаёт секундами: ждём вне потока окна, иначе Пульт замирает и не закрывается.
            if path.starts_with("/appicon/") || matches!(path.as_str(), "/status.json" | "/system-live.json") {
                let base = proto_base.clone();
                std::thread::spawn(move || responder.respond(reply(&base, &path)));
            } else {
                responder.respond(reply(&proto_base, &path));
            }
        })
        // Внутри окна можно открыть только сам Пульт — внешние страницы не получат доступ к IPC.
        .with_navigation_handler(|url: String| url.starts_with(ORIGIN))
        // window.open и target=_blank: WebView2 по умолчанию открыл бы отдельное окно мимо navigation_handler.
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |request: Request<String>| {
            // Команды принимаем только от страницы самого Пульта.
            if !request.uri().to_string().starts_with(ORIGIN) {
                return;
            }
            if let Some(err) = handle_ipc(&ipc_base, request.body(), &ipc_proxy) {
                let js = format!("window.toast({})", serde_json::to_string(&err).unwrap_or_default());
                let _ = proxy.send_event(UserEvent::Js(js));
            }
        })
        .with_url(format!("{ORIGIN}index.html"))
        .build(&window)?;

    let mut webview = Some(webview);
    let mut minimized = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep_alive = (&window, &web_context);
        match event {
            // Выходим сами: ControlFlow::Exit tao теряет, если крестик нажали до появления страницы.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } | Event::UserEvent(UserEvent::Exit) => {
                drop(webview.take()); // закрыть страницу штатно, чтобы сохранились настройки
                std::process::exit(0);
            }
            // WebView2 сам не узнаёт, что окно свернули, и продолжает рисовать и опрашивать программы.
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } if window.is_minimized() != minimized => {
                minimized = !minimized;
                let _ = webview.as_ref().map(|w| w.set_visible(!minimized));
            }
            Event::UserEvent(UserEvent::Js(js)) => {
                let _ = webview.as_ref().map(|w| w.evaluate_script(&js));
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_address_is_decoded() {
        assert_eq!(percent_decode("C%3A%5C%D0%90%20b.lnk").as_deref(), Some("C:\\А b.lnk"));
        assert!(percent_decode("%4").is_none() && percent_decode("%zz").is_none() && percent_decode("%FF").is_none());
    }

    #[test]
    fn launch_and_open_accept_only_listed_paths() {
        let dir = std::env::temp_dir().join(format!("likdom-allow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("apps.json"), "\u{feff}[{\"name\":\"Блокнот\",\"path\":\"C:\\\\Windows\\\\notepad.exe\"}]").unwrap();
        assert!(app_entry(&dir, "C:\\Windows\\notepad.exe").is_ok());
        assert!(app_entry(&dir, "C:\\Windows\\System32\\cmd.exe").is_err(), "чужой путь");
        assert!(app_entry(&dir, "c:\\windows\\notepad.exe").is_err(), "только точное совпадение");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_apps_are_protected_until_repaired() {
        let dir = std::env::temp_dir().join(format!("likdom-invalid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("apps.json");
        assert_eq!(route(&dir, "/api/apps").0, 200);
        for bad in ["[", "{}", "[null]", ""] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(route(&dir, "/api/apps").0, 500);
            assert!(save_apps(&dir, serde_json::json!([]), &apps_version(&dir)).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
        }
        std::fs::write(&file, "\u{feff}[]").unwrap();
        assert_eq!(route(&dir, "/api/apps").0, 200);
        assert!(save_apps(&dir, serde_json::json!([]), &apps_version(&dir)).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_refuses_when_file_changed_since_load() {
        let dir = std::env::temp_dir().join(format!("likdom-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(apps_version(&dir), "0-0", "нет файла");
        std::fs::write(dir.join("apps.json"), "[{\"name\":\"A\",\"path\":\"a\"}]").unwrap();
        let loaded = apps_version(&dir);
        assert_eq!(apps_version(&dir), loaded, "отметка стабильна без изменений");
        // Другая программа дописала карточку после загрузки окна.
        std::fs::write(dir.join("apps.json"), "[{\"name\":\"A\",\"path\":\"a\"},{\"name\":\"Планер\",\"path\":\"b\"}]").unwrap();
        let changed = apps_version(&dir);
        assert_ne!(changed, loaded, "отметка меняется при дописывании");
        let stale = serde_json::json!([{ "name": "A", "path": "a", "notes": "x" }]);
        assert!(save_apps(&dir, stale.clone(), &loaded).is_err(), "устаревший список не пишется");
        assert!(std::fs::read_to_string(dir.join("apps.json")).unwrap().contains("Планер"), "чужая запись цела");
        // Со свежей отметкой сохранение проходит и возвращает новую отметку.
        let fresh = serde_json::json!([{ "name": "A", "path": "a", "exists": true }, { "name": "Планер", "path": "b" }]);
        let (v, _) = save_apps(&dir, fresh, &changed).unwrap();
        assert_eq!(v, apps_version(&dir));
        let text = std::fs::read_to_string(dir.join("apps.json")).unwrap();
        assert!(text.contains("Планер") && !text.contains("exists"));
        assert!(save_apps(&dir, stale, &changed).is_err(), "старая отметка после своей записи уже не годится");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
