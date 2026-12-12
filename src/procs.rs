// Живой статус «Запущена» и «Завершить полностью».
// Только WinAPI через FFI: никаких tasklist/powershell, поэтому нет мигающих консольных окон.
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

const TH32CS_SNAPPROCESS: u32 = 2;
const PROCESS_TERMINATE: u32 = 1;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const WM_CLOSE: u32 = 0x10;
const ERROR_ACCESS_DENIED: u32 = 5;

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(process: *mut c_void, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
    fn GetLastError() -> u32;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
}

#[repr(C)]
struct ShellExecuteInfoW {
    cb_size: u32,
    f_mask: u32,
    hwnd: *mut c_void,
    lp_verb: *const u16,
    lp_file: *const u16,
    lp_parameters: *const u16,
    lp_directory: *const u16,
    n_show: i32,
    h_inst_app: *mut c_void,
    lp_id_list: *mut c_void,
    lp_class: *const u16,
    hkey_class: *mut c_void,
    dw_hot_key: u32,
    h_icon: *mut c_void,
    h_process: *mut c_void,
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
    fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
}

/// Общие «хосты»: по ним нельзя судить, что запущена именно эта программа, и закрывать их нельзя.
const HOSTS: &[&str] = &[
    "explorer.exe", "likdom-hub.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "python.exe", "pythonw.exe",
    "conhost.exe", "wscript.exe", "cscript.exe", "mshta.exe", "rundll32.exe", "svchost.exe", "msiexec.exe",
];
/// Статус показываем, но принудительно не закрываем (антивирус и менеджер паролей).
const PROTECTED: &[&str] = &["avp.exe", "avpui.exe", "kpm.exe"];

#[derive(Debug, Clone, PartialEq)]
pub enum Matcher {
    /// Имя .exe и (если известен) полный путь, всё в нижнем регистре.
    Exe { name: String, path: Option<String> },
    /// Приложение из Microsoft Store (MSIX): имя пакета и ID издателя из AUMID.
    Package { name: String, publisher: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub matcher: Matcher,
    pub killable: bool,
}

pub struct KillReport {
    pub found: usize,
    pub remaining: usize,
    pub denied: usize,
    /// Часть процессов закрыта через запрос прав администратора (UAC).
    pub elevated: bool,
    /// Пользователь нажал «Нет» в окне UAC.
    pub cancelled: bool,
}

struct Proc {
    pid: u32,
    name: String,
}

fn snapshot() -> Vec<Proc> {
    let mut out = Vec::new();
    // SAFETY: стандартный обход Toolhelp-снимка; структура инициализирована нулями с верным dwSize.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 || snap == 0 {
            return out;
        }
        let mut e: ProcessEntry32W = std::mem::zeroed();
        e.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(e.sz_exe_file.len());
            out.push(Proc { pid: e.th32_process_id, name: String::from_utf16_lossy(&e.sz_exe_file[..len]).to_lowercase() });
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap as *mut c_void);
    }
    out
}

/// Полный путь к .exe процесса (нижний регистр); None, если доступ закрыт.
fn image_path(pid: u32) -> Option<String> {
    // SAFETY: хэндл закрывается, буфер достаточного размера.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..size as usize]).to_lowercase())
    }
}

/// Пакет Store лежит в ...\windowsapps\<Имя>_<версия>_<арх>__<издатель>\...
fn package_matches(path: &str, name: &str, publisher: &str) -> bool {
    let Some(i) = path.find("\\windowsapps\\") else { return false };
    let rest = &path[i + "\\windowsapps\\".len()..];
    let comp = rest.split('\\').next().unwrap_or("");
    comp.starts_with(&format!("{name}_")) && comp.ends_with(&format!("__{publisher}"))
}

fn matches(m: &Matcher, p: &Proc, paths: &mut HashMap<u32, Option<String>>) -> bool {
    match m {
        Matcher::Exe { name, path } => {
            if &p.name != name {
                return false;
            }
            match path {
                None => true,
                Some(want) => match paths.entry(p.pid).or_insert_with(|| image_path(p.pid)) {
                    Some(have) => have == want,
                    None => true, // путь не прочитать (чужие права) — полагаемся на имя
                },
            }
        }
        Matcher::Package { name, publisher } => paths
            .entry(p.pid)
            .or_insert_with(|| image_path(p.pid))
            .as_deref()
            .is_some_and(|pp| package_matches(pp, name, publisher)),
    }
}

fn matching_pids(m: &Matcher, procs: &[Proc]) -> Vec<u32> {
    let me = std::process::id();
    let mut paths = HashMap::new();
    procs.iter().filter(|p| p.pid != me && p.pid != 0 && matches(m, p, &mut paths)).map(|p| p.pid).collect()
}

// ---------- ярлыки .lnk ----------

#[derive(Clone, Debug, PartialEq)]
enum LnkInfo {
    Target(String),
    /// AUMID вида Имя_издатель!Приложение → (имя, издатель)
    Aumid(String, String),
}

type VtFn = usize;

/// Цель ярлыка через IShellLinkW (GetPath). Для ярлыков Store путь пустой.
fn lnk_target_com(lnk: &Path) -> Option<String> {
    let clsid = Guid { d1: 0x0002_1401, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
    let iid_link = Guid { d1: 0x0002_14F9, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
    let iid_file = Guid { d1: 0x0000_010B, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
    let wpath = super::wide(lnk.as_os_str());
    // SAFETY: ручной вызов COM через vtable; все указатели живут до конца вызовов, объекты освобождаются.
    unsafe {
        // Поток уже мог быть инициализирован (S_FALSE / другая модель) — COM остаётся пригодным.
        CoInitializeEx(std::ptr::null_mut(), 2);
        let mut link: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(&clsid, std::ptr::null_mut(), 1, &iid_link, &mut link) < 0 || link.is_null() {
            return None;
        }
        let vt = |o: *mut c_void, i: usize| -> VtFn { *(*(o as *const *const VtFn)).add(i) };
        let release = |o: *mut c_void| {
            let f: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vt(o, 2));
            f(o);
        };
        let mut file: *mut c_void = std::ptr::null_mut();
        let qi: extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 = std::mem::transmute(vt(link, 0));
        if qi(link, &iid_file, &mut file) < 0 || file.is_null() {
            release(link);
            return None;
        }
        let load: extern "system" fn(*mut c_void, *const u16, u32) -> i32 = std::mem::transmute(vt(file, 5));
        let mut result = None;
        if load(file, wpath.as_ptr(), 0) >= 0 {
            let get_path: extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32 =
                std::mem::transmute(vt(link, 3));
            let mut buf = [0u16; 1024];
            if get_path(link, buf.as_mut_ptr(), buf.len() as i32, std::ptr::null_mut(), 0) >= 0 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
                if len > 0 {
                    result = Some(String::from_utf16_lossy(&buf[..len]));
                }
            }
        }
        release(file);
        release(link);
        result
    }
}

/// Ищем в байтах ярлыка строку AUMID (UTF-16): Имя_<13 символов издателя>!Приложение.
fn find_aumid(bytes: &[u8]) -> Option<(String, String)> {
    for start in 0..2 {
        let mut s = String::new();
        for ch in bytes[start..].chunks_exact(2) {
            let u = u16::from_le_bytes([ch[0], ch[1]]);
            s.push(if (0x20..0x7f).contains(&u) { u as u8 as char } else { '\n' });
        }
        for tok in s.split('\n') {
            let Some((fam, app)) = tok.split_once('!') else { continue };
            let Some((name, publisher)) = fam.rsplit_once('_') else { continue };
            let ok_pub = publisher.len() == 13 && publisher.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            let ok_name = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
            let ok_app = !app.is_empty() && app.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
            if ok_pub && ok_name && ok_app {
                return Some((name.to_lowercase(), publisher.to_lowercase()));
            }
        }
    }
    None
}

fn resolve_lnk(lnk: &Path) -> Option<LnkInfo> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Option<SystemTime>, Option<LnkInfo>)>>> = OnceLock::new();
    let key = lnk.to_string_lossy().to_lowercase();
    let mtime = std::fs::metadata(lnk).and_then(|m| m.modified()).ok();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((t, v)) = cache.lock().ok()?.get(&key) {
        if *t == mtime {
            return v.clone();
        }
    }
    let info = lnk_target_com(lnk)
        .map(LnkInfo::Target)
        .or_else(|| std::fs::read(lnk).ok().and_then(|b| find_aumid(&b)).map(|(n, p)| LnkInfo::Aumid(n, p)));
    if let Ok(mut c) = cache.lock() {
        c.insert(key, (mtime, info.clone()));
    }
    info
}

// ---------- цель для приложения из apps.json ----------

fn exe_target(path_or_name: &str) -> Option<Target> {
    let p = path_or_name.trim();
    if p.is_empty() || p.chars().any(char::is_control) {
        return None;
    }
    let lower = p.to_lowercase();
    let full = lower.contains('\\') || lower.contains('/');
    let file = Path::new(&lower).file_name()?.to_string_lossy().into_owned();
    let name = if file.ends_with(".exe") { file } else if full { return None } else { format!("{file}.exe") };
    if HOSTS.contains(&name.as_str()) {
        return None;
    }
    let path = full.then(|| lower.replace('/', "\\"));
    let in_windows = path.as_deref().is_some_and(|pp| {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
        pp.starts_with(&format!("{win}\\"))
    });
    let killable = !PROTECTED.contains(&name.as_str()) && !in_windows;
    Some(Target { matcher: Matcher::Exe { name, path }, killable })
}

/// Как узнать процесс программы: поле "process" (если задано) или цель .exe / ярлыка .lnk.
pub fn target_for(app: &Value) -> Option<Target> {
    if let Some(p) = app.get("process").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        return exe_target(p);
    }
    let path = app.get("path").and_then(Value::as_str)?;
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let p = Path::new(path);
    if p.is_dir() {
        return None;
    }
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("exe") => exe_target(path),
        Some("lnk") => match resolve_lnk(p)? {
            LnkInfo::Target(t) => exe_target(&t).filter(|_| t.to_lowercase().ends_with(".exe")),
            LnkInfo::Aumid(name, publisher) => Some(Target { matcher: Matcher::Package { name, publisher }, killable: true }),
        },
        _ => None,
    }
}

/// {"<путь из apps.json>": {"running": bool, "count": n, "killable": bool}, ...}
pub fn status_json(base: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(base.join("apps.json")).unwrap_or_else(|_| "[]".into());
    let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let procs = snapshot();
    let mut paths: HashMap<u32, Option<String>> = HashMap::new();
    let me = std::process::id();
    let mut out = Map::new();
    for app in &apps {
        let Some(path) = app.get("path").and_then(Value::as_str) else { continue };
        let (count, killable) = match target_for(app) {
            Some(t) => (
                procs.iter().filter(|p| p.pid != me && matches(&t.matcher, p, &mut paths)).count(),
                t.killable,
            ),
            None => (0, false),
        };
        out.insert(path.to_owned(), json!({ "running": count > 0, "count": count, "killable": killable && count > 0 }));
    }
    serde_json::to_vec(&Value::Object(out)).unwrap_or_else(|_| b"{}".to_vec())
}

// ---------- завершение ----------

extern "system" fn close_cb(hwnd: isize, lparam: isize) -> i32 {
    // SAFETY: lparam — указатель на Vec<u32>, который живёт всё время EnumWindows.
    unsafe {
        let pids = &*(lparam as *const Vec<u32>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pids.contains(&pid) {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
    1
}

fn terminate(pid: u32) -> Result<(), u32> {
    // SAFETY: хэндл открыт с правом TERMINATE и закрывается.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return Err(GetLastError());
        }
        let ok = TerminateProcess(h, 1);
        let err = if ok == 0 { GetLastError() } else { 0 };
        CloseHandle(h);
        if ok == 0 { Err(err) } else { Ok(()) }
    }
}

/// taskkill с правами администратора: аргументы строятся только из чисел (u32) — внедрить команду невозможно.
pub fn elevated_args(pids: &[u32]) -> String {
    let mut s = String::from("/F");
    for pid in pids.iter().filter(|&&p| p != 0 && p != std::process::id()) {
        s.push_str(&format!(" /PID {pid}"));
    }
    s
}

enum Elevated {
    Done,
    Cancelled,
    Failed,
}

/// Запускает %SystemRoot%\System32\taskkill.exe /F /PID … от имени администратора (окно UAC) и ждёт до 15 с.
fn elevated_taskkill(pids: &[u32]) -> Elevated {
    let args = elevated_args(pids);
    if args == "/F" {
        return Elevated::Failed;
    }
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let verb = w("runas");
    let file = w(&format!("{sys}\\System32\\taskkill.exe"));
    let params = w(&args);
    // SAFETY: структура обнулена, cbSize верный, строки UTF-16 с нулём живут до конца ожидания; хэндл закрывается.
    unsafe {
        let mut info: ShellExecuteInfoW = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<ShellExecuteInfoW>() as u32;
        info.f_mask = 0x0000_0040 | 0x0000_0400; // SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI
        info.lp_verb = verb.as_ptr();
        info.lp_file = file.as_ptr();
        info.lp_parameters = params.as_ptr();
        info.n_show = 0; // SW_HIDE
        if ShellExecuteExW(&mut info) == 0 {
            return if GetLastError() == 1223 { Elevated::Cancelled } else { Elevated::Failed };
        }
        if !info.h_process.is_null() {
            WaitForSingleObject(info.h_process, 15_000);
            CloseHandle(info.h_process);
        }
        Elevated::Done
    }
}

/// Сначала вежливо (WM_CLOSE окнам), через ~400 мс — TerminateProcess всем оставшимся процессам этой программы.
/// Если остались процессы, которым не хватило прав, — один запрос прав администратора через taskkill.
pub fn kill_target(t: &Target) -> KillReport {
    let none = KillReport { found: 0, remaining: 0, denied: 0, elevated: false, cancelled: false };
    if !t.killable {
        return none;
    }
    let pids = matching_pids(&t.matcher, &snapshot());
    if pids.is_empty() {
        return none;
    }
    // SAFETY: см. close_cb.
    unsafe {
        EnumWindows(close_cb, &pids as *const Vec<u32> as isize);
    }
    std::thread::sleep(Duration::from_millis(400));
    let mut denied = 0;
    let mut left = matching_pids(&t.matcher, &snapshot());
    for _ in 0..3 {
        denied = 0;
        for pid in &left {
            if terminate(*pid) == Err(ERROR_ACCESS_DENIED) {
                denied += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
        left = matching_pids(&t.matcher, &snapshot());
        if left.is_empty() {
            break;
        }
    }
    let (mut elevated, mut cancelled) = (false, false);
    if !left.is_empty() && denied > 0 {
        match elevated_taskkill(&left) {
            Elevated::Cancelled => cancelled = true,
            Elevated::Failed => {}
            Elevated::Done => {
                elevated = true;
                for _ in 0..8 {
                    left = matching_pids(&t.matcher, &snapshot());
                    if left.is_empty() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            }
        }
        left = matching_pids(&t.matcher, &snapshot());
    }
    KillReport {
        found: pids.len(),
        remaining: left.len(),
        denied: if left.is_empty() { 0 } else { denied },
        elevated: elevated && left.is_empty(),
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aumid_is_found_in_utf16() {
        let mut bytes = vec![1u8, 2, 3];
        for u in "Claude_pzs8sxrjxfjjc!Claude".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(find_aumid(&bytes), Some(("claude".into(), "pzs8sxrjxfjjc".into())));
        assert_eq!(find_aumid(b"nothing here"), None);
    }

    #[test]
    fn package_dir_matching() {
        let p = "c:\\program files\\windowsapps\\claude_19.9903.1.0_x64__pzs8sxrjxfjjc\\app\\claude.exe";
        assert!(package_matches(p, "claude", "pzs8sxrjxfjjc"));
        assert!(!package_matches(p, "claude", "other0000000a"));
        assert!(!package_matches("c:\\users\\x\\claude-code\\claude.exe", "claude", "pzs8sxrjxfjjc"));
        assert!(!package_matches("c:\\program files\\windowsapps\\openai.codexprimaryruntime_1_x64__3k8sg7r9htsxt\\a.exe", "openai.codex", "3k8sg7r9htsxt"));
    }

    #[test]
    fn hosts_and_protected() {
        for h in ["explorer.exe", "CMD.EXE", "pythonw.exe", "likdom-hub.exe", "svchost.exe"] {
            assert!(exe_target(&format!("C:\\x\\{h}")).is_none(), "{h}");
        }
        let kav = exe_target("C:\\Program Files (x86)\\Kaspersky Lab\\avpui.exe").unwrap();
        assert!(!kav.killable);
        assert!(!exe_target("C:\\Program Files\\x\\kpm.exe").unwrap().killable);
        assert!(!exe_target("C:\\Windows\\System32\\ping.exe").unwrap().killable);
        assert!(exe_target("C:\\Program Files\\Google\\Chrome\\chrome.exe").unwrap().killable);
        assert_eq!(exe_target("WINWORD").unwrap().matcher, Matcher::Exe { name: "winword.exe".into(), path: None });
        assert!(exe_target("C:\\folder\\not-exe.cmd").is_none());
    }

    /// Ручная проверка на реальном apps.json: cargo test live_dump -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_dump() {
        let base = std::path::PathBuf::from(std::env::var("LIKDOM_BASE").expect("LIKDOM_BASE"));
        let text = std::fs::read_to_string(base.join("apps.json")).unwrap();
        let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let st: Value = serde_json::from_slice(&status_json(&base)).unwrap();
        for a in &apps {
            let p = a["path"].as_str().unwrap();
            println!("{:32} {:60} {}", a["name"].as_str().unwrap_or(""), format!("{:?}", target_for(a).map(|t| (t.matcher, t.killable))), st[p]);
        }
    }

    #[test]
    fn elevated_args_are_numeric_only() {
        let a = elevated_args(&[1234, 56]);
        assert_eq!(a, "/F /PID 1234 /PID 56");
        assert!(a.bytes().all(|b| b.is_ascii_digit() || b" /PIDF".contains(&b)));
        assert_eq!(elevated_args(&[0, std::process::id()]), "/F");
    }

    #[test]
    fn directories_are_never_running() {
        let app = json!({"path": std::env::temp_dir().to_string_lossy()});
        assert!(target_for(&app).is_none());
    }

    #[test]
    fn detect_and_kill_benign_process() {
        // ping.exe — безобидная системная утилита; убиваем только процесс, который сами же запустили.
        let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let exe = format!("{sys}\\System32\\PING.EXE");
        let mut child = std::process::Command::new(&exe).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let mut t = target_for(&json!({"path": exe})).expect("target");
        assert!(!t.killable, "системные программы Windows не закрываются");
        assert_eq!(matching_pids(&t.matcher, &snapshot()).contains(&child.id()), true);
        t.killable = true; // в тесте разрешаем, чтобы проверить сам механизм
        let rep = kill_target(&t);
        assert!(rep.found >= 1);
        assert!(child.try_wait().unwrap().is_some(), "процесс должен завершиться");
        assert!(!matching_pids(&t.matcher, &snapshot()).contains(&child.id()));
    }
}
