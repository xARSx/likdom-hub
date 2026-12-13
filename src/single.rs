// Один экземпляр: повторный запуск (ярлык, двойной щелчок, «Пуск») не открывает вторую панель,
// а разворачивает и выводит вперёд уже работающую — даже свёрнутую.
use std::ffi::{c_void, OsStr};
use std::time::Duration;

pub const TITLE: &str = "Панель управления";
const MUTEX: &str = "Local\\LikdomHub-single-instance";
const ERROR_ALREADY_EXISTS: u32 = 183;
const GW_OWNER: u32 = 4;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *mut c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    fn CloseHandle(h: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn GetWindow(hwnd: isize, cmd: u32) -> isize;
    fn IsIconic(hwnd: isize) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
}

/// true — этот процесс первый, работаем. false — панель уже открыта: её окно поднято, этот процесс должен выйти.
pub fn acquire() -> bool {
    wait_after_update();
    let name = crate::wide(OsStr::new(MUTEX));
    // SAFETY: имя — UTF-16 с нулём; хэндл намеренно не закрываем — мьютекс живёт, пока жив процесс.
    let (h, err) = unsafe { (CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr()), GetLastError()) };
    if h.is_null() || err != ERROR_ALREADY_EXISTS {
        return true; // мьютекс не создать — лучше открыть панель, чем не открыть ничего
    }
    // Первая копия могла ещё не создать окно (первый запуск сканирует программы) — ждём до 3 с.
    for _ in 0..30 {
        if let Some(hwnd) = find_window() {
            // SAFETY: hwnd получен из EnumWindows только что.
            unsafe {
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// После обновления новую версию запускает старая (`--after-update <pid>`): ждём, пока та закроется
/// и освободит мьютекс, иначе новая решила бы, что панель уже открыта, и вышла.
fn wait_after_update() {
    let a: Vec<String> = std::env::args().collect();
    let Some(pid) = a.iter().position(|x| x == "--after-update").and_then(|i| a.get(i + 1)).and_then(|p| p.parse::<u32>().ok()) else { return };
    // SAFETY: хэндл процесса закрывается; SYNCHRONIZE = 0x0010_0000.
    unsafe {
        let h = OpenProcess(0x0010_0000, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 15_000);
            CloseHandle(h);
        }
    }
}

struct Search {
    exe: String,
    title: Vec<u16>,
    me: u32,
    found: isize,
}

extern "system" fn find_cb(hwnd: isize, lparam: isize) -> i32 {
    // SAFETY: lparam — указатель на Search, живой всё время EnumWindows.
    unsafe {
        let s = &mut *(lparam as *mut Search);
        if GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        let mut buf = [0u16; 64];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        if buf[..n] != s.title[..] {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        // Заголовок «Панель управления» есть и у окна Windows — проверяем, что это именно наш .exe.
        let ours = pid != s.me && crate::procs::image_path(pid).is_some_and(|p| p.rsplit('\\').next() == Some(s.exe.as_str()));
        if ours {
            s.found = hwnd;
            return 0;
        }
    }
    1
}

fn find_window() -> Option<isize> {
    let exe = std::env::current_exe().ok()?.file_name()?.to_string_lossy().to_lowercase();
    let mut s = Search { exe, title: TITLE.encode_utf16().collect(), me: std::process::id(), found: 0 };
    // SAFETY: см. find_cb.
    unsafe {
        EnumWindows(find_cb, &mut s as *mut Search as isize);
    }
    (s.found != 0).then_some(s.found)
}
