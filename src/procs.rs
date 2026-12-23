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
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
    fn GetLastError() -> u32;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    fn GetProcessTimes(process: *mut c_void, created: *mut FileTime, exited: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GetProcessIoCounters(process: *mut c_void, counters: *mut IoCounters) -> i32;
    fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut ProcessMemoryCounters, size: u32) -> i32;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn ticks(self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_ops: u64,
    write_ops: u64,
    other_ops: u64,
    read_bytes: u64,
    write_bytes: u64,
    other_bytes: u64,
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set: usize,
    working_set: usize,
    quota_peak_paged: usize,
    quota_paged: usize,
    quota_peak_nonpaged: usize,
    quota_nonpaged: usize,
    pagefile: usize,
    peak_pagefile: usize,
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
    fn SHGetPropertyStoreForWindow(hwnd: isize, iid: *const Guid, out: *mut *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetWindow(hwnd: isize, cmd: u32) -> isize;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
    fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
    fn PropVariantClear(pv: *mut [u64; 3]) -> i32;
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
    /// Веб-приложение Chrome/Edge (ярлык chrome_proxy.exe --app-id=…): своего процесса нет,
    /// окно живёт в процессе браузера — узнаём его по AppUserModelID окна «…_crx_<app-id>…».
    WebApp { app_id: String },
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
pub fn image_path(pid: u32) -> Option<String> {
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
                    // При выходе Electron дочерний процесс ещё виден по имени,
                    // но путь уже недоступен. Одного имени недостаточно для UAC.
                    None => false,
                },
            }
        }
        Matcher::WebApp { .. } => false, // по окнам, см. pids_of
        Matcher::Package { name, publisher } => paths
            .entry(p.pid)
            .or_insert_with(|| image_path(p.pid))
            .as_deref()
            .is_some_and(|pp| package_matches(pp, name, publisher)),
    }
}

// Службы (сеанс 0) и приложения других пользователей не принадлежат карточке.
fn in_current_session(pid: u32) -> bool {
    let (mut current, mut other) = (0, 0);
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut current) != 0 && current != 0
            && ProcessIdToSessionId(pid, &mut other) != 0 && current == other
    }
}

// Процесс может оставаться в снимке после выхода, пока другой процесс держит дескриптор.
fn exited(pid: u32) -> bool {
    unsafe {
        let handle = OpenProcess(0x0010_0000, 0, pid); // SYNCHRONIZE
        if handle.is_null() {
            return GetLastError() == 87; // ERROR_INVALID_PARAMETER: PID уже отсутствует
        }
        let done = WaitForSingleObject(handle, 0) == 0;
        CloseHandle(handle);
        done
    }
}

fn matching_pids(m: &Matcher, procs: &[Proc]) -> Vec<u32> {
    let web = if matches!(m, Matcher::WebApp { .. }) { web_windows(procs) } else { Vec::new() };
    pids_of(m, procs, &mut HashMap::new(), &web)
}

/// PID программы: для веб-приложения — процессы браузера, у которых есть её окно; иначе — по имени/пути/пакету.
fn pids_of(m: &Matcher, procs: &[Proc], paths: &mut HashMap<u32, Option<String>>, web: &[(u32, String)]) -> Vec<u32> {
    if let Matcher::WebApp { app_id } = m {
        let mut v: Vec<u32> = web.iter().filter(|(_, aumid)| aumid_is_app(aumid, app_id)).map(|(p, _)| *p).collect();
        v.dedup();
        return v;
    }
    let me = std::process::id();
    procs.iter().filter(|p| p.pid != me && p.pid != 0 && matches(m, p, paths) && in_current_session(p.pid) && !exited(p.pid)).map(|p| p.pid).collect()
}

const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "yandex.exe", "browser.exe"];

extern "system" fn top_cb(hwnd: isize, lparam: isize) -> i32 {
    // SAFETY: lparam — указатель на Vec<(isize, u32)> вызывающего, жив всё время EnumWindows.
    unsafe {
        if IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, 4) == 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (*(lparam as *mut Vec<(isize, u32)>)).push((hwnd, pid));
        }
    }
    1
}

/// AppUserModelID окна (его задают Chrome/Edge окнам веб-приложений); None — не задан.
fn window_aumid(hwnd: isize) -> Option<String> {
    let iid_store = Guid { d1: 0x886D_8EEB, d2: 0x8CF2, d3: 0x4446, d4: [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99] };
    #[repr(C)]
    struct PropKey {
        fmtid: Guid,
        pid: u32,
    }
    let key = PropKey { fmtid: Guid { d1: 0x9F4C_2855, d2: 0x9F79, d3: 0x4B39, d4: [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3] }, pid: 5 };
    // SAFETY: ручной вызов IPropertyStore через vtable; PROPVARIANT (24 байта) очищается, объект освобождается.
    unsafe {
        let mut store: *mut c_void = std::ptr::null_mut();
        if SHGetPropertyStoreForWindow(hwnd, &iid_store, &mut store) < 0 || store.is_null() {
            return None;
        }
        let vt = |o: *mut c_void, i: usize| -> usize { *(*(o as *const *const usize)).add(i) };
        let get_value: extern "system" fn(*mut c_void, *const PropKey, *mut [u64; 3]) -> i32 = std::mem::transmute(vt(store, 5));
        let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vt(store, 2));
        let mut pv = [0u64; 3];
        let mut out = None;
        if get_value(store, &key, &mut pv) >= 0 && (pv[0] & 0xFFFF) == 31 && pv[1] != 0 {
            let p = pv[1] as *const u16;
            let mut n = 0;
            while *p.add(n) != 0 && n < 512 {
                n += 1;
            }
            out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).to_lowercase());
        }
        PropVariantClear(&mut pv);
        release(store);
        out
    }
}

/// Видимые окна браузеров с их AppUserModelID: (pid браузера, AUMID в нижнем регистре).
fn web_windows(procs: &[Proc]) -> Vec<(u32, String)> {
    let browsers: Vec<u32> = procs.iter().filter(|p| BROWSERS.contains(&p.name.as_str())).map(|p| p.pid).collect();
    if browsers.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<(isize, u32)> = Vec::new();
    // SAFETY: см. top_cb.
    unsafe {
        EnumWindows(top_cb, &mut all as *mut Vec<(isize, u32)> as isize);
    }
    all.into_iter()
        .filter(|(_, pid)| browsers.contains(pid))
        .filter_map(|(h, pid)| window_aumid(h).filter(|id| id.contains("_crx_")).map(|id| (pid, id)))
        .collect()
}

/// Chrome пишет в AUMID окна «…_crx_<id>», но длинный id сокращает: первые 10 символов + последние 16
/// (akpamiohjfcnimfljfndmaldlcfphjmp → akpamiohjf + jfndmaldlcfphjmp). Принимаем оба вида.
fn aumid_is_app(aumid: &str, app_id: &str) -> bool {
    aumid.split("_crx_").skip(1).any(|rest| {
        let t: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        t == app_id || (t.len() > 10 && t.len() < app_id.len() && app_id.starts_with(&t[..10]) && app_id.ends_with(&t[10..]))
    })
}

/// Ярлык веб-приложения: браузер (или его *_proxy.exe) с аргументом --app-id=<id>.
fn web_app_id(target: &str, args: &str) -> Option<String> {
    let file = Path::new(target).file_name()?.to_string_lossy().to_lowercase();
    let browser = file.ends_with("_proxy.exe") || BROWSERS.contains(&file.as_str());
    if !browser {
        return None;
    }
    let i = args.find("--app-id=")?;
    let id: String = args[i + "--app-id=".len()..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (id.len() >= 16).then(|| id.to_lowercase())
}

// ---------- ярлыки .lnk ----------

#[derive(Clone, Debug, PartialEq)]
enum LnkInfo {
    Target(String),
    /// Веб-приложение браузера: --app-id из аргументов ярлыка.
    WebApp(String),
    /// AUMID вида Имя_издатель!Приложение → (имя, издатель)
    Aumid(String, String),
}

type VtFn = usize;

/// Цель и аргументы ярлыка через IShellLinkW (GetPath, GetArguments). Для ярлыков Store путь пустой.
pub fn lnk_target_com(lnk: &Path) -> Option<(String, String)> {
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
                    let get_args: extern "system" fn(*mut c_void, *mut u16, i32) -> i32 = std::mem::transmute(vt(link, 10));
                    let mut abuf = [0u16; 2048];
                    let args = if get_args(link, abuf.as_mut_ptr(), abuf.len() as i32) >= 0 {
                        let n = abuf.iter().position(|&c| c == 0).unwrap_or(0);
                        String::from_utf16_lossy(&abuf[..n])
                    } else {
                        String::new()
                    };
                    result = Some((String::from_utf16_lossy(&buf[..len]), args));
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
        .map(|(path, args)| web_app_id(&path, &args).map_or(LnkInfo::Target(path), LnkInfo::WebApp))
        .or_else(|| std::fs::read(lnk).ok().and_then(|b| find_aumid(&b)).map(|(n, p)| LnkInfo::Aumid(n, p)));
    if let Ok(mut c) = cache.lock() {
        c.insert(key, (mtime, info.clone()));
    }
    info
}

/// Ярлык ведёт на файл, которого больше нет (программу удалили или перенесли) → путь цели.
/// Ярлыки Store и веб-приложений (без пути к файлу) не считаются сломанными.
pub fn lnk_target_missing(p: &Path) -> Option<String> {
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        return None;
    }
    match resolve_lnk(p)? {
        LnkInfo::Target(t) if !t.is_empty() && !Path::new(&t).exists() => Some(t),
        _ => None,
    }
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
            // Закрыть веб-приложение можно только вместе со всем браузером — поэтому только статус.
            LnkInfo::WebApp(app_id) => Some(Target { matcher: Matcher::WebApp { app_id }, killable: false }),
        },
        _ => None,
    }
}

/// {"<путь из apps.json>": {"running": bool, "count": n, "killable": bool}, ...}
pub fn status_json(base: &Path) -> Vec<u8> {
    static PREV: Mutex<Option<Sample>> = Mutex::new(None);
    let text = std::fs::read_to_string(base.join("apps.json")).unwrap_or_else(|_| "[]".into());
    let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let procs = snapshot();
    let mut paths: HashMap<u32, Option<String>> = HashMap::new();
    let now = std::time::Instant::now();
    let prev = PREV.lock().ok().and_then(|g| g.as_ref().map(|s| Sample { at: s.at, procs: s.procs.clone() }));
    let mut cur: HashMap<u32, (u64, u64, u64)> = HashMap::new();
    let windows = visible_window_pids();
    let web = web_windows(&procs);
    let mut out = Map::new();
    for app in &apps {
        let Some(path) = app.get("path").and_then(Value::as_str) else { continue };
        let mut v = json!({ "running": false, "count": 0, "killable": false });
        if let Some(t) = target_for(app) {
            let pids = pids_of(&t.matcher, &procs, &mut paths, &web);
            let count = pids.len();
            v = json!({ "running": count > 0, "count": count, "killable": t.killable && count > 0 });
            if count > 0 {
                let i = collect(&pids, prev.as_ref(), now, &windows, &mut cur);
                let o = v.as_object_mut().unwrap();
                o.insert("started".into(), i.created_ms.map_or(Value::Null, |x| json!(x)));
                o.insert("ram_mb".into(), json!((i.ram as f64 / 1_048_576.0 * 10.0).round() / 10.0));
                o.insert("cpu_s".into(), json!((i.cpu_s * 10.0).round() / 10.0));
                o.insert("cpu".into(), i.cpu_pct.map_or(Value::Null, |x| json!((x * 10.0).round() / 10.0)));
                o.insert("io_kbps".into(), i.io_bps.map_or(Value::Null, |x| json!((x / 1024.0).round())));
                o.insert("windows".into(), json!(i.windows));
                o.insert("power".into(), json!(power_level(i.cpu_pct, i.io_bps)));
                o.insert("measured".into(), json!(i.cpu_pct.is_some()));
            }
        }
        out.insert(path.to_owned(), v);
    }
    if let Ok(mut g) = PREV.lock() {
        *g = Some(Sample { at: now, procs: cur });
    }
    serde_json::to_vec(&Value::Object(out)).unwrap_or_else(|_| b"{}".to_vec())
}

// ---------- «Сейчас работает»: время запуска, память, CPU, диск, окна ----------

struct Sample {
    at: std::time::Instant,
    /// pid → (время создания, процессорное время в тиках 100 нс, байты ввода-вывода)
    procs: HashMap<u32, (u64, u64, u64)>,
}

struct Info {
    created_ms: Option<u64>,
    ram: u64,
    cpu_s: f64,
    cpu_pct: Option<f64>,
    io_bps: Option<f64>,
    windows: usize,
}

/// Данные одного процесса; None — нет доступа (например, программа запущена от администратора).
fn proc_info(pid: u32) -> Option<(u64, u64, u64, u64)> {
    // SAFETY: хэндл открыт только на чтение сведений и закрывается; структуры нулевые нужного размера.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut c, mut e, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
        let t_ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0;
        let mut io = IoCounters::default();
        let io_ok = GetProcessIoCounters(h, &mut io) != 0;
        let mut mem = ProcessMemoryCounters::default();
        mem.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        let m_ok = K32GetProcessMemoryInfo(h, &mut mem, mem.cb) != 0;
        CloseHandle(h);
        if !t_ok {
            return None;
        }
        let io_bytes = if io_ok { io.read_bytes + io.write_bytes + io.other_bytes } else { 0 };
        Some((c.ticks(), k.ticks() + u.ticks(), io_bytes, if m_ok { mem.working_set as u64 } else { 0 }))
    }
}

extern "system" fn visible_cb(hwnd: isize, lparam: isize) -> i32 {
    // SAFETY: lparam — указатель на Vec<u32> вызывающего, он жив всё время EnumWindows.
    unsafe {
        // видимое окно верхнего уровня без владельца
        if IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, 4) == 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (*(lparam as *mut Vec<u32>)).push(pid);
        }
    }
    1
}

/// Свой список у каждого вызова: окно и поток статистики зовут это одновременно.
pub fn visible_window_pids() -> Vec<u32> {
    let mut v: Vec<u32> = Vec::new();
    // SAFETY: см. visible_cb.
    unsafe {
        EnumWindows(visible_cb, &mut v as *mut Vec<u32> as isize);
    }
    v
}

/// FILETIME (100 нс с 1601 года) → миллисекунды Unix.
fn ft_to_unix_ms(t: u64) -> u64 {
    (t / 10_000).saturating_sub(11_644_473_600_000)
}

fn collect(pids: &[u32], prev: Option<&Sample>, now: std::time::Instant, windows: &[u32], cur: &mut HashMap<u32, (u64, u64, u64)>) -> Info {
    let mut info = Info { created_ms: None, ram: 0, cpu_s: 0.0, cpu_pct: None, io_bps: None, windows: 0 };
    let mut created_min: Option<u64> = None;
    let (mut d_cpu, mut d_io, mut comparable) = (0u64, 0u64, 0usize);
    for &pid in pids {
        let Some((created, cpu, io, ram)) = proc_info(pid) else { continue };
        cur.insert(pid, (created, cpu, io));
        info.ram += ram;
        info.cpu_s += cpu as f64 / 10_000_000.0;
        created_min = Some(created_min.map_or(created, |m| m.min(created)));
        if let Some((pc, pcpu, pio)) = prev.and_then(|s| s.procs.get(&pid)) {
            if *pc == created {
                d_cpu += cpu.saturating_sub(*pcpu);
                d_io += io.saturating_sub(*pio);
                comparable += 1;
            }
        }
    }
    info.created_ms = created_min.map(ft_to_unix_ms);
    info.windows = pids.iter().filter(|p| windows.contains(p)).count();
    if let (Some(s), true) = (prev, comparable > 0) {
        let dt = now.duration_since(s.at).as_secs_f64();
        if dt > 0.2 {
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
            info.cpu_pct = Some((d_cpu as f64 / 10_000_000.0 / dt / cores * 100.0).min(100.0));
            info.io_bps = Some(d_io as f64 / dt);
        }
    }
    info
}

/// Оценка влияния на питание, как в Диспетчере задач: по текущей нагрузке CPU и диска. Точные ватты Windows не отдаёт.
fn power_level(cpu: Option<f64>, io_bps: Option<f64>) -> &'static str {
    let c = cpu.unwrap_or(0.0);
    let io = io_bps.unwrap_or(0.0);
    if c >= 25.0 || io >= 50_000_000.0 {
        "high"
    } else if c >= 8.0 || io >= 10_000_000.0 {
        "medium"
    } else if c >= 1.5 || io >= 1_000_000.0 {
        "low"
    } else {
        "very_low"
    }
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
        if info.h_process.is_null() {
            return Elevated::Failed;
        }
        let mut code = 0;
        let ok = WaitForSingleObject(info.h_process, 15_000) == 0
            && GetExitCodeProcess(info.h_process, &mut code) != 0 && code == 0;
        CloseHandle(info.h_process);
        if ok { Elevated::Done } else { Elevated::Failed }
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
    let mut denied = Vec::new();
    let mut left = matching_pids(&t.matcher, &snapshot());
    for _ in 0..3 {
        denied.clear();
        for pid in &left {
            if terminate(*pid) == Err(ERROR_ACCESS_DENIED) {
                denied.push(*pid);
            }
        }
        std::thread::sleep(Duration::from_millis(150));
        left = matching_pids(&t.matcher, &snapshot());
        if left.is_empty() {
            break;
        }
    }
    let (mut elevated, mut cancelled) = (false, false);
    // Перед UAC даём завершающимся процессам выйти. Не передаём новые PID от перезапуска.
    denied.retain(|pid| left.contains(pid));
    if !denied.is_empty() {
        std::thread::sleep(Duration::from_millis(500));
        left = matching_pids(&t.matcher, &snapshot());
        denied.retain(|pid| left.contains(pid));
    }
    if !denied.is_empty() {
        match elevated_taskkill(&denied) {
            Elevated::Cancelled => cancelled = true,
            Elevated::Failed => {}
            Elevated::Done => elevated = true,
        }
        for _ in 0..10 {
            left = matching_pids(&t.matcher, &snapshot());
            if left.is_empty() || cancelled { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    KillReport {
        found: pids.len(),
        remaining: left.len(),
        denied: denied.iter().filter(|pid| left.contains(pid)).count(),
        elevated: elevated && left.is_empty(),
        cancelled,
    }
}

// ---------- для «Статистики» и «Проверки на майнеры» ----------

/// Для каждой программы из apps.json: (путь, запущена, есть видимое окно, самое раннее время старта процесса, unix ms).
pub fn running_apps(base: &Path) -> Vec<(String, bool, bool, Option<u64>)> {
    let text = std::fs::read_to_string(base.join("apps.json")).unwrap_or_else(|_| "[]".into());
    let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let procs = snapshot();
    let windows = visible_window_pids();
    let web = web_windows(&procs);
    let mut paths: HashMap<u32, Option<String>> = HashMap::new();
    let mut out = Vec::new();
    for app in &apps {
        let Some(path) = app.get("path").and_then(Value::as_str) else { continue };
        let Some(t) = target_for(app) else {
            out.push((path.to_owned(), false, false, None));
            continue;
        };
        let pids = pids_of(&t.matcher, &procs, &mut paths, &web);
        let started = pids.iter().filter_map(|&p| proc_info(p).map(|i| ft_to_unix_ms(i.0))).min();
        let win = pids.iter().any(|p| windows.contains(p));
        out.push((path.to_owned(), !pids.is_empty(), win, started));
    }
    out
}

/// Завершение одного подозрительного процесса по PID (Kaspersky и системные файлы Windows не трогаем никогда).
pub fn kill_pid(pid: u32) -> KillReport {
    let none = KillReport { found: 0, remaining: 0, denied: 0, elevated: false, cancelled: false };
    if pid <= 4 || pid == std::process::id() {
        return none;
    }
    let Some(p) = snapshot().into_iter().find(|p| p.pid == pid) else { return none };
    let name = p.name.to_lowercase();
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let img = image_path(pid).unwrap_or_default().to_lowercase();
    if PROTECTED.contains(&name.as_str()) || img.starts_with(&format!("{sys}\\system32\\")) || img.starts_with(&format!("{sys}\\syswow64\\")) || img == format!("{sys}\\explorer.exe") {
        return KillReport { found: 1, remaining: 1, denied: 1, elevated: false, cancelled: false };
    }
    match terminate(pid) {
        Ok(()) => KillReport { found: 1, remaining: 0, denied: 0, elevated: false, cancelled: false },
        Err(e) if e == ERROR_ACCESS_DENIED => match elevated_taskkill(&[pid]) {
            Elevated::Done => {
                let done = exited(pid);
                KillReport { found: 1, remaining: usize::from(!done), denied: 0, elevated: done, cancelled: false }
            }
            Elevated::Cancelled => KillReport { found: 1, remaining: 1, denied: 0, elevated: false, cancelled: true },
            Elevated::Failed => KillReport { found: 1, remaining: 1, denied: 1, elevated: false, cancelled: false },
        },
        Err(_) => KillReport { found: 1, remaining: 1, denied: 0, elevated: false, cancelled: false },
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
    fn broken_shortcut_is_detected() {
        let dir = std::env::temp_dir().join(format!("likdom-lnk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("prog.exe");
        std::fs::write(&target, b"x").unwrap();
        let mk = |lnk: &Path, to: &Path| {
            let ps = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Save()", lnk.display(), to.display());
            assert!(std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status().unwrap().success());
        };
        let (ok, broken) = (dir.join("ok.lnk"), dir.join("broken.lnk"));
        mk(&ok, &target);
        mk(&broken, &dir.join("gone.exe"));
        assert_eq!(lnk_target_missing(&ok), None, "цель на месте");
        assert!(lnk_target_missing(&broken).is_some_and(|t| t.to_lowercase().ends_with("gone.exe")), "цель удалена");
        assert_eq!(lnk_target_missing(&target), None, "не ярлык");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Каждая программа из настоящего apps.json открывается: файл на месте, у ярлыка жива цель.
    /// LIKDOM_BASE=<папка панели> cargo test --release live_every_app_opens -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_every_app_opens() {
        let base = std::path::PathBuf::from(std::env::var("LIKDOM_BASE").expect("LIKDOM_BASE"));
        let text = std::fs::read_to_string(base.join("apps.json")).unwrap();
        let apps: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let mut bad = Vec::new();
        for a in &apps {
            let (name, p) = (a["name"].as_str().unwrap_or("?"), a["path"].as_str().unwrap_or(""));
            let why = if !Path::new(p).exists() { Some(format!("нет файла {p}")) } else { lnk_target_missing(Path::new(p)).map(|t| format!("ярлык ведёт на удалённый {t}")) };
            println!("{} {name}{}", if why.is_some() { "НЕТ" } else { "ок " }, why.as_ref().map_or(String::new(), |w| format!(" — {w}")));
            bad.extend(why.map(|w| format!("{name}: {w}")));
        }
        println!("проверено {}, не откроются {}", apps.len(), bad.len());
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn web_app_shortcuts() {
        let a = "--profile-directory=Default --app-id=akpamiohjfcnimfljfndmaldlcfphjmp";
        assert_eq!(web_app_id(r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe", a).as_deref(), Some("akpamiohjfcnimfljfndmaldlcfphjmp"));
        assert_eq!(web_app_id(r"C:\x\msedge_proxy.exe", "--app-id=ABCDEFGHIJKLMNOPabcdefghijklmnop --x").as_deref(), Some("abcdefghijklmnopabcdefghijklmnop"));
        assert_eq!(web_app_id(r"C:\x\notepad.exe", a), None);
        assert_eq!(web_app_id(r"C:\x\chrome.exe", "--new-window"), None);
        let web = vec![(10, "chrome._crx_akpamiohjfcnimfljfndmaldlcfphjmp".to_string()), (11, "chrome._crx_akpamiohjfjfndmaldlcfphjmp".to_string()), (12, "chrome".to_string())];
        let m = Matcher::WebApp { app_id: "akpamiohjfcnimfljfndmaldlcfphjmp".into() };
        assert_eq!(pids_of(&m, &[], &mut HashMap::new(), &web), vec![10, 11]); // полный и сокращённый вид
        assert!(!aumid_is_app("chrome._crx_akpamiohjfxxxxxxxxxxxxxxxx", "akpamiohjfcnimfljfndmaldlcfphjmp"));
        assert!(pids_of(&Matcher::WebApp { app_id: "zzzzzzzzzzzzzzzz".into() }, &[], &mut HashMap::new(), &web).is_empty());
    }

    #[test]
    fn elevated_args_are_numeric_only() {
        let a = elevated_args(&[1234, 56]);
        assert_eq!(a, "/F /PID 1234 /PID 56");
        assert!(a.bytes().all(|b| b.is_ascii_digit() || b" /PIDF".contains(&b)));
        assert_eq!(elevated_args(&[0, std::process::id()]), "/F");
    }

    #[test]
    fn telemetry_reads_own_process_and_time() {
        let (created, _cpu, _io, ram) = proc_info(std::process::id()).expect("own process info");
        assert!(ram > 0);
        let ms = ft_to_unix_ms(created);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64;
        assert!(ms <= now + 1000 && now - ms < 3_600_000, "created={ms} now={now}");
        assert_eq!(power_level(Some(0.1), Some(0.0)), "very_low");
        assert_eq!(power_level(Some(30.0), None), "high");
    }

    #[test]
    fn directories_are_never_running() {
        let app = json!({"path": std::env::temp_dir().to_string_lossy()});
        assert!(target_for(&app).is_none());
    }

    #[test]
    fn shortcut_requires_a_verified_executable() {
        let name = "gigacode.exe".to_string();
        let path = r"c:\apps\gigacode.exe".to_string();
        let m = Matcher::Exe { name: name.clone(), path: Some(path.clone()) };
        let p = Proc { pid: 42, name };
        let mut paths = HashMap::from([(42, None)]);
        assert!(!matches(&m, &p, &mut paths));
        paths.insert(42, Some(r"c:\other\gigacode.exe".into()));
        assert!(!matches(&m, &p, &mut paths));
        paths.insert(42, Some(path));
        assert!(matches(&m, &p, &mut paths));
    }

    #[test]
    fn current_session_and_exit_state() {
        assert!(in_current_session(std::process::id()));
        assert!(!in_current_session(0));
        assert!(!exited(std::process::id()));
        let mut child = std::process::Command::new("cmd.exe").args(["/d", "/c", "exit", "0"]).spawn().unwrap();
        child.wait().unwrap();
        assert!(exited(child.id()));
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

