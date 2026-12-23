// Проверка на майнеры: известные имена, чужая программа под системным именем, команды пулов, скрытая нагрузка.
use crate::win::Wmi;
use serde_json::{json, Value};
use std::collections::HashMap;

const NAMES: [&str; 30] = [
    "xmrig", "nbminer", "t-rex", "lolminer", "gminer", "phoenixminer", "ethminer", "cgminer", "bfgminer", "cpuminer", "minerd", "nicehash", "excavator",
    "nanominer", "srbminer", "bzminer", "rigel", "teamredminer", "wildrig", "claymore", "kryptex", "ccminer", "ewbf", "bminer", "z-enemy", "nheqminer",
    "xmr-stak", "trexminer", "onezerominer", "dynexsolve",
];
const COMMANDS: [&str; 8] = ["stratum+tcp", "stratum+ssl", "--donate-level", "randomx", "kawpow", "ethash", "autolykos", "-o pool."];
const SYSTEM: [&str; 9] = ["svchost.exe", "csrss.exe", "lsass.exe", "smss.exe", "wininit.exe", "services.exe", "conhost.exe", "dwm.exe", "explorer.exe"];
const SAFE: [&str; 3] = ["avp.exe", "avpui.exe", "kpm.exe"];

/// Windows иногда отдаёт путь как \\?\C:\… или \??\C:\… — убираем приставку перед сравнением.
fn real_path(p: &str) -> String {
    p.strip_prefix("\\\\?\\").or_else(|| p.strip_prefix("\\??\\")).unwrap_or(p).to_lowercase()
}

/// Системное имя (svchost.exe…), а файл лежит вне папок Windows — маскировка.
fn masquerade(path: &str, name: &str, win: &str) -> bool {
    let p = real_path(path);
    let ok = |dir: &str| p.starts_with(&format!("{win}\\{dir}\\"));
    SYSTEM.contains(&name) && !p.is_empty() && !(ok("system32") || ok("syswow64") || ok("winsxs") || p == format!("{win}\\{name}"))
}

fn miner_name(base: &str) -> Option<&'static str> {
    NAMES.into_iter().find(|m| base.strip_prefix(m).is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_', '.'])))
}

fn miner_command(cmd: &str) -> Option<&'static str> {
    let c = cmd.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let word = |b: Option<char>| !b.is_some_and(|b| b.is_alphanumeric() || b == '_');
    if c.match_indices("rx/0").any(|(i, _)| word(c[..i].chars().next_back()) && word(c[i + 4..].chars().next())) {
        return Some("rx/0");
    }
    if c.contains("--coin monero") || c.contains("--coin=monero") {
        return Some("--coin monero");
    }
    COMMANDS.into_iter().find(|p| c.contains(p))
}

/// None — служба WMI не ответила: показываем прошлый результат.
pub fn scan() -> Option<Value> {
    let w = Wmi::open("ROOT\\CIMV2")?;
    let procs = w.query("Win32_Process", &["Name", "ExecutablePath", "CommandLine", "ProcessId", "WorkingSetSize"], "")?;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let load: HashMap<u64, f64> = w
        .all("Win32_PerfFormattedData_PerfProc_Process", &["IDProcess", "PercentProcessorTime"], "")
        .iter()
        .map(|p| (p.n("IDProcess"), p.n("PercentProcessorTime") as f64 / cores))
        .collect();
    let windows = crate::procs::visible_window_pids();
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let mut flagged = Vec::new();
    for p in &procs {
        let (name, path, cmd, pid) = (p.text("Name"), p.text("ExecutablePath"), p.text("CommandLine"), p.n("ProcessId"));
        let low = name.to_lowercase();
        if SAFE.contains(&low.as_str()) || pid <= 4 {
            continue;
        }
        let mut why = Vec::new();
        if let Some(m) = miner_name(low.strip_suffix(".exe").unwrap_or(&low)) {
            why.push(format!("name:{m}"));
        }
        if masquerade(&path, &low, &win) {
            why.push(format!("masq:{path}"));
        }
        if let Some(c) = miner_command(&cmd) {
            why.push(format!("cmd:{c}"));
        }
        let cpu = load.get(&pid).copied().unwrap_or(0.0);
        let dir = real_path(&path);
        if cpu > 35.0 && !windows.contains(&(pid as u32)) && ["\\temp\\", "\\downloads\\", "\\appdata\\roaming\\"].iter().any(|d| dir.contains(d)) {
            why.push("hidden_cpu".into());
        }
        if !why.is_empty() {
            let r1 = |x: f64| (x * 10.0).round() / 10.0;
            flagged.push(json!({
                "name": name, "pid": pid, "path": path, "cpu": r1(cpu), "ram_mb": r1(p.n("WorkingSetSize") as f64 / 1048576.0), "reasons": why,
            }));
        }
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let readable = procs.iter().filter(|p| !p.text("CommandLine").is_empty()).count();
    Some(json!({ "scanned": procs.len(), "cmd_readable": readable, "flagged": flagged, "at": at }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Настоящие файлы Windows с приставкой \\?\ — не маскировка; подделки вне папок Windows — маскировка.
    #[test]
    fn masquerade_check() {
        let win = "c:\\windows";
        for (path, name) in [
            ("\\\\?\\C:\\Windows\\system32\\conhost.exe", "conhost.exe"),
            ("\\??\\C:\\WINDOWS\\System32\\svchost.exe", "svchost.exe"),
            ("C:\\Windows\\explorer.exe", "explorer.exe"),
            ("C:\\Users\\x\\Temp\\notepad.exe", "notepad.exe"),
            ("", "svchost.exe"),
        ] {
            assert!(!masquerade(path, name, win), "{path}");
        }
        for (path, name) in [
            ("C:\\Users\\x\\AppData\\Local\\Temp\\svchost.exe", "svchost.exe"),
            ("\\\\?\\C:\\Users\\x\\Downloads\\conhost.exe", "conhost.exe"),
            ("C:\\Windows\\system32x\\lsass.exe", "lsass.exe"),
        ] {
            assert!(masquerade(path, name, win), "{path}");
        }
    }

    #[test]
    fn miner_signs() {
        assert_eq!((miner_name("xmrig"), miner_name("t-rex_v2"), miner_name("xmrigger")), (Some("xmrig"), Some("t-rex"), None));
        for cmd in ["x -o stratum+tcp://a:1", "x --coin=monero", "x --coin  Monero", "x -a rx/0", "x -o   pool.a.b", "RandomX"] {
            assert!(miner_command(cmd).is_some(), "{cmd}");
        }
        for cmd in ["", "notepad.exe a.txt", "x orx/01", "x --coins monero", "x -o out.txt"] {
            assert_eq!(miner_command(cmd), None, "{cmd}");
        }
    }

    /// Живая проверка на этом компьютере: настоящие системные процессы не подозреваем.
    #[test]
    fn real_scan_is_calm_about_windows() {
        let v = scan().expect("WMI");
        assert!(v["scanned"].as_u64().unwrap() > 20 && v["cmd_readable"].as_u64().unwrap() > 0, "{v}");
        for f in v["flagged"].as_array().unwrap() {
            let bad = f["reasons"].to_string().contains("masq:") && f["path"].as_str().unwrap_or("").to_lowercase().contains("\\windows\\system32\\");
            assert!(!bad, "{f}");
        }
        if let Ok(p) = std::env::var("LIKDOM_DUMP") {
            std::fs::write(format!("{p}\\miners.json"), v.to_string()).unwrap();
        }
    }
}
