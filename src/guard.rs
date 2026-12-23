// Служебное невидимое окно tao: через него приходят события (UserEvent) и завершается цикл окна.
// Если другая программа рассылает WM_CLOSE всем окнам процесса (так делает taskkill без /F),
// или принимает его за главное окно (так бывает с Process.CloseMainWindow), Windows уничтожает его —
// после этого панель не закрывается и не получает ответы. Просьбу закрыться передаём настоящему окну.
use std::sync::atomic::{AtomicIsize, Ordering};

const WM_CLOSE: u32 = 0x0010;
const GWLP_WNDPROC: i32 = -4;
const SERVICE_CLASS: &str = "Tao Thread Event Target";

type WndProc = extern "system" fn(isize, u32, usize, isize) -> isize;

#[link(name = "user32")]
extern "system" {
    fn EnumThreadWindows(thread: u32, cb: extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetClassNameW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    fn CallWindowProcW(prev: isize, hwnd: isize, msg: u32, w: usize, l: isize) -> isize;
    fn PostMessageW(hwnd: isize, msg: u32, w: usize, l: isize) -> i32;
    fn DefWindowProcW(hwnd: isize, msg: u32, w: usize, l: isize) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

static PREV: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Окно панели, которому передаём WM_CLOSE.
pub fn forward_to(hwnd: isize) {
    MAIN.store(hwnd, Ordering::Release);
}

extern "system" fn proc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_CLOSE {
        let main = MAIN.load(Ordering::Acquire);
        if main != 0 {
            // SAFETY: хэндл окна панели; для уже закрытого окна PostMessageW просто вернёт ошибку.
            unsafe { PostMessageW(main, WM_CLOSE, 0, 0) };
        }
        return 0;
    }
    let prev = PREV.load(Ordering::Acquire);
    // SAFETY: prev — прежняя процедура этого же окна; параметры передаются без изменений.
    unsafe {
        if prev == 0 { DefWindowProcW(hwnd, msg, w, l) } else { CallWindowProcW(prev, hwnd, msg, w, l) }
    }
}

extern "system" fn find(hwnd: isize, found: isize) -> i32 {
    let mut buf = [0u16; 64];
    // SAFETY: буфер своей длины; found — указатель на isize, живой всё время перечисления.
    unsafe {
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&buf[..n]) != SERVICE_CLASS {
            return 1;
        }
        *(found as *mut isize) = hwnd;
    }
    0
}

/// Вызывать из потока окна после создания цикла событий. false — служебное окно не найдено (сменилась библиотека).
pub fn protect() -> bool {
    let mut hwnd = 0isize;
    // SAFETY: окно принадлежит этому потоку, поэтому между чтением и записью процедуры сообщения не приходят.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), find, &mut hwnd as *mut isize as isize);
        if hwnd == 0 {
            return false;
        }
        let ours: WndProc = proc;
        PREV.store(SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours as usize as isize), Ordering::Release);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::event_loop::EventLoopBuilder;
    use tao::platform::windows::EventLoopBuilderExtWindows;

    #[link(name = "user32")]
    extern "system" {
        fn SendMessageW(hwnd: isize, msg: u32, w: usize, l: isize) -> isize;
        fn IsWindow(hwnd: isize) -> i32;
    }

    #[test]
    fn service_window_survives_close() {
        let _loop = EventLoopBuilder::<()>::with_user_event().with_any_thread(true).build();
        assert!(protect(), "служебное окно tao найдено");
        let mut hwnd = 0isize;
        // SAFETY: окно создано этим же потоком и живо, пока жив _loop.
        unsafe {
            EnumThreadWindows(GetCurrentThreadId(), find, &mut hwnd as *mut isize as isize);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
            assert_ne!(IsWindow(hwnd), 0, "WM_CLOSE не уничтожает служебное окно");
        }
    }
}
