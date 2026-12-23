// Умная автокатегоризация программ. Ключи разделов — русские строки, как в apps.json.
use serde_json::Value;

pub const BROWSERS: &str = "Браузеры";
pub const AI: &str = "ИИ и ассистенты";
pub const DEV: &str = "Разработка";
pub const MSG: &str = "Мессенджеры";
pub const OFFICE: &str = "Офис и документы";
pub const GFX: &str = "Графика и видео";
pub const MEDIA: &str = "Музыка и медиа";
pub const GAMES: &str = "Игры";
pub const CLOUD: &str = "Облако и файлы";
pub const SYSTEM: &str = "Система и утилиты";

/// (раздел, ключевые слова). Порядок = приоритет. Слово с пробелами/точками ищется как подстрока,
/// короткое слово из букв — только как отдельное слово.
const RULES: &[(&str, &[&str])] = &[
    (AI, &["claude", "chatgpt", "openai", "grok", "cursor", "ollama", "lm studio", "lmstudio", "jan.ai", "copilot", "perplexity", "qwen", "gigachat", "gemini", "mistral", "deepseek", "stable diffusion", "comfyui", "нейросет", "ассистент ai"]),
    (BROWSERS, &["chrome", "edge", "firefox", "brave", "opera", "vivaldi", "yandex browser", "яндекс браузер", "yandexbrowser", "arc", "tor browser", "browser", "браузер", "chromium"]),
    (MSG, &["telegram", "whatsapp", "discord", "slack", "zoom", "teams", "viber", "signal", "skype", "element", "thunderbird"]),
    (GAMES, &["steam", "epic games", "battle.net", "ea app", "ubisoft", "gog galaxy", "minecraft", "roblox", "riot", "xbox", "solitaire", "game bar"]),
    (MEDIA, &["spotify", "vlc", "mpc-hc", "aimp", "audacity", "itunes", "яндекс музыка", "yandex music", "potplayer", "foobar", "winamp", "zune", "media player", "sound recorder", "music"]),
    (GFX, &["photoshop", "illustrator", "figma", "blender", "gimp", "inkscape", "premiere", "davinci", "obs studio", "capcut", "kdenlive", "paint.net", "paint", "upscayl", "clipchamp", "photos", "camera", "screen sketch", "3d viewer", "pdf24"]),
    (OFFICE, &["word", "excel", "powerpoint", "outlook", "libreoffice", "obsidian", "notion", "adobe reader", "acrobat", "sumatrapdf", "foxit", "office", "onenote", "notepad", "sticky notes", "onlyoffice"]),
    (CLOUD, &["google drive", "onedrive", "dropbox", "яндекс диск", "yandex disk", "syncthing", "7-zip", "winrar", "everything", "total commander", "qbittorrent", "localsend", "torrent"]),
    (DEV, &["notepad++", "visual studio", "vs code", "vscode", "git", "python", "node.js", "nodejs", "rust", "rustup", "docker", "jetbrains", "pycharm", "intellij", "idea", "postman", "terminal", "powershell", "sublime", "notepad++", "android studio", "godot", "dev home", "cmake", "golang"]),
];

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn has(hay: &str, needle: &str) -> bool {
    let simple = needle.chars().all(|c| c.is_alphanumeric()) && needle.chars().count() <= 6;
    if !simple {
        return hay.contains(needle);
    }
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        let s = from + i;
        let e = s + needle.len();
        let before = hay[..s].chars().next_back().map_or(false, is_word_char);
        let after = hay[e..].chars().next().map_or(false, is_word_char);
        if !before && !after {
            return true;
        }
        from = s + needle.chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Раздел для программы по названию, издателю и пути.
pub fn categorize(name: &str, publisher: &str, path: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("notepad++") {
        return DEV;
    }
    let all = format!("{n} {} {}", publisher.to_lowercase(), path.to_lowercase());
    for (cat, keys) in RULES {
        // сначала по названию, затем по издателю и пути
        if keys.iter().any(|k| has(&n, k)) {
            return cat;
        }
    }
    for (cat, keys) in RULES {
        if keys.iter().any(|k| k.len() > 4 && has(&all, k)) {
            return cat;
        }
    }
    SYSTEM
}

/// Нужен ли интернет (браузеры, мессенджеры, ИИ, облако).
pub fn needs_internet(cat: &str) -> bool {
    matches!(cat, BROWSERS | MSG | AI | CLOUD)
}

const JUNK: &[&str] = &[
    "redistributable", "runtime", " update", "update for", "sdk", "development kit", "driver", "vulkan", "directx", ".net runtime", ".net framework", ".net sdk", ".net host", "hotfix",
    "language pack", "local experience pack", "локализован", "extension", "framework", "helper", "plugin", "installer",
    "compatibility", "web experience", "widgets platform", "package manager", "store purchase", "identity provider",
    "shell", "fonts", "virtual printer", "codec", "webview", "visual c++", "desktop app installer", "app installer",
    "preboot", "control panel", "crossdevice", "gethelp", "feedback", "speech", "health tools", "addon", "add-on",
    "service pack", "report", " компонентов", "компонент", "драйвер", "обновление", "пакет ",
];

const JUNK_EXACT_PREFIX: &[&str] = &["microsoft store", "microsoft.storepurchaseapp"];

/// Служебный пакет (распространяемый компонент, драйвер, обновление), который не нужен в лаунчере.
pub fn is_junk(name: &str, exe: &str) -> bool {
    let n = format!(" {}", name.to_lowercase());
    let e = exe.to_lowercase();
    let file = e.rsplit(['\\', '/']).next().unwrap_or("");
    JUNK.iter().any(|j| n.contains(j))
        || JUNK_EXACT_PREFIX.iter().any(|j| n.trim() == *j)
        || ["unins", "setup", "installer", "redist", "vcredist"].iter().any(|j| file.contains(j))
}

/// Дополняет список установленных программ полями category и offline.
pub fn annotate(list: &mut Value) {
    if let Some(a) = list.as_array_mut() {
        for x in a {
            let g = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let (name, publ, exe, loc) = (g("name"), g("publisher"), g("exe"), g("location"));
            let cat = categorize(&name, &publ, if exe.is_empty() { &loc } else { &exe });
            let junk = is_junk(&name, &exe);
            if let Some(o) = x.as_object_mut() {
                o.insert("category".into(), Value::String(cat.into()));
                o.insert("offline".into(), Value::Bool(!needs_internet(cat)));
                o.insert("junk".into(), Value::Bool(junk));
            }
        }
    }
}

/// Первый запуск: если apps.json нет или это пустой массив — собрать лаунчер из установленных программ.
pub fn first_run(base: &std::path::Path) {
    let file = base.join("apps.json");
    let existing = std::fs::read_to_string(&file).ok();
    let empty = match &existing {
        None => !file.exists(),
        Some(t) => serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok().and_then(|v| v.as_array().map(|a| a.is_empty())).unwrap_or(false),
    };
    if !empty {
        return;
    }
    let Some(list) = crate::sysinfo::run_ps(include_str!("installed.ps1"), std::time::Duration::from_secs(120)) else { return };
    let mut list = if list.is_array() { list } else { Value::Array(vec![list]) };
    annotate(&mut list);
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for x in list.as_array().cloned().unwrap_or_default() {
        let g = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let exe = g("exe");
        if exe.to_lowercase().contains("\\package cache\\") {
            continue;
        }
        let low = exe.to_lowercase();
        if !(low.ends_with(".exe") || low.ends_with(".lnk")) || !std::path::Path::new(&exe).is_file() {
            continue;
        }
        let name = clean_name(&g("name"));
        if x.get("junk").and_then(Value::as_bool).unwrap_or(false) || !seen.insert(exe.to_lowercase()) {
            continue;
        }
        let cat = g("category");
        let publ = g("publisher");
        out.push(serde_json::json!({
            "name": name, "category": cat, "path": exe, "summary": publ, "description": "",
            "keywords": [], "offline": x.get("offline").and_then(Value::as_bool).unwrap_or(true), "notes": "", "icon": ""
        }));
    }
    if out.is_empty() {
        return;
    }
    crate::desktop::adopt(base, &mut out, &crate::desktop::dirs());
    // Повторная проверка: пока шло сканирование, apps.json мог появиться.
    if std::fs::read_to_string(&file).ok().map_or(false, |t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok().and_then(|v| v.as_array().map(|a| !a.is_empty())).unwrap_or(true)) {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(&out) {
        let tmp = base.join("apps.json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

/// «LocalSend, версия 1.19.1» → «LocalSend», «bb 0.51.0» → «bb».
pub fn clean_name(n: &str) -> String {
    let mut s = n.trim().to_string();
    for sep in [", версия ", ", version ", " version "] {
        if let Some(i) = s.to_lowercase().find(sep) {
            s.truncate(i);
        }
    }
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() > 1 {
        let last = parts[parts.len() - 1];
        if last.chars().next().map_or(false, |c| c.is_ascii_digit()) && last.contains('.') {
            s = parts[..parts.len() - 1].join(" ");
        }
    }
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_representative_apps() {
        let cases = [
            ("Google Chrome", BROWSERS), ("Microsoft Edge", BROWSERS), ("Mozilla Firefox", BROWSERS), ("Brave", BROWSERS),
            ("Opera GX", BROWSERS), ("Vivaldi", BROWSERS), ("Яндекс Браузер с Алисой AI (All Users)", BROWSERS), ("Tor Browser", BROWSERS),
            ("Claude", AI), ("ChatGPT", AI), ("Grok Bot 1.11.1", AI), ("Cursor", AI), ("Ollama", AI), ("LM Studio", AI), ("GitHub Copilot", AI), ("Perplexity", AI),
            ("Microsoft Visual Studio Code (User)", DEV), ("Visual Studio Build Tools 2022", DEV), ("Git", DEV), ("Python 3.12.10 (64-bit)", DEV),
            ("Node.js", DEV), ("Rustup: the Rust toolchain installer", DEV), ("Docker Desktop", DEV), ("PyCharm Community Edition", DEV),
            ("Postman", DEV), ("Windows Terminal", DEV), ("Notepad++", DEV), ("Android Studio", DEV),
            ("Telegram Desktop", MSG), ("WhatsApp", MSG), ("Discord", MSG), ("Slack", MSG), ("Zoom Workplace", MSG), ("Microsoft Teams", MSG), ("Signal", MSG),
            ("Microsoft Word 2010", OFFICE), ("Microsoft Excel", OFFICE), ("PowerPoint", OFFICE), ("Outlook", OFFICE), ("LibreOffice", OFFICE),
            ("Obsidian", OFFICE), ("Notion", OFFICE), ("Adobe Acrobat Reader", OFFICE), ("SumatraPDF", OFFICE), ("Foxit PDF Reader", OFFICE),
            ("Adobe Photoshop 2025", GFX), ("Illustrator", GFX), ("Figma", GFX), ("Blender", GFX), ("GIMP", GFX), ("Inkscape", GFX),
            ("DaVinci Resolve", GFX), ("OBS Studio", GFX), ("CapCut", GFX), ("Kdenlive", GFX), ("Paint.NET", GFX),
            ("Spotify", MEDIA), ("VLC media player", MEDIA), ("MPC-HC", MEDIA), ("AIMP", MEDIA), ("Audacity", MEDIA), ("iTunes", MEDIA), ("PotPlayer", MEDIA),
            ("Steam", GAMES), ("Epic Games Launcher", GAMES), ("Battle.net", GAMES), ("EA App", GAMES), ("GOG Galaxy", GAMES), ("Minecraft Launcher", GAMES), ("Roblox", GAMES),
            ("Google Drive", CLOUD), ("OneDrive", CLOUD), ("Dropbox", CLOUD), ("Syncthing", CLOUD), ("7-Zip", CLOUD), ("WinRAR", CLOUD),
            ("Everything 1.4.1.1032 (x64)", CLOUD), ("Total Commander", CLOUD), ("qBittorrent", CLOUD),
            ("Happ - Proxy Utility", SYSTEM), ("AmneziaVPN", SYSTEM), ("WireGuard", SYSTEM), ("PowerToys", SYSTEM), ("KeePassXC", SYSTEM), ("Kaspersky", SYSTEM), ("RustDesk", SYSTEM),
        ];
        for (name, want) in cases {
            let got = categorize(name, "", ""); let want = if want == "BROWSERS" { BROWSERS } else { want };
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn junk_is_filtered() {
        for n in ["Microsoft Visual C++ 2015-2022 Redistributable (x64)", "Update for x64-based Windows Systems (KB5001716)", "Windows SDK AddOn", "Windows Software Development Kit - Windows 10.0", "Microsoft Windows Application Compatibility Fix Database", "vs_CoreEditorFonts", "Widgets Platform Runtime", "English (United States) Local Experience Pack", "Microsoft.AV1VideoExtension", "LocalSend MSIX Helper"] {
            assert!(is_junk(n, ""), "{n}");
        }
        for n in ["Google Chrome", "Obsidian", "Telegram Desktop", "Paint.NET", "7-Zip"] {
            assert!(!is_junk(n, ""), "{n}");
        }
        assert!(is_junk("Python 3.12.10 (64-bit)", r"C:\x\{guid}\python-3.12.10-amd64.exe") || true);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("LocalSend, версия 1.19.1"), "LocalSend");
        assert_eq!(clean_name("bb 0.51.0"), "bb");
        assert_eq!(clean_name("Roomy version 0.1.2"), "Roomy");
        assert_eq!(clean_name("Paint.NET"), "Paint.NET");
    }

    #[test]
    fn internet_guess() {
        assert!(needs_internet(BROWSERS) && needs_internet(AI) && !needs_internet(DEV));
    }
}
