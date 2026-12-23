// Ярлыки рабочего стола: карточка не должна ломаться, когда ярлык уберут со стола,
// поэтому при сохранении Пульт копирует его в свою папку shortcuts и ссылается на копию.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[link(name = "shell32")]
extern "system" {
    fn SHGetFolderPathW(hwnd: *mut std::ffi::c_void, csidl: i32, token: *mut std::ffi::c_void, flags: u32, path: *mut u16) -> i32;
}

/// (ярлык на столе, копия в Пульте) — только их можно убрать командой tidy_desktop.
static COPIED: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

/// Ярлыки, о которых окно узнало последним запросом new_links: их и запоминает mark_seen.
static LISTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
const SEEN: &str = "desktop-seen.json";

/// Ярлыки стола, которых Пульт ещё не видел. Удалённая из Пульта карточка поэтому сама не возвращается.
pub fn new_links(base: &Path, desks: &[PathBuf]) -> Vec<String> {
    let mut all: Vec<String> = desks
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|r| r.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    all.sort();
    let seen: Vec<String> = std::fs::read(base.join(SEEN)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let new = all.iter().filter(|p| !seen.contains(p)).cloned().collect();
    if let Ok(mut g) = LISTED.lock() {
        *g = all;
    }
    new
}

pub fn mark_seen(base: &Path) -> Result<(), String> {
    let all = LISTED.lock().map(|g| g.clone()).unwrap_or_default();
    std::fs::write(base.join(SEEN), serde_json::to_vec(&all).unwrap_or_default()).map_err(|e| e.to_string())
}

/// Рабочий стол пользователя и общий (с учётом переноса в OneDrive).
pub fn dirs() -> Vec<PathBuf> {
    // CSIDL_DESKTOPDIRECTORY и CSIDL_COMMON_DESKTOPDIRECTORY
    [0x10, 0x19]
        .into_iter()
        .filter_map(|id| {
            let mut buf = [0u16; 260]; // MAX_PATH — размер, который требует функция
            // SAFETY: буфер нужного размера живёт до конца вызова.
            let ok = unsafe { SHGetFolderPathW(std::ptr::null_mut(), id, std::ptr::null_mut(), 0, buf.as_mut_ptr()) } >= 0;
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            (ok && len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
        })
        .collect()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').to_lowercase() == b.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

/// Копия ярлыка в папке shortcuts. Чужой файл с тем же именем не затираем, одинаковый используем повторно.
fn copy_in(base: &Path, lnk: &Path) -> std::io::Result<PathBuf> {
    let bytes = std::fs::read(lnk)?;
    let dir = base.join("shortcuts");
    std::fs::create_dir_all(&dir)?;
    let stem = lnk.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut n = 1;
    loop {
        let to = dir.join(if n == 1 { format!("{stem}.lnk") } else { format!("{stem} ({n}).lnk") });
        match std::fs::read(&to) {
            Ok(old) if old == bytes => return Ok(to),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::write(&to, &bytes)?;
                return Ok(to);
            }
            _ => n += 1,
        }
        if n > 99 {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
    }
}

/// Карточки, которые ссылаются на ярлык со стола, переводим на копию. Не скопировалось — путь остаётся прежним.
pub fn adopt(base: &Path, apps: &mut [Value], desks: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut copied = Vec::new();
    for app in apps {
        let Some(p) = app.get("path").and_then(Value::as_str).map(PathBuf::from) else { continue };
        let is_lnk = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        if !is_lnk || !p.parent().is_some_and(|d| desks.iter().any(|x| same_dir(d, x))) {
            continue;
        }
        if let Ok(to) = copy_in(base, &p) {
            app["path"] = Value::from(to.to_string_lossy());
            copied.push((p, to));
        }
    }
    copied
}

pub fn remember(copied: Vec<(PathBuf, PathBuf)>) {
    if let Ok(mut g) = COPIED.lock() {
        g.extend(copied);
    }
}

/// Убираем ярлык, только если копия в Пульте цела и совпадает байт в байт.
fn remove_copied(list: Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
    let mut left = Vec::new();
    for (from, to) in list {
        let same = matches!((std::fs::read(&from), std::fs::read(&to)), (Ok(a), Ok(b)) if a == b);
        if from.exists() && (!same || std::fs::remove_file(&from).is_err()) {
            left.push(from.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        }
    }
    if left.is_empty() { Ok(()) } else { Err(left.join(", ")) }
}

pub fn tidy(remove: bool) -> Result<(), String> {
    let list = COPIED.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    if remove { remove_copied(list) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desktop_shortcuts_are_copied_and_removed_safely() {
        let root = std::env::temp_dir().join(format!("likdom-desk-{}", std::process::id()));
        let (desk, base) = (root.join("Стол"), root.join("hub"));
        std::fs::create_dir_all(&desk).unwrap();
        std::fs::create_dir_all(base.join("shortcuts")).unwrap();
        let lnk = desk.join("Luma — Планер.lnk");
        std::fs::write(&lnk, b"new").unwrap();
        std::fs::write(base.join("shortcuts").join("Luma — Планер.lnk"), b"other").unwrap();
        let exe = desk.join("tool.exe");
        std::fs::write(&exe, b"x").unwrap();
        let mut apps = vec![
            json!({"name": "Luma", "path": lnk.to_string_lossy()}),
            json!({"name": "exe", "path": exe.to_string_lossy()}),
            json!({"name": "gone", "path": desk.join("gone.lnk").to_string_lossy()}),
            json!({"name": "bad"}),
        ];
        let before = apps.clone();
        let copied = adopt(&base, &mut apps, &[PathBuf::from(desk.to_string_lossy().to_uppercase())]);
        assert_eq!(copied.len(), 1);
        assert_eq!(apps[1..], before[1..], "не ярлыки и пропавшие файлы не трогаем");
        let to = base.join("shortcuts").join("Luma — Планер (2).lnk");
        assert_eq!(apps[0]["path"], json!(to.to_string_lossy()), "чужой ярлык с тем же именем цел");
        assert_eq!(std::fs::read(base.join("shortcuts").join("Luma — Планер.lnk")).unwrap(), b"other");
        assert!(lnk.exists(), "без согласия со стола ничего не убираем");
        assert!(adopt(&base, &mut apps, &[desk.clone()]).is_empty(), "повторно не копируем");
        std::fs::write(&to, b"broken").unwrap();
        assert!(remove_copied(copied.clone()).is_err() && lnk.exists(), "копия испорчена — ярлык остаётся");
        std::fs::write(&to, b"new").unwrap();
        assert!(remove_copied(copied).is_ok() && !lnk.exists() && to.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn new_shortcut_is_reported_once() {
        let root = std::env::temp_dir().join(format!("likdom-seen-{}", std::process::id()));
        let desk = root.join("Стол");
        std::fs::create_dir_all(&desk).unwrap();
        let desks = [desk.clone(), root.join("нет папки")];
        std::fs::write(desk.join("А.lnk"), b"1").unwrap();
        std::fs::write(desk.join("заметка.txt"), b"1").unwrap();
        assert_eq!(new_links(&root, &desks).len(), 1);
        assert_eq!(new_links(&root, &desks).len(), 1, "пока не разобран — остаётся новым");
        mark_seen(&root).unwrap();
        assert!(new_links(&root, &desks).is_empty());
        std::fs::write(desk.join("Б.LNK"), b"1").unwrap();
        assert!(matches!(&new_links(&root, &desks)[..], [p] if p.ends_with("б.lnk")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn desktop_folder_is_known() {
        assert!(dirs().iter().any(|d| d.is_dir()));
    }
}
