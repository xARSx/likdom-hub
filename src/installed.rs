// Все установленные программы: реестр, Магазин Windows, ярлыки меню «Пуск» и рабочего стола.
// Поля записи: name, publisher, version, location, exe, src (machine / user / store), lnk и desk — ярлык на столе.
use crate::win::{Key, HKCU, HKLM};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Management::Deployment::{PackageManager, PackageTypes};
use windows::ApplicationModel::{Package, PackageSignatureKind};

/// Части Windows из Магазина, которые удалить нельзя: в списке программ они лишние.
const SYSTEM_PACKAGES: [&str; 2] = ["Microsoft.DesktopAppInstaller", "Microsoft.SecHealthUI"];
/// Папки «Пуска» со служебными ярлыками.
const SKIP_DIRS: [&str; 9] = [
    "startup", "administrative tools", "accessibility", "accessories", "system tools", "windows kits", "windows powershell", "visual studio tools", "maintenance",
];
const NOT_APP: [&str; 8] = ["uninstall", "удалить", "удаление", "readme", "help", "справка", "website", "сайт"];
/// Программы, которые открывают чужой файл: такой ярлык узнаём по цели вместе с аргументами.
const RUNNERS: [&str; 13] = [
    "python.exe", "pythonw.exe", "py.exe", "pyw.exe", "node.exe", "java.exe", "javaw.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "wscript.exe",
    "cscript.exe", "mshta.exe",
];

type Item = Map<String, Value>;

#[derive(Default)]
struct List {
    /// Ключ — название строчными буквами.
    items: HashMap<String, Item>,
    /// Цель ярлыка (строчными) → ключ программы.
    have: HashMap<String, String>,
}

fn has(s: &str, any: &[&str]) -> bool {
    any.iter().any(|a| s.contains(a))
}

fn blank(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_none_or(str::is_empty)
}

pub fn scan() -> Option<Value> {
    let mut l = List::default();
    registry(&mut l);
    store(&mut l);
    for (k, it) in &l.items {
        if let Some(e) = it.get("exe").and_then(Value::as_str) {
            l.have.insert(e.to_lowercase(), k.clone());
        }
    }
    let menu = |var: &str| std::env::var_os(var).map(|v| Path::new(&v).join("Microsoft\\Windows\\Start Menu\\Programs"));
    for (dir, src) in [(menu("ProgramData"), "machine"), (menu("APPDATA"), "user")] {
        let mut links = Vec::new();
        if let Some(d) = dir {
            shortcuts(&d, true, &mut links);
        }
        links.iter().for_each(|p| l.start_menu(p, src));
    }
    let public = std::env::var("PUBLIC").unwrap_or_default().to_lowercase();
    for dir in crate::desktop::dirs() {
        let mut links = Vec::new();
        shortcuts(&dir, false, &mut links);
        let common = !public.is_empty() && dir.to_string_lossy().to_lowercase().starts_with(&public);
        links.iter().for_each(|p| l.desktop(p, if common { "machine" } else { "user" }));
    }
    let mut all: Vec<(String, Item)> = l.items.into_iter().collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    Some(all.into_iter().map(|(_, v)| Value::Object(v)).collect())
}

fn item(name: &str, publisher: &str, version: &str, location: &str, exe: Option<&str>, src: &str) -> Item {
    let Value::Object(o) = json!({ "name": name, "publisher": publisher, "version": version, "location": location, "exe": exe, "src": src }) else {
        return Item::new();
    };
    o
}

/// Программы с установщиком: раздел «Программы и компоненты».
fn registry(l: &mut List) {
    const PATH: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    const PATH32: &str = "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    for (root, path, src) in [(HKLM, PATH, "machine"), (HKLM, PATH32, "machine"), (HKCU, PATH, "user")] {
        for sub in Key::open(root, path).map(|k| k.keys()).unwrap_or_default() {
            let Some(k) = Key::open(root, &format!("{path}\\{sub}")) else { continue };
            let name = k.text("DisplayName").trim().to_string();
            let hidden = !matches!(k.text("SystemComponent").as_str(), "" | "0") || !k.text("ParentKeyName").is_empty();
            if name.is_empty() || hidden || has(&k.text("ReleaseType").to_lowercase(), &["update", "hotfix"]) {
                continue;
            }
            let icon = k.text("DisplayIcon");
            let icon = icon.split(',').next().unwrap_or("").trim_matches(['"', ' ']);
            let low = icon.to_lowercase();
            let exe = (low.ends_with(".exe") && !has(&low, &["unins", "setup", "installer"]) && Path::new(icon).exists()).then_some(icon);
            let new = item(&name, k.text("Publisher").trim(), &k.text("DisplayVersion"), k.text("InstallLocation").trim_matches(['"', ' ']), exe, src);
            let old = l.items.entry(name.to_lowercase()).or_insert(new);
            if blank(old.get("exe")) && exe.is_some() {
                old.insert("exe".into(), json!(exe));
            }
        }
    }
}

/// Приложения Магазина текущего пользователя.
fn store(l: &mut List) {
    let Ok(found) = PackageManager::new().and_then(|m| m.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)) else { return };
    for p in found {
        if let Ok(Some((key, it))) = package(&p) {
            l.items.entry(key).or_insert(it);
        }
    }
}

fn package(p: &Package) -> windows::core::Result<Option<(String, Item)>> {
    let id = p.Id()?;
    let sys_name = id.Name()?.to_string();
    if p.IsFramework()? || p.SignatureKind()? == PackageSignatureKind::System || SYSTEM_PACKAGES.contains(&sys_name.as_str()) {
        return Ok(None);
    }
    let dir = p.InstalledLocation()?.Path()?.to_string();
    let xml = std::fs::read(Path::new(&dir).join("AppxManifest.xml")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let Some(title) = manifest_title(&xml) else { return Ok(None) };
    let name = if title.is_empty() || title.to_lowercase().starts_with("ms-resource") { sys_name } else { title };
    let publisher = id.Publisher()?.to_string();
    let publisher = publisher.strip_prefix("CN=").and_then(|r| r.split(',').next()).filter(|r| !r.is_empty()).unwrap_or(&publisher).to_string();
    let v = id.Version()?;
    let version = format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision);
    Ok(Some((name.to_lowercase(), item(&name, &publisher, &version, &dir, None, "store"))))
}

/// Название из манифеста; None — в пакете нет приложений (расширения, языки).
fn manifest_title(xml: &str) -> Option<String> {
    let app = xml.match_indices("<Application").any(|(i, t)| xml[i + t.len()..].starts_with([' ', '\t', '\r', '\n', '>']));
    if !app {
        return None;
    }
    let props = xml.find("<Properties").map_or("", |i| &xml[i..]);
    let raw = props.split_once("<DisplayName>").and_then(|(_, r)| r.split_once("</DisplayName>")).map_or("", |(t, _)| t);
    Some(raw.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_string())
}

/// Ярлыки папки; `deep` — вместе с вложенными, кроме служебных папок «Пуска».
fn shortcuts(dir: &Path, deep: bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut dirs = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        // file_type не ходит по ссылкам: папка-ссылка по кругу не зациклит обход.
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if deep && !SKIP_DIRS.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()) {
                dirs.push(p);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
    dirs.iter().for_each(|d| shortcuts(d, deep, out));
}

struct Link {
    path: String,
    name: String,
    target: String,
    args: String,
    /// Приложение из браузера: цель — chrome или edge с --app-id.
    web: bool,
}

fn read_link(p: &Path) -> Link {
    let (target, args) = crate::procs::lnk_target_com(p).unwrap_or_default();
    let low = target.to_lowercase();
    let web = ["_proxy.exe", "chrome.exe", "msedge.exe"].iter().any(|e| low.ends_with(e)) && args.to_lowercase().contains("--app-id=");
    let name = p.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
    Link { path: p.to_string_lossy().into_owned(), name, target, args: args.trim().to_string(), web }
}

fn in_windows(low: &str) -> bool {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    low.starts_with(&format!("{win}\\"))
}

/// Ярлык ведёт на удаление, установку или вспомогательный файл.
fn service_target(low: &str) -> bool {
    has(low, &["unins", "setup", "installer", "helper", "crashpad"])
}

impl List {
    fn start_menu(&mut self, p: &Path, src: &str) {
        let k = read_link(p);
        let low = k.target.to_lowercase();
        if !k.web {
            let good = low.ends_with(".exe") && !service_target(&low) && Path::new(&k.target).exists();
            if !good || self.have.contains_key(&low) || in_windows(&low) || low.ends_with("likdom-hub.exe") {
                return;
            }
        }
        self.add(&k, low, src, false);
    }

    /// Программы без установщика — просто папка с .exe или скриптом, а ярлык на столе.
    fn desktop(&mut self, p: &Path, src: &str) {
        let k = read_link(p);
        let low = k.target.to_lowercase();
        let own = !k.args.is_empty() && low.rsplit_once('\\').is_some_and(|(_, f)| RUNNERS.contains(&f));
        let id = if own { format!("{low}|{}", k.args.to_lowercase()) } else { low.clone() };
        if !k.web {
            let ext = low.rsplit_once('.').map_or("", |(_, e)| e);
            let good = ["exe", "bat", "cmd", "py", "pyw", "jar"].contains(&ext) && !service_target(&low) && !low.ends_with("likdom-hub.exe");
            if !good || !Path::new(&k.target).exists() {
                return;
            }
            if let Some(it) = self.have.get(&id).and_then(|key| self.items.get_mut(key)) {
                it.insert("lnk".into(), json!(k.path));
                return;
            }
            if !own && in_windows(&low) {
                return;
            }
        }
        self.add(&k, id, src, true);
    }

    fn add(&mut self, k: &Link, id: String, src: &str, desk: bool) {
        let key = k.name.to_lowercase();
        if has(&key, &NOT_APP) {
            return;
        }
        if !k.web {
            self.have.insert(id, key.clone());
        }
        let new = !self.items.contains_key(&key);
        let dir = Path::new(&k.target).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let it = self.items.entry(key).or_insert_with(|| item(&k.name, "", "", &dir, None, src));
        if new || blank(it.get("exe")) {
            it.insert("exe".into(), json!(k.path));
            if desk {
                it.insert("desk".into(), json!(true));
            }
        }
        if desk {
            it.insert("lnk".into(), json!(k.path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_real_programs() {
        let v = scan().unwrap();
        let a = v.as_array().unwrap();
        assert!(a.len() > 10, "{}", a.len());
        for src in ["machine", "store"] {
            assert!(a.iter().any(|x| x["src"] == src), "{src}");
        }
        assert!(a.iter().all(|x| x["name"].as_str().is_some_and(|n| !n.is_empty())));
        if let Ok(p) = std::env::var("LIKDOM_DUMP") {
            std::fs::write(format!("{p}\\installed.json"), v.to_string()).unwrap();
        }
    }

    #[test]
    fn manifest_names() {
        let app = "<Package><Properties><DisplayName>A &amp; B</DisplayName></Properties><Applications><Application Id=\"x\"/></Applications></Package>";
        assert_eq!(manifest_title(app).as_deref(), Some("A & B"));
        assert_eq!(manifest_title("<Package><Properties><DisplayName>X</DisplayName></Properties><Applications/></Package>"), None, "нет приложений");
        assert_eq!(manifest_title(""), None);
    }

    #[test]
    fn same_program_is_one_record() {
        let mut l = List::default();
        let link = |name: &str, target: &str| Link { path: format!("C:\\d\\{name}.lnk"), name: name.into(), target: target.into(), args: String::new(), web: false };
        l.items.insert("prog".into(), item("Prog", "Firm", "1", "", None, "machine"));
        l.add(&link("Prog", "C:\\p\\prog.exe"), "c:\\p\\prog.exe".into(), "user", true);
        assert_eq!(l.items.len(), 1);
        let it = &l.items["prog"];
        assert_eq!((&it["publisher"], &it["exe"], &it["lnk"]), (&json!("Firm"), &json!("C:\\d\\Prog.lnk"), &json!("C:\\d\\Prog.lnk")));
        l.add(&link("Удалить Prog", "C:\\p\\x.exe"), "c:\\p\\x.exe".into(), "user", true);
        assert_eq!(l.items.len(), 1, "ярлык удаления — не программа");
        l.add(&link("Другая", "C:\\q\\q.exe"), "c:\\q\\q.exe".into(), "user", false);
        assert_eq!((&l.items["другая"]["location"], l.items["другая"].get("lnk")), (&json!("C:\\q"), None));
    }
}
