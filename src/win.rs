// Прямые обращения к Windows без посредников: WMI (сведения о железе и процессах), реестр, HTTPS.
// До v0.5.16 это делал скрытый PowerShell — медленно и подозрительно для антивирусов.
use serde_json::{json, Map, Value};
use std::ffi::c_void;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

// ---------- WMI ----------

/// Один ответ WMI на строку не ждём дольше: зависшая служба не должна навсегда занять фоновый поток.
const WMI_WAIT_MS: i32 = 60_000;

pub struct Wmi(IWbemServices);

/// Строка ответа: имя свойства → значение. 64-битные числа WMI отдаёт текстом, поэтому числа читать через n().
pub struct Row(Map<String, Value>);

impl Wmi {
    pub fn open(namespace: &str) -> Option<Wmi> {
        // SAFETY: обычные вызовы COM; поток мог быть уже инициализирован — это не ошибка.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let empty = BSTR::new();
            let services = locator
                .ConnectServer(&BSTR::from(namespace), &empty, &empty, &empty, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &empty, None)
                .ok()?;
            // 10 — RPC_C_AUTHN_WINNT, 0 — RPC_C_AUTHZ_NONE: так требует документация WMI.
            CoSetProxyBlanket(&services, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
            Some(Wmi(services))
        }
    }

    /// None — класса нет, не хватило прав или служба не ответила. `filter` — условие WHERE или пусто.
    pub fn query(&self, class: &str, props: &[&str], filter: &str) -> Option<Vec<Row>> {
        let mut q = format!("SELECT {} FROM {class}", props.join(","));
        if !filter.is_empty() {
            q.push_str(&format!(" WHERE {filter}"));
        }
        let names: Vec<HSTRING> = props.iter().map(|p| HSTRING::from(*p)).collect();
        let mut out = Vec::new();
        // SAFETY: объекты и VARIANT освобождаются сами, строки живут до конца вызова.
        unsafe {
            let rows = self
                .0
                .ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
                .ok()?;
            loop {
                let mut one = [None];
                let mut n = 0u32;
                let hr = rows.Next(WMI_WAIT_MS, &mut one, &mut n);
                // 0x40004 — WBEM_S_TIMEDOUT
                if hr.is_err() || hr.0 == 0x40004 {
                    return None;
                }
                let Some(obj) = one[0].take() else { break };
                let mut m = Map::new();
                for (p, name) in props.iter().zip(&names) {
                    let mut v = VARIANT::default();
                    let mut cim = 0i32;
                    if obj.Get(name, 0, &mut v, Some(&mut cim), None).is_ok() {
                        m.insert((*p).into(), value(&v, cim));
                    }
                }
                out.push(Row(m));
            }
        }
        Some(out)
    }

    pub fn all(&self, class: &str, props: &[&str], filter: &str) -> Vec<Row> {
        self.query(class, props, filter).unwrap_or_default()
    }

    pub fn first(&self, class: &str, props: &[&str]) -> Option<Row> {
        self.all(class, props, "").into_iter().next()
    }
}

fn value(v: &VARIANT, cim: i32) -> Value {
    // SAFETY: читаем только то поле объединения, на которое указывает vt.
    unsafe {
        let a = &v.Anonymous.Anonymous;
        let u = &a.Anonymous;
        match a.vt {
            VT_BSTR => json!(u.bstrVal.to_string()),
            VT_BOOL => json!(u.boolVal.0 != 0),
            // uint32 приезжает как знаковое число
            VT_I4 if cim == CIM_UINT32.0 => json!(u.lVal as u32),
            VT_I4 => json!(u.lVal),
            VT_I2 => json!(u.iVal),
            VT_UI1 => json!(u.bVal),
            VT_R4 => json!(u.fltVal),
            VT_R8 => json!(u.dblVal),
            t if t.0 == VT_ARRAY.0 | VT_I4.0 && !u.parray.is_null() => {
                let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(u.parray, 1), SafeArrayGetUBound(u.parray, 1)) else { return Value::Null };
                (lo..=hi)
                    .filter_map(|i| {
                        let mut x = 0i32;
                        SafeArrayGetElement(u.parray, &i, &mut x as *mut i32 as *mut c_void).ok().map(|_| json!(x))
                    })
                    .collect()
            }
            _ => Value::Null,
        }
    }
}

impl Row {
    /// Текст без пробелов по краям; нет значения — null.
    pub fn s(&self, k: &str) -> Value {
        match self.0.get(k) {
            Some(Value::String(s)) => json!(s.trim()),
            Some(Value::Null) | None => Value::Null,
            Some(v) => json!(v.to_string()),
        }
    }

    pub fn text(&self, k: &str) -> String {
        self.s(k).as_str().unwrap_or("").to_string()
    }

    /// Число; нет значения — 0.
    pub fn n(&self, k: &str) -> u64 {
        match self.0.get(k) {
            Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
            Some(v) => v.as_u64().unwrap_or(0),
            None => 0,
        }
    }

    pub fn b(&self, k: &str) -> bool {
        self.0.get(k).and_then(Value::as_bool).unwrap_or(false)
    }

    /// Дата CIM «20250828000000.000000-000» → «2025-08-28».
    pub fn date(&self, k: &str) -> Value {
        let s = self.text(k);
        match (s.get(0..4), s.get(4..6), s.get(6..8)) {
            (Some(y), Some(m), Some(d)) if s.as_bytes()[..8].iter().all(u8::is_ascii_digit) => json!(format!("{y}-{m}-{d}")),
            _ => Value::Null,
        }
    }

    /// Текст, который WMI хранит массивом кодов символов.
    pub fn chars(&self, k: &str) -> String {
        let codes = self.0.get(k).and_then(Value::as_array).into_iter().flatten();
        codes.filter_map(|c| c.as_u64().filter(|c| *c != 0).and_then(|c| char::from_u32(c as u32))).collect::<String>().trim().to_string()
    }
}

// ---------- реестр (только чтение) ----------

pub use windows::Win32::System::Registry::{HKEY_CURRENT_USER as HKCU, HKEY_LOCAL_MACHINE as HKLM};

pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: ключ открыт нами в open().
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    pub fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut h = HKEY::default();
        // SAFETY: строка живёт до конца вызова, ключ закрывает Drop.
        (unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut h) } == ERROR_SUCCESS).then_some(Key(h))
    }

    /// Имена вложенных ключей.
    pub fn keys(&self) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let mut buf = [0u16; 256]; // 255 символов — предел длины имени ключа
            let mut len = buf.len() as u32;
            // SAFETY: буфер и его длина верны.
            if unsafe { RegEnumKeyExW(self.0, out.len() as u32, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) } != ERROR_SUCCESS {
                return out;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
    }

    /// Значение как есть; %ПЕРЕМЕННЫЕ% в строках Windows раскрывает сама.
    fn get(&self, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let name = HSTRING::from(name);
        let mut buf = vec![0u8; 1024];
        for _ in 0..4 {
            let mut len = buf.len() as u32;
            let mut ty = REG_VALUE_TYPE::default();
            // SAFETY: буфер и его длина верны, строка имени живёт до конца вызова.
            let r = unsafe { RegGetValueW(self.0, PCWSTR::null(), &name, RRF_RT_ANY, Some(&mut ty), Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
            if r == ERROR_SUCCESS {
                buf.truncate(len as usize);
                return Some((ty, buf));
            }
            if r != ERROR_MORE_DATA {
                return None;
            }
            buf = vec![0; (len as usize).max(buf.len() * 2)];
        }
        None
    }

    pub fn bytes(&self, name: &str) -> Vec<u8> {
        self.get(name).map(|v| v.1).unwrap_or_default()
    }

    /// Строка или число текстом; нет значения — пусто.
    pub fn text(&self, name: &str) -> String {
        match self.get(name) {
            Some((REG_SZ | REG_EXPAND_SZ, b)) => {
                let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                String::from_utf16_lossy(&u)
            }
            Some((REG_DWORD | REG_QWORD, _)) => self.num(name).to_string(),
            _ => String::new(),
        }
    }

    /// Число (DWORD, QWORD или до 8 байт двоичных данных); нет значения — 0.
    pub fn num(&self, name: &str) -> u64 {
        self.get(name).filter(|v| v.0 != REG_SZ).map_or(0, |(_, b)| b.iter().take(8).rev().fold(0, |n, x| n << 8 | *x as u64))
    }
}

// ---------- HTTPS ----------

struct Net(*mut c_void);

impl Net {
    fn new(h: *mut c_void) -> Option<Net> {
        (!h.is_null()).then_some(Net(h))
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        // SAFETY: хэндл не нулевой и закрывается один раз.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// GET по HTTPS. Прокси берём из настроек Windows, сертификат проверяет Windows, переход на http запрещён.
/// None — нет сети, ответ не 200, больше `max` байт или дольше `limit`.
pub fn https_get(url: &str, max: usize, limit: Duration) -> Option<Vec<u8>> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let start = Instant::now();
    // SAFETY: хэндлы закрывает Drop (в обратном порядке), буферы и строки живут до конца вызовов.
    unsafe {
        let session = Net::new(WinHttpOpen(w!("likdom-hub"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 20_000, 20_000).ok()?;
        let conn = Net::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let path = HSTRING::from(format!("/{path}"));
        let req = Net::new(WinHttpOpenRequest(conn.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut len) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(req.0, what, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut()).ok()?;
        if status != 200 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n).ok()?;
            if n == 0 {
                return Some(out);
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > max || start.elapsed() > limit {
                return None;
            }
        }
    }
}

// ---------- системная утилита без окна ----------

/// Запускает программу из System32 без консольного окна и ждёт её; дольше `limit` — останавливает.
pub fn tool(exe: &str, args: &[&std::ffi::OsStr], limit: Duration) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut cmd = Command::new(Path::new(&sys).join("System32").join(exe));
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let Ok(mut child) = cmd.spawn() else { return false };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmi_and_registry_read_real_values() {
        let c = Wmi::open("ROOT\\CIMV2").expect("WMI");
        let os = c.first("Win32_OperatingSystem", &["Caption", "TotalVisibleMemorySize", "LastBootUpTime"]).expect("строка");
        assert!(os.text("Caption").contains("Windows"));
        assert!(os.n("TotalVisibleMemorySize") > 1 << 20, "uint64 приходит текстом, но читается числом");
        assert!(os.date("LastBootUpTime").as_str().is_some_and(|d| d.len() == 10 && d.starts_with("20")));
        assert!(c.query("Net_Takogo_Klassa", &["Name"], "").is_none());

        let k = Key::open(HKLM, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion").expect("ключ");
        assert!(k.text("ProductName").contains("Windows"));
        assert_eq!(k.num("CurrentMajorVersionNumber"), 10);
        assert_eq!((k.text("net_takogo"), k.num("net_takogo")), (String::new(), 0));
        assert!(k.keys().iter().any(|n| n.eq_ignore_ascii_case("Winlogon")));
        assert!(Key::open(HKLM, "SOFTWARE\\net_takogo_klyucha").is_none());
    }

    #[test]
    fn only_https_addresses() {
        assert!(https_get("http://example.com/", 10, Duration::from_secs(1)).is_none());
        assert!(https_get("file:///C:/Windows/win.ini", 10, Duration::from_secs(1)).is_none());
    }
}
