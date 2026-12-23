// Иконка программы, как её показывает Проводник: для карточек, у которых нет своей картинки в icons\.
// Отдаём BMP с прозрачностью — его понимает WebView2, и кодировщик PNG не нужен.
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::sync::Mutex;

const SIZE: i32 = 96;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct Bitmap {
    kind: i32,
    width: i32,
    height: i32,
    width_bytes: i32,
    planes: u16,
    bits_pixel: u16,
    bits: *mut c_void,
}

#[link(name = "shell32")]
extern "system" {
    fn SHCreateItemFromParsingName(path: *const u16, ctx: *mut c_void, iid: *const Guid, out: *mut *mut c_void) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetObjectW(h: *mut c_void, size: i32, out: *mut Bitmap) -> i32;
    fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
    fn DeleteDC(dc: *mut c_void) -> i32;
    fn DeleteObject(h: *mut c_void) -> i32;
    fn GetDIBits(dc: *mut c_void, bmp: *mut c_void, start: u32, lines: u32, bits: *mut u8, info: *mut [u32; 11], usage: u32) -> i32;
}

static CACHE: Mutex<Option<HashMap<String, Vec<u8>>>> = Mutex::new(None);

pub fn for_path(path: &str) -> Option<Vec<u8>> {
    if let Some(hit) = CACHE.lock().ok()?.as_ref().and_then(|m| m.get(path)) {
        return Some(hit.clone());
    }
    let (w, h, px) = pixels(path)?;
    let img = bmp(w, h, px);
    CACHE.lock().ok()?.get_or_insert_with(HashMap::new).insert(path.to_string(), img.clone());
    Some(img)
}

/// Точки BGRA сверху вниз.
fn pixels(path: &str) -> Option<(i32, i32, Vec<u8>)> {
    let iid = Guid(0xbcc1_8b79, 0xba16, 0x442f, [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b]); // IShellItemImageFactory
    let name = crate::wide(OsStr::new(path));
    // SAFETY: ручной вызов COM через vtable; указатели живут до конца вызовов, объект, DC и картинка освобождаются.
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), 2); // поток уже мог быть инициализирован — COM остаётся пригодным
        let mut item: *mut c_void = std::ptr::null_mut();
        if SHCreateItemFromParsingName(name.as_ptr(), std::ptr::null_mut(), &iid, &mut item) < 0 || item.is_null() {
            return None;
        }
        let vt = |i: usize| -> usize { *(*(item as *const *const usize)).add(i) };
        let get_image: extern "system" fn(*mut c_void, Size, u32, *mut *mut c_void) -> i32 = std::mem::transmute(vt(3));
        let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(vt(2));
        let mut hbmp: *mut c_void = std::ptr::null_mut();
        let hr = get_image(item, Size { cx: SIZE, cy: SIZE }, 0x4, &mut hbmp); // SIIGBF_ICONONLY
        release(item);
        if hr < 0 || hbmp.is_null() {
            return None;
        }
        let mut b: Bitmap = std::mem::zeroed();
        let known = GetObjectW(hbmp, std::mem::size_of::<Bitmap>() as i32, &mut b) != 0;
        let (w, h) = (b.width, b.height.abs());
        let mut out = None;
        if known && (1..=1024).contains(&w) && (1..=1024).contains(&h) {
            let mut px = vec![0u8; (w * h * 4) as usize];
            // BITMAPINFOHEADER: 32 бита без сжатия, отрицательная высота — строки сверху вниз.
            let mut info = [40, w as u32, (-h) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0, 0];
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if GetDIBits(dc, hbmp, 0, h as u32, px.as_mut_ptr(), &mut info, 0) == h {
                out = Some((w, h, px));
            }
            DeleteDC(dc);
        }
        DeleteObject(hbmp);
        out
    }
}

/// BMP с заголовком V4 и маской прозрачности. Windows отдаёт цвета, уже умноженные на прозрачность, — возвращаем обычные.
fn bmp(w: i32, h: i32, mut px: Vec<u8>) -> Vec<u8> {
    let opaque = px.chunks_exact(4).all(|p| p[3] == 0); // старая иконка без канала прозрачности
    for p in px.chunks_exact_mut(4) {
        if opaque {
            p[3] = 255;
        } else if p[3] > 0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let head = 14 + 108u32;
    let mut out = Vec::with_capacity(head as usize + px.len());
    out.extend(b"BM");
    for v in [head + px.len() as u32, 0, head, 108, w as u32, (-h) as u32, 1 | 32 << 16, 3, px.len() as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for v in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000, 0x7352_4742] {
        out.extend(v.to_le_bytes()); // маски R, G, B, A и цветовое пространство sRGB
    }
    out.resize(head as usize, 0);
    out.extend(px);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_program_has_an_icon() {
        let img = for_path("C:\\Windows\\explorer.exe").expect("иконка Проводника");
        assert_eq!(&img[..2], b"BM");
        assert_eq!(u32::from_le_bytes(img[2..6].try_into().unwrap()) as usize, img.len());
        let alpha: Vec<u8> = img[122..].chunks_exact(4).map(|p| p[3]).collect();
        assert!(alpha.contains(&0) && alpha.contains(&255), "фон прозрачный, рисунок виден");
        assert!(for_path("C:\\нет такого файла.exe").is_none());
    }

    #[test]
    fn premultiplied_colors_are_restored() {
        let b = bmp(1, 2, vec![64, 0, 128, 128, 9, 9, 9, 0]);
        assert_eq!(b[122..], [128, 0, 255, 128, 9, 9, 9, 0]);
        assert_eq!(bmp(1, 1, vec![1, 2, 3, 0])[122..], [1, 2, 3, 255]);
    }
}
