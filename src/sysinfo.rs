// Монитор ПК: «паспорт железа» (один раз в фоне), живые метрики (WinAPI + PDH, без консольных окон),
// список всех установленных программ и проверка процессов на майнеры (по запросу, в фоне).
use serde_json::{json, Map, Value};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    lo: u32,
    hi: u32,
}
impl FileTime {
    fn v(self) -> u64 {
        ((self.hi as u64) << 32) | self.lo as u64
    }
}

#[repr(C)]
#[derive(Default)]
struct MemoryStatusEx {
    len: u32,
    load: u32,
    total: u64,
    avail: u64,
    total_pf: u64,
    avail_pf: u64,
    total_v: u64,
    avail_v: u64,
    avail_ext: u64,
}

#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus {
    ac: u8,
    flag: u8,
    percent: u8,
    saver: u8,
    life: u32,
    full_life: u32,
}

#[repr(C)]
#[derive(Default)]
struct SystemBatteryState {
    ac_online: u8,
    present: u8,
    charging: u8,
    discharging: u8,
    spare: [u8; 3],
    tag: u8,
    max_capacity: u32,
    remaining: u32,
    rate: i32,
    estimated: u32,
    alert1: u32,
    alert2: u32,
}

#[repr(C)]
struct PdhItem {
    name: *const u16,
    status: u32,
    value: f64,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GlobalMemoryStatusEx(m: *mut MemoryStatusEx) -> i32;
    fn GetSystemPowerStatus(s: *mut SystemPowerStatus) -> i32;
    fn GetTickCount64() -> u64;
}
#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(level: i32, inb: *const c_void, inl: u32, outb: *mut c_void, outl: u32) -> i32;
}
#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(q: isize, path: *const u16, user: usize, c: *mut isize) -> u32;
    fn PdhCollectQueryData(q: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(c: isize, fmt: u32, size: *mut u32, count: *mut u32, items: *mut PdhItem) -> u32;
}

const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_FMT: u32 = 0x200 | 0x8000; // double, без обрезки до 100
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PATHS: [&str; 11] = [
    r"\GPU Engine(*)\Utilization Percentage",
    r"\PhysicalDisk(_Total)\% Idle Time",
    r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
    r"\PhysicalDisk(_Total)\Disk Write Bytes/sec",
    r"\Network Interface(*)\Bytes Received/sec",
    r"\Network Interface(*)\Bytes Sent/sec",
    r"\Thermal Zone Information(*)\High Precision Temperature",
    r"\Thermal Zone Information(*)\% Passive Limit",
    r"\Processor Information(_Total)\% Processor Utility",
    r"\Processor Information(_Total)\% Processor Performance",
    r"\Processor Information(_Total)\Processor Frequency",
];

struct Pdh {
    q: isize,
    c: [isize; 11],
}

struct LiveState {
    pdh: Option<Pdh>,
    cpu_prev: Option<(u64, u64)>,
    drain: Option<f64>,
    drain_n: u32,
}

static LIVE: Mutex<LiveState> = Mutex::new(LiveState { pdh: None, cpu_prev: None, drain: None, drain_n: 0 });
static SPECS: Mutex<Option<Value>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: строка PDH с завершающим нулём внутри буфера, который ещё жив.
    unsafe {
        let mut n = 0;
        while *p.add(n) != 0 && n < 4096 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

fn pdh_open() -> Option<Pdh> {
    // SAFETY: обычный вызов PDH; строки живут до конца вызова.
    unsafe {
        let mut q = 0isize;
        if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
            return None;
        }
        let mut c = [0isize; 11];
        for (i, p) in PATHS.iter().enumerate() {
            let w = wide(p);
            if PdhAddEnglishCounterW(q, w.as_ptr(), 0, &mut c[i]) != 0 {
                c[i] = 0;
            }
        }
        PdhCollectQueryData(q);
        Some(Pdh { q, c })
    }
}

fn items(c: isize) -> Vec<(String, f64)> {
    if c == 0 {
        return Vec::new();
    }
    // SAFETY: буфер выровнен по 8 байт и не меньше размера, который вернула PDH.
    unsafe {
        let (mut size, mut count) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(c, PDH_FMT, &mut size, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u64; size as usize / 8 + 8];
        let p = buf.as_mut_ptr() as *mut PdhItem;
        if PdhGetFormattedCounterArrayW(c, PDH_FMT, &mut size, &mut count, p) != 0 {
            return Vec::new();
        }
        (0..count as usize)
            .filter_map(|i| {
                let it = &*p.add(i);
                (it.status <= 1 && it.value.is_finite()).then(|| (wstr(it.name), it.value))
            })
            .collect()
    }
}

fn first(c: isize) -> Option<f64> {
    items(c).into_iter().next().map(|x| x.1)
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Загрузка GPU как в Диспетчере задач: сумма по каждому движку, затем максимум по движкам.
pub fn gpu_from(items: &[(String, f64)]) -> Option<f64> {
    if items.is_empty() {
        return None;
    }
    let mut by: std::collections::HashMap<String, f64> = Default::default();
    for (n, v) in items {
        let key = n.find("luid_").map(|i| n[i..].to_string()).unwrap_or_else(|| n.clone());
        *by.entry(key).or_default() += v;
    }
    Some(by.values().cloned().fold(0.0, f64::max).min(100.0))
}

fn battery_live(st: &mut LiveState) -> Value {
    let mut sps = SystemPowerStatus::default();
    let mut bs = SystemBatteryState::default();
    // SAFETY: структуры нужного размера.
    let ok = unsafe {
        GetSystemPowerStatus(&mut sps) != 0
            && CallNtPowerInformation(5, std::ptr::null(), 0, &mut bs as *mut _ as *mut c_void, std::mem::size_of::<SystemBatteryState>() as u32) == 0
    };
    let ac = sps.ac == 1;
    let present = ok && bs.present != 0 && sps.flag & 128 == 0;
    if !present {
        return json!({ "present": false, "ac": ac || sps.ac == 255 });
    }
    let rate = if bs.rate == i32::MIN { None } else { Some(bs.rate) };
    let mut measured_s = Value::Null;
    if let Some(r) = rate.filter(|r| *r < 0 && !ac) {
        let w = (-r) as f64;
        st.drain = Some(st.drain.map_or(w, |d| d * 0.85 + w * 0.15));
        st.drain_n += 1;
        measured_s = json!(((bs.remaining as f64 / w) * 3600.0).round());
    }
    let full_est = match (st.drain, bs.max_capacity) {
        (Some(d), m) if d > 500.0 && m > 0 => json!(((m as f64 / d) * 3600.0).round()),
        _ => Value::Null,
    };
    json!({
        "present": true,
        "ac": ac,
        "percent": if sps.percent <= 100 { json!(sps.percent) } else { Value::Null },
        "charging": bs.charging != 0,
        "saver": sps.saver == 1,
        "rate_mw": rate,
        "remaining_mwh": bs.remaining,
        "full_mwh": bs.max_capacity,
        "win_left_s": if !ac && sps.life != u32::MAX { json!(sps.life) } else { Value::Null },
        "measured_left_s": measured_s,
        "drain_avg_mw": st.drain.map(|d| d.round()),
        "drain_samples": st.drain_n,
        "full_on_battery_s": full_est,
    })
}

/// Живые метрики — вызывается раз в ~2 с, только пока открыта панель ПК.
pub fn live_json() -> Vec<u8> {
    let mut g = match LIVE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if g.pdh.is_none() {
        g.pdh = pdh_open();
        std::thread::sleep(Duration::from_millis(300));
    }
    let mut o = Map::new();
    let (mut idle, mut kern, mut user) = (FileTime::default(), FileTime::default(), FileTime::default());
    // SAFETY: три FILETIME на стеке.
    if unsafe { GetSystemTimes(&mut idle, &mut kern, &mut user) } != 0 {
        let (busy_all, idle_v) = (kern.v() + user.v(), idle.v());
        if let Some((pb, pi)) = g.cpu_prev {
            let (db, di) = (busy_all.saturating_sub(pb), idle_v.saturating_sub(pi));
            if db > 0 {
                o.insert("cpu_sys".into(), json!(r1((db.saturating_sub(di)) as f64 / db as f64 * 100.0)));
            }
        }
        g.cpu_prev = Some((busy_all, idle_v));
    }
    if let Some(p) = &g.pdh {
        // SAFETY: хэндл запроса жив, пока жив процесс.
        unsafe { PdhCollectQueryData(p.q) };
        if let Some(u) = first(p.c[8]) {
            o.insert("cpu".into(), json!(r1(u.min(100.0))));
        }
        if let (Some(perf), Some(base)) = (first(p.c[9]), first(p.c[10])) {
            o.insert("cpu_mhz".into(), json!((perf / 100.0 * base).round()));
        }
        o.insert("gpu".into(), gpu_from(&items(p.c[0])).map_or(Value::Null, |x| json!(r1(x))));
        if let Some(idle) = first(p.c[1]) {
            o.insert("disk".into(), json!({ "busy": r1((100.0 - idle).clamp(0.0, 100.0)), "read": first(p.c[2]).map(f64::round), "write": first(p.c[3]).map(f64::round) }));
        }
        let rx = items(p.c[4]);
        let tx = items(p.c[5]);
        let net: Vec<Value> = rx
            .iter()
            .map(|(n, d)| json!({ "name": n, "down": d.round(), "up": tx.iter().find(|x| &x.0 == n).map_or(0.0, |x| x.1.round()) }))
            .collect();
        o.insert("net".into(), Value::Array(net));
        let pass = items(p.c[7]);
        let th: Vec<Value> = items(p.c[6])
            .into_iter()
            .filter(|(_, v)| *v > 2000.0)
            .map(|(n, v)| json!({ "zone": n, "c": r1(v / 10.0 - 273.15), "passive": pass.iter().find(|x| x.0 == n).map(|x| x.1.round()) }))
            .collect();
        o.insert("thermal".into(), Value::Array(th));
    }
    if !o.contains_key("cpu") {
        if let Some(c) = o.get("cpu_sys").cloned() {
            o.insert("cpu".into(), c);
        }
    }
    let mut m = MemoryStatusEx { len: std::mem::size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    // SAFETY: длина структуры выставлена.
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        o.insert("ram".into(), json!({ "total": m.total, "avail": m.avail, "load": m.load, "commit_total": m.total_pf, "commit_avail": m.avail_pf }));
    }
    let bat = battery_live(&mut g);
    o.insert("battery".into(), bat);
    // SAFETY: без аргументов.
    o.insert("uptime_s".into(), json!(unsafe { GetTickCount64() } / 1000));
    serde_json::to_vec(&Value::Object(o)).unwrap_or_else(|_| b"{}".to_vec())
}

// ---------- PowerShell в фоне (скрыто, с таймаутом) ----------

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn run_ps(script: &str, timeout: Duration) -> Option<Value> {
    // v0.5.2: длинные скрипты не помещаются в командную строку -EncodedCommand (лимит ~32 КБ), поэтому запускаем их из временного файла.
    let tmp = if script.len() > 6000 {
        let p = std::env::temp_dir().join(format!("likdom-ps-{}-{}.ps1", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(script.as_bytes());
        if std::fs::write(&p, bytes).is_ok() { Some(p) } else { None }
    } else {
        None
    };
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let child = Command::new(format!("{sys}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(match &tmp {
            Some(p) => vec!["-NoProfile".to_string(), "-NonInteractive".to_string(), "-ExecutionPolicy".to_string(), "Bypass".to_string(), "-File".to_string(), p.to_string_lossy().into_owned()],
            None => vec!["-NoProfile".to_string(), "-NonInteractive".to_string(), "-ExecutionPolicy".to_string(), "Bypass".to_string(), "-EncodedCommand".to_string(), b64(&utf16)],
        })
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => {
            if let Some(p) = &tmp {
                let _ = std::fs::remove_file(p);
            }
            return None;
        }
    };
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out, &mut v);
        v
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let bytes = reader.join().ok()?;
    if let Some(p) = &tmp {
        let _ = std::fs::remove_file(p);
    }
    let text = String::from_utf8_lossy(&bytes);
    serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).ok()
}

/// На занятом на 100 % процессоре скрипт идёт больше 90 с; окно в это время работает.
const SPECS_TIMEOUT: Duration = Duration::from_secs(240);
const SPECS_PS: &str = include_str!("specs.ps1");
const INSTALLED_PS: &str = include_str!("installed.ps1");
const MINERS_PS: &str = include_str!("miners.ps1");

pub fn start() {
    std::thread::spawn(|| {
        if let Ok(mut g) = LIVE.lock() {
            if g.pdh.is_none() {
                g.pdh = pdh_open();
            }
        }
        let v = run_ps(SPECS_PS, SPECS_TIMEOUT).unwrap_or_else(|| json!({ "error": true }));
        if let Ok(mut s) = SPECS.lock() {
            *s = Some(v);
        }
    });
}

pub fn specs_json() -> Vec<u8> {
    let v = SPECS.lock().ok().and_then(|g| g.clone());
    let v = match v {
        Some(mut v) => {
            if let Some(o) = v.as_object_mut() {
                o.insert("ready".into(), json!(true));
            }
            v
        }
        None => json!({ "ready": false }),
    };
    serde_json::to_vec(&v).unwrap_or_else(|_| b"{}".to_vec())
}

// ---------- кеш фоновых сканов (установленные программы, майнеры) ----------

struct Scan {
    data: Option<Value>,
    at: Option<Instant>,
    busy: bool,
}

static INSTALLED: Mutex<Scan> = Mutex::new(Scan { data: None, at: None, busy: false });
static MINERS: Mutex<Scan> = Mutex::new(Scan { data: None, at: None, busy: false });

fn cached(cell: &'static Mutex<Scan>, script: &'static str, max_age: Duration, refresh: bool) -> Value {
    let mut g = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let stale = refresh || g.at.map_or(true, |t| t.elapsed() > max_age);
    let started = stale && !g.busy;
    if started {
        g.busy = true;
        std::thread::spawn(move || {
            let v = run_ps(script, Duration::from_secs(120));
            if let Ok(mut g) = cell.lock() {
                if let Some(v) = v {
                    g.data = Some(v);
                }
                g.at = Some(Instant::now());
                g.busy = false;
            }
        });
    }
    json!({ "ready": g.data.is_some(), "busy": g.busy, "started": started, "data": g.data.clone() })
}

pub fn installed_json(refresh: bool) -> Value {
    cached(&INSTALLED, INSTALLED_PS, Duration::from_secs(600), refresh)
}

pub fn miners_json() -> Vec<u8> {
    serde_json::to_vec(&cached(&MINERS, MINERS_PS, Duration::from_secs(12), false)).unwrap_or_else(|_| b"{}".to_vec())
}

/// PID можно завершать из «Проверки на майнеры», только если он есть в последнем списке подозрительных.
pub fn flagged_pid(pid: u32) -> bool {
    MINERS
        .lock()
        .ok()
        .and_then(|g| g.data.clone())
        .and_then(|d| d.get("flagged").and_then(Value::as_array).cloned())
        .map_or(false, |a| a.iter().any(|f| f.get("pid").and_then(Value::as_u64) == Some(pid as u64)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_reference() {
        assert_eq!(b64(b"Man"), "TWFu");
        assert_eq!(b64(b"Ma"), "TWE=");
        assert_eq!(b64(b"M"), "TQ==");
    }

    #[test]
    fn gpu_sums_per_engine_then_max() {
        let v = vec![
            ("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(), 10.0),
            ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(), 15.0),
            ("pid_2_luid_0x0_0x1_phys_0_eng_1_engtype_VideoDecode".to_string(), 30.0),
        ];
        assert_eq!(gpu_from(&v), Some(30.0));
        assert_eq!(gpu_from(&[]), None);
    }

    #[test]
    fn live_metrics_are_real() {
        let _ = live_json();
        std::thread::sleep(Duration::from_millis(1200));
        let v: Value = serde_json::from_slice(&live_json()).unwrap();
        assert!(v["cpu"].as_f64().is_some(), "{v}");
        assert!(v["ram"]["total"].as_u64().unwrap() > 1 << 30);
        if let Ok(p) = std::env::var("LIKDOM_DUMP") {
            std::fs::write(format!("{p}\\live.json"), v.to_string()).unwrap();
        }
    }

    /// Real Windows files with the \\?\ prefix are not "masquerade"; fakes outside Windows still are.
    #[test]
    fn miners_masq_check() {
        let head = MINERS_PS.split("# --- scan").next().unwrap();
        let probe = r#"
$w=$env:SystemRoot
[ordered]@{
 real_prefixed=(Test-Masq ('\\?\'+$w+'\system32\conhost.exe') 'conhost.exe')
 real_nt=(Test-Masq ('\??\'+$w.ToUpper()+'\System32\svchost.exe') 'svchost.exe')
 real_plain=(Test-Masq ($w+'\explorer.exe') 'explorer.exe')
 fake_temp=(Test-Masq 'C:\Users\x\AppData\Local\Temp\svchost.exe' 'svchost.exe')
 fake_prefixed=(Test-Masq '\\?\C:\Users\x\Downloads\conhost.exe' 'conhost.exe')
 fake_lookalike=(Test-Masq ($w+'\system32x\lsass.exe') 'lsass.exe')
 other_name=(Test-Masq 'C:\Users\x\Temp\notepad.exe' 'notepad.exe')
} | ConvertTo-Json -Compress"#;
        let v = run_ps(&format!("{head}\n{probe}"), Duration::from_secs(60)).expect("probe");
        for k in ["real_prefixed", "real_nt", "real_plain", "other_name"] {
            assert_eq!(v[k], false, "{k}: {v}");
        }
        for k in ["fake_temp", "fake_prefixed", "fake_lookalike"] {
            assert_eq!(v[k], true, "{k}: {v}");
        }
        // Full scan on this PC: genuine system processes must not be flagged as masquerade.
        let m = run_ps(MINERS_PS, Duration::from_secs(90)).expect("scan");
        for f in m["flagged"].as_array().unwrap() {
            let r = f["reasons"].to_string();
            assert!(!(r.contains("masq:") && f["path"].as_str().unwrap_or("").to_lowercase().contains("\\windows\\system32\\")), "{f}");
        }
    }

    #[test]
    fn specs_script_returns_hardware() {
        let v = run_ps(SPECS_PS, SPECS_TIMEOUT).expect("specs");
        assert!(v["cpu"][0]["name"].as_str().map_or(false, |s| !s.is_empty()), "{v}");
        if let Ok(p) = std::env::var("LIKDOM_DUMP") {
            std::fs::write(format!("{p}\\specs.json"), v.to_string()).unwrap();
            let i = run_ps(INSTALLED_PS, Duration::from_secs(120)).unwrap();
            std::fs::write(format!("{p}\\installed.json"), i.to_string()).unwrap();
            let m = run_ps(MINERS_PS, Duration::from_secs(60)).unwrap();
            std::fs::write(format!("{p}\\miners.json"), m.to_string()).unwrap();
        }
    }
}
