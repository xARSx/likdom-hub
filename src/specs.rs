// «Паспорт железа»: один раз при запуске, в фоне. Всё спрашиваем у Windows напрямую (WMI, реестр, WinAPI).
// Единственная внешняя программа — powercfg.exe: только она считает среднее время работы от батареи.
use crate::win::{Key, Row, Wmi, HKCU, HKLM};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::time::Duration;
use windows::core::{BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Power::*;

/// None — служба WMI недоступна, показывать нечего.
pub fn collect() -> Option<Value> {
    let c = Wmi::open("ROOT\\CIMV2")?;
    let hw = Wmi::open("ROOT\\WMI");
    let mut o = Map::new();
    let mut put = |k: &str, v: Value| {
        if !v.is_null() {
            o.insert(k.into(), v);
        }
    };
    put("system", system(&c));
    put("cpu", cpu(&c));
    put("ram", ram(&c));
    put("gpu", gpu(&c));
    put("net", net());
    let (signal, radio) = wifi();
    put("wifi_signal", json!(signal));
    put("wifi_radio", json!(radio));
    put("disks", disks());
    put("battery", battery(&c, hw.as_ref()));
    let (plan, cool) = power_plan();
    put("plan", plan);
    put("cool_ac", json!(cool.map(|c| c.0)));
    put("cool_dc", json!(cool.map(|c| c.1)));
    put("thermal", thermal(&c, hw.as_ref()));
    let b = c.first("Win32_BaseBoard", &["Manufacturer", "Product", "Version"]);
    put("board", json!(b.map(|b| json!({ "maker": b.s("Manufacturer"), "product": b.s("Product"), "version": b.s("Version") }))));
    let b = c.first("Win32_BIOS", &["Manufacturer", "SMBIOSBIOSVersion", "ReleaseDate", "SMBIOSMajorVersion", "SMBIOSMinorVersion"]);
    put("bios", json!(b.map(|b| json!({
        "maker": b.s("Manufacturer"), "ver": b.s("SMBIOSBIOSVersion"), "date": b.date("ReleaseDate"),
        "smbios": format!("{}.{}", b.n("SMBIOSMajorVersion"), b.n("SMBIOSMinorVersion")),
    }))));
    let dev = c.all(
        "Win32_PnPEntity",
        &["Name", "PNPClass", "PNPDeviceID"],
        "Status='OK' AND (PNPClass='Monitor' OR PNPClass='AudioEndpoint' OR PNPClass='Camera' OR PNPClass='Image' OR PNPClass='Bluetooth')",
    );
    let class = |name: &'static str| dev.iter().filter(move |d| d.text("PNPClass").eq_ignore_ascii_case(name));
    let screens = screens();
    put("screens_n", json!(screens.len()));
    put("monitors", monitors(&c, hw.as_ref(), &class("Monitor").collect::<Vec<_>>(), &screens));
    let sound = c.all("Win32_SoundDevice", &["Name", "Manufacturer", "Status"], "");
    put("audio_dev", sound.iter().filter(|d| matches!(d.text("Status").as_str(), "OK" | "")).map(|d| json!({ "name": d.s("Name"), "maker": d.s("Manufacturer") })).collect());
    let mut seen = Vec::new();
    for d in class("AudioEndpoint") {
        let id = d.text("PNPDeviceID");
        let kind = if id.contains("{0.0.1.") { "in" } else if id.contains("{0.0.0.") { "out" } else { "other" };
        let v = json!({ "name": d.s("Name"), "kind": kind });
        if !seen.contains(&v) {
            seen.push(v);
        }
    }
    put("audio_ep", json!(seen));
    let p = c.all("Win32_PointingDevice", &["Name", "Manufacturer", "HardwareType", "DeviceInterface", "PointingType", "NumberOfButtons", "PNPDeviceID"], "");
    put("pointing", p.iter().map(|d| json!({
        "name": d.s("Name"), "maker": d.s("Manufacturer"), "hw": d.s("HardwareType"), "iface": d.n("DeviceInterface"),
        "type": d.n("PointingType"), "buttons": d.n("NumberOfButtons"), "id": d.s("PNPDeviceID"),
    })).collect());
    let k = c.all("Win32_Keyboard", &["Name", "Description", "NumberOfFunctionKeys", "Layout", "PNPDeviceID"], "");
    put("keyboard", k.iter().map(|d| json!({
        "name": d.s("Name"), "desc": d.s("Description"), "fkeys": d.n("NumberOfFunctionKeys"), "layout": d.s("Layout"), "id": d.s("PNPDeviceID"),
    })).collect());
    put("camera", class("Camera").chain(class("Image")).map(|d| json!({ "name": d.s("Name"), "class": d.s("PNPClass") })).collect());
    let bt = |starts: &[&str]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for d in class("Bluetooth") {
            let (id, name) = (d.text("PNPDeviceID").to_uppercase(), d.text("Name"));
            if starts.iter().any(|s| id.starts_with(s)) && !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
        out
    };
    put("bt", json!({ "radio": bt(&["USB\\", "PCI\\", "UART\\"]), "devices": bt(&["BTHENUM\\DEV_", "BTHLE\\DEV_"]) }));
    Some(Value::Object(o))
}

fn system(c: &Wmi) -> Value {
    let Some(s) = c.first("Win32_ComputerSystem", &["Manufacturer", "Model", "PCSystemType"]) else { return Value::Null };
    let product = c.first("Win32_ComputerSystemProduct", &["Version"]).map(|p| p.s("Version"));
    let os = c.first("Win32_OperatingSystem", &["Caption", "Version", "OSArchitecture"]);
    let os = |k: &str| os.as_ref().map(|o| o.s(k));
    json!({
        "maker": s.s("Manufacturer"), "model": s.s("Model"), "product": product, "pc_type": s.n("PCSystemType"),
        "os": os("Caption"), "os_ver": os("Version"), "arch": os("OSArchitecture"),
    })
}

fn cpu(c: &Wmi) -> Value {
    let props = ["Name", "Manufacturer", "NumberOfCores", "NumberOfLogicalProcessors", "MaxClockSpeed", "L2CacheSize", "L3CacheSize", "SocketDesignation", "VirtualizationFirmwareEnabled"];
    c.all("Win32_Processor", &props, "").iter().map(|p| json!({
        "name": p.s("Name"), "maker": p.s("Manufacturer"), "cores": p.n("NumberOfCores"), "threads": p.n("NumberOfLogicalProcessors"),
        "max_mhz": p.n("MaxClockSpeed"), "l2_kb": p.n("L2CacheSize"), "l3_kb": p.n("L3CacheSize"),
        "socket": p.s("SocketDesignation"), "virt": p.b("VirtualizationFirmwareEnabled"),
    })).collect()
}

fn ram(c: &Wmi) -> Value {
    let arr = c.first("Win32_PhysicalMemoryArray", &["MemoryDevices", "MaxCapacityEx"]);
    let n = |k: &str| arr.as_ref().map_or(0, |a| a.n(k));
    let props = ["DeviceLocator", "BankLabel", "Capacity", "Speed", "ConfiguredClockSpeed", "SMBIOSMemoryType", "FormFactor", "Manufacturer", "PartNumber"];
    let sticks: Value = c.all("Win32_PhysicalMemory", &props, "").iter().map(|m| json!({
        "slot": m.s("DeviceLocator"), "bank": m.s("BankLabel"), "bytes": m.n("Capacity"), "speed": m.n("Speed"),
        "conf_speed": m.n("ConfiguredClockSpeed"), "type": m.n("SMBIOSMemoryType"), "form": m.n("FormFactor"),
        "maker": m.s("Manufacturer"), "part": m.s("PartNumber"),
    })).collect();
    json!({ "slots": n("MemoryDevices"), "max_kb": n("MaxCapacityEx"), "sticks": sticks })
}

fn gpu(c: &Wmi) -> Value {
    // WMI отдаёт память видеокарты 32-битным числом (не больше 4 ГБ), настоящий размер лежит в реестре.
    let base = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut vram = HashMap::new();
    for sub in Key::open(HKLM, base).map(|k| k.keys()).unwrap_or_default().iter().filter(|s| s.starts_with('0')) {
        let Some(k) = Key::open(HKLM, &format!("{base}\\{sub}")) else { continue };
        let (name, size) = (k.text("DriverDesc"), k.num("HardwareInformation.qwMemorySize"));
        if size > 0 && !name.is_empty() {
            vram.insert(name, size);
        }
    }
    let props = ["Name", "VideoProcessor", "AdapterRAM", "DriverVersion", "DriverDate", "CurrentHorizontalResolution", "CurrentVerticalResolution", "CurrentRefreshRate"];
    c.all("Win32_VideoController", &props, "").iter().map(|g| json!({
        "name": g.s("Name"), "proc": g.s("VideoProcessor"), "ram": g.n("AdapterRAM"), "qw": vram.get(&g.text("Name")),
        "driver": g.s("DriverVersion"), "driver_date": g.date("DriverDate"),
        "w": g.n("CurrentHorizontalResolution"), "h": g.n("CurrentVerticalResolution"), "hz": g.n("CurrentRefreshRate"),
    })).collect()
}

fn net() -> Value {
    let Some(c) = Wmi::open("ROOT\\StandardCimv2") else { return Value::Null };
    let ips: HashMap<u64, Value> = c.all("MSFT_NetIPAddress", &["InterfaceIndex", "IPAddress"], "AddressFamily=2").iter().map(|a| (a.n("InterfaceIndex"), a.s("IPAddress"))).collect();
    let props = ["Name", "InterfaceDescription", "InterfaceOperationalStatus", "InterfaceAdminStatus", "ReceiveLinkSpeed", "NdisPhysicalMedium", "Virtual", "HardwareInterface", "InterfaceIndex"];
    c.all("MSFT_NetAdapter", &props, "Hidden=FALSE").iter().map(|a| {
        let status = match a.n("InterfaceOperationalStatus") {
            1 => "Up",
            2 if a.n("InterfaceAdminStatus") == 2 => "Disabled",
            2 => "Disconnected",
            6 => "Not Present",
            _ => "Unknown",
        };
        let media = match a.n("NdisPhysicalMedium") {
            0 => "Unspecified",
            1 => "Wireless LAN",
            8 => "Wireless WAN",
            9 => "Native 802.11",
            10 => "BlueTooth",
            14 => "802.3",
            17 => "Wired WAN",
            _ => "Unknown",
        };
        json!({
            "name": a.s("Name"), "desc": a.s("InterfaceDescription"), "status": status, "speed": a.n("ReceiveLinkSpeed"), "media": media,
            "virtual": a.b("Virtual"), "hw": a.b("HardwareInterface"), "ip": ips.get(&a.n("InterfaceIndex")),
        })
    }).collect()
}

/// Уровень сигнала Wi-Fi в процентах и поколение сети. Без разрешения на геопозицию Windows отдаёт только мощность сигнала.
fn wifi() -> (Option<u32>, Option<&'static str>) {
    // SAFETY: память, выданная службой WLAN, освобождается WlanFreeMemory; размер ответа сверяем со структурой.
    unsafe {
        let (mut h, mut ver, mut list) = (HANDLE::default(), 0u32, std::ptr::null_mut::<WLAN_INTERFACE_INFO_LIST>());
        if WlanOpenHandle(2, None, &mut ver, &mut h) != 0 {
            return (None, None);
        }
        let ask = |id: &GUID, code: WLAN_INTF_OPCODE, need: usize| -> Option<*mut c_void> {
            let (mut size, mut data) = (0u32, std::ptr::null_mut());
            if WlanQueryInterface(h, id, code, None, &mut size, &mut data, None) != 0 || data.is_null() {
                return None;
            }
            if (size as usize) < need {
                WlanFreeMemory(data);
                return None;
            }
            Some(data)
        };
        let mut found = (None, None);
        if WlanEnumInterfaces(h, None, &mut list) == 0 && !list.is_null() {
            let all = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), (*list).dwNumberOfItems as usize);
            if let Some(i) = all.iter().find(|i| i.isState == wlan_interface_state_connected) {
                if let Some(p) = ask(&i.InterfaceGuid, wlan_intf_opcode_current_connection, size_of::<WLAN_CONNECTION_ATTRIBUTES>()) {
                    let a = &(*(p as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes;
                    let radio = match a.dot11PhyType.0 {
                        4 => Some("802.11a"),
                        5 => Some("802.11b"),
                        6 => Some("802.11g"),
                        7 => Some("802.11n"),
                        8 => Some("802.11ac"),
                        9 => Some("802.11ad"),
                        10 => Some("802.11ax"),
                        11 => Some("802.11be"),
                        _ => None,
                    };
                    found = (Some(a.wlanSignalQuality), radio);
                    WlanFreeMemory(p);
                } else if let Some(p) = ask(&i.InterfaceGuid, wlan_intf_opcode_rssi, 4) {
                    // Проценты Windows: −100 дБм — 0 %, −50 дБм — 100 %. Мощность вне разумных пределов не показываем.
                    let dbm = *(p as *const i32);
                    found.0 = (-120..0).contains(&dbm).then(|| ((dbm + 100) * 2).clamp(0, 100) as u32);
                    WlanFreeMemory(p);
                }
            }
            WlanFreeMemory(list.cast());
        }
        WlanCloseHandle(h, None);
        found
    }
}

fn disks() -> Value {
    let Some(c) = Wmi::open("ROOT\\Microsoft\\Windows\\Storage") else { return Value::Null };
    const BUS: [&str; 20] = [
        "Unknown", "SCSI", "ATAPI", "ATA", "1394", "SSA", "Fibre Channel", "USB", "RAID", "iSCSI", "SAS", "SATA", "SD", "MMC", "Virtual",
        "File Backed Virtual", "Spaces", "NVMe", "SCM", "UFS",
    ];
    c.all("MSFT_PhysicalDisk", &["FriendlyName", "MediaType", "BusType", "Size"], "").iter().map(|d| {
        let media = match d.n("MediaType") {
            3 => "HDD",
            4 => "SSD",
            5 => "SCM",
            _ => "Unspecified",
        };
        json!({ "name": d.s("FriendlyName"), "media": media, "bus": BUS.get(d.n("BusType") as usize).unwrap_or(&"Unknown"), "bytes": d.n("Size") })
    }).collect()
}

fn battery(c: &Wmi, hw: Option<&Wmi>) -> Value {
    let Some(b) = c.first("Win32_Battery", &["Name", "Chemistry"]) else { return Value::Null };
    let p = c.first("Win32_PortableBattery", &["Manufacturer", "DesignCapacity", "DesignVoltage"]);
    let n = |k: &str| p.as_ref().map_or(0, |p| p.n(k));
    let one = |class: &str, k: &str| hw.and_then(|w| w.first(class, &[k])).map_or(0, |r| r.n(k));
    let x = battery_report();
    let bat = tag(&x, "Battery").unwrap_or("");
    let num = |k: &str| tag(bat, k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let or = |a: u64, b: u64| if a > 0 { a } else { b };
    let est = tag(&x, "RuntimeEstimates").unwrap_or("");
    let time = |k: &str| tag(est, k).and_then(|e| tag(e, "ActiveRuntime")).and_then(iso_seconds);
    let maker = p.as_ref().map(|p| p.text("Manufacturer")).filter(|m| !m.is_empty()).or_else(|| tag(bat, "Manufacturer").map(str::to_string));
    json!({
        "name": b.s("Name"), "chem_code": b.n("Chemistry"), "maker": maker, "chem": tag(bat, "Chemistry"),
        "design_mwh": or(n("DesignCapacity"), num("DesignCapacity")), "design_mv": n("DesignVoltage"),
        "full_mwh": or(one("BatteryFullChargedCapacity", "FullChargedCapacity"), num("FullChargeCapacity")),
        "cycles": or(one("BatteryCycleCount", "CycleCount"), num("CycleCount")),
        "win_full_s": time("FullChargeCapacity"), "win_design_s": time("DesignCapacity"),
    })
}

fn battery_report() -> String {
    let file = std::env::temp_dir().join(format!("likdom-bat-{}.xml", std::process::id()));
    let args: [&OsStr; 4] = ["/batteryreport".as_ref(), "/xml".as_ref(), "/output".as_ref(), file.as_os_str()];
    let ok = crate::win::tool("powercfg.exe", &args, Duration::from_secs(60));
    let text = if ok { std::fs::read(&file).ok() } else { None };
    let _ = std::fs::remove_file(&file);
    text.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Содержимое первого <name>…</name>. Хватает для отчёта powercfg: одинаковых вложенных тегов в нём нет.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let from = xml.find(&open)? + open.len();
    let to = xml[from..].find(&format!("</{name}>"))? + from;
    Some(xml[from..to].trim())
}

/// «PT2H40M13S» или «P1DT5H» → секунды.
fn iso_seconds(s: &str) -> Option<u64> {
    let (mut total, mut num) = (0.0, String::new());
    for c in s.strip_prefix('P')?.chars() {
        let k = match c {
            '0'..='9' | '.' => {
                num.push(c);
                continue;
            }
            'T' => continue,
            'D' => 86400.0,
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            _ => return None,
        };
        total += num.parse::<f64>().ok()? * k;
        num.clear();
    }
    Some(total as u64)
}

/// План питания и способ охлаждения процессора (от сети, от батареи): 1 — сначала вентилятор, 0 — сначала снижение частоты.
fn power_plan() -> (Value, Option<(u32, u32)>) {
    const SUB_PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
    const COOLING: GUID = GUID::from_u128(0x94d3a615_a899_4ac5_ae2b_e4d8f634367f);
    // SAFETY: GUID плана выделяет Windows, освобождаем LocalFree; буфер имени и его длина верны.
    unsafe {
        let mut id = std::ptr::null_mut::<GUID>();
        if PowerGetActiveScheme(None, &mut id).is_err() || id.is_null() {
            return (Value::Null, None);
        }
        let mut buf = [0u16; 512];
        let mut len = size_of_val(&buf) as u32;
        let named = PowerReadFriendlyName(None, Some(id), None, None, Some(buf.as_mut_ptr().cast()), &mut len).is_ok();
        let name = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
        let plan = if named { json!({ "guid": format!("{:?}", *id).to_lowercase(), "name": name.trim() }) } else { Value::Null };
        let (mut ac, mut dc) = (0u32, 0u32);
        let cool = PowerReadACValueIndex(None, Some(id), Some(&SUB_PROCESSOR), Some(&COOLING), &mut ac).is_ok()
            && PowerReadDCValueIndex(None, Some(id), Some(&SUB_PROCESSOR), Some(&COOLING), &mut dc) == 0;
        LocalFree(Some(HLOCAL(id.cast())));
        (plan, cool.then_some((ac, dc)))
    }
}

fn thermal(c: &Wmi, hw: Option<&Wmi>) -> Value {
    let zones: Vec<Value> = c.all("Win32_PerfFormattedData_Counters_ThermalZoneInformation", &["Name"], "").iter().map(|z| z.s("Name")).collect();
    let fans: Vec<Value> = c.all("Win32_Fan", &["Name", "ActiveCooling", "DesiredSpeed"], "").iter().map(|f| json!({
        "name": f.s("Name"), "active": f.b("ActiveCooling"), "speed": f.n("DesiredSpeed"),
    })).collect();
    json!({
        "zones": zones, "fans": fans, "probes": c.all("Win32_TemperatureProbe", &["Name"], "").len(),
        "acpi": hw.is_some_and(|w| w.query("MSAcpi_ThermalZoneTemperature", &["InstanceName"], "").is_some()),
    })
}

// ---------- мониторы ----------

struct Screen {
    dev: [u16; 32],
    rect: RECT,
    primary: bool,
}

fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: размер структуры выставлен; out — указатель на Vec вызывающего, он жив всё время перебора.
        unsafe {
            if GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO).as_bool() {
                (*(out.0 as *mut Vec<Screen>)).push(Screen { dev: i.szDevice, rect: i.monitorInfo.rcMonitor, primary: i.monitorInfo.dwFlags & 1 != 0 });
            }
        }
        true.into()
    }
    let mut v: Vec<Screen> = Vec::new();
    // SAFETY: см. add.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn monitors(c: &Wmi, hw: Option<&Wmi>, active: &[&Row], screens: &[Screen]) -> Value {
    let ask = |class: &str, props: &[&str]| hw.map(|w| w.all(class, props, "")).unwrap_or_default();
    let ids = ask("WmiMonitorID", &["InstanceName", "UserFriendlyName", "YearOfManufacture"]);
    let sizes = ask("WmiMonitorBasicDisplayParams", &["InstanceName", "MaxHorizontalImageSize", "MaxVerticalImageSize"]);
    let ports = ask("WmiMonitorConnectionParams", &["InstanceName", "VideoOutputTechnology"]);
    let dpi = [("Control Panel\\Desktop\\WindowMetrics", "AppliedDPI"), ("Control Panel\\Desktop", "LogPixels")]
        .iter()
        .map(|(k, v)| Key::open(HKCU, k).map_or(0, |k| k.num(v)))
        .find(|d| *d > 0)
        .or_else(|| c.first("Win32_DesktopMonitor", &["PixelsPerXLogicalInch"]).map(|m| m.n("PixelsPerXLogicalInch")).filter(|d| *d > 0));
    active.iter().enumerate().map(|(idx, m)| {
        let id = m.text("PNPDeviceID");
        let key = format!("{id}_0");
        let of = |rows: &'_ [Row]| rows.iter().position(|r| r.text("InstanceName").eq_ignore_ascii_case(&key));
        let model = id.split('\\').nth(1).unwrap_or("");
        let mut o = Map::new();
        o.insert("pnp_name".into(), m.s("Name"));
        o.insert("hw".into(), json!(model));
        if let Some(k) = Key::open(HKLM, &format!("SYSTEM\\CurrentControlSet\\Enum\\{id}\\Device Parameters")) {
            o.extend(edid(&k.bytes("EDID")));
        }
        if !o.contains_key("pnp") && model.len() >= 3 && model.bytes().take(3).all(|b| b.is_ascii_alphabetic()) {
            o.insert("pnp".into(), json!(model[..3].to_uppercase()));
        }
        if let Some(w) = of(&ids).map(|i| &ids[i]) {
            let name = w.chars("UserFriendlyName");
            if !o.contains_key("name") && !name.is_empty() {
                o.insert("name".into(), json!(name));
            }
            if !o.contains_key("year") && w.n("YearOfManufacture") > 0 {
                o.insert("year".into(), json!(w.n("YearOfManufacture")));
            }
        }
        if let Some(s) = of(&sizes).map(|i| &sizes[i]) {
            let (w, h) = (s.n("MaxHorizontalImageSize"), s.n("MaxVerticalImageSize"));
            if !o.contains_key("w_cm") && w > 0 && h > 0 {
                o.insert("w_cm".into(), json!(w));
                o.insert("h_cm".into(), json!(h));
            }
        }
        if let Some(p) = of(&ports).or((ports.len() == 1 && active.len() == 1).then_some(0)) {
            o.insert("conn".into(), json!(ports[p].n("VideoOutputTechnology")));
        }
        // Экран Windows: сопоставляем по порядку активных мониторов (для одного монитора — однозначно).
        let scr = if screens.len() == active.len() { screens.get(idx) } else if active.len() == 1 { screens.iter().find(|s| s.primary) } else { None };
        if let Some(s) = scr {
            let len = s.dev.iter().position(|c| *c == 0).unwrap_or(s.dev.len());
            o.insert("primary".into(), json!(s.primary));
            o.insert("dev".into(), json!(String::from_utf16_lossy(&s.dev[..len])));
            o.insert("w".into(), json!(s.rect.right - s.rect.left));
            o.insert("h".into(), json!(s.rect.bottom - s.rect.top));
            let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            // SAFETY: размер структуры выставлен, имя экрана с нулём на конце; ориентация заполнена для экранов.
            if len < s.dev.len() && unsafe { EnumDisplaySettingsW(PCWSTR(s.dev.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d) }.as_bool() {
                if d.dmPelsWidth > 0 {
                    o.insert("w".into(), json!(d.dmPelsWidth));
                    o.insert("h".into(), json!(d.dmPelsHeight));
                }
                if d.dmDisplayFrequency > 1 {
                    o.insert("hz".into(), json!(d.dmDisplayFrequency));
                }
                if d.dmBitsPerPel > 0 {
                    o.insert("bpp".into(), json!(d.dmBitsPerPel));
                }
                o.insert("orient".into(), json!(unsafe { d.Anonymous1.Anonymous2.dmDisplayOrientation.0 }));
            }
        }
        if let Some(d) = dpi {
            o.insert("dpi".into(), json!(d));
        }
        Value::Object(o)
    }).collect()
}

/// Паспорт монитора (EDID): завод, код, год, размер, название. Короткие данные — пусто.
fn edid(e: &[u8]) -> Map<String, Value> {
    let mut o = Map::new();
    if e.len() < 128 {
        return o;
    }
    let w = u16::from_be_bytes([e[8], e[9]]);
    let letter = |shift: u16| (64 + (w >> shift & 31) as u8) as char;
    o.insert("pnp".into(), json!([letter(10), letter(5), letter(0)].iter().collect::<String>()));
    o.insert("code".into(), json!(format!("{:02X}{:02X}", e[11], e[10])));
    if e[17] > 0 {
        o.insert("year".into(), json!(1990 + e[17] as u32));
    }
    if (1..=54).contains(&e[16]) {
        o.insert("week".into(), json!(e[16]));
    }
    if e[21] > 0 && e[22] > 0 {
        o.insert("w_cm".into(), json!(e[21]));
        o.insert("h_cm".into(), json!(e[22]));
    }
    let mut texts = Vec::new();
    for d in e[54..126].chunks_exact(18).filter(|d| d[0] == 0 && d[1] == 0) {
        let t: String = d[5..].iter().take_while(|b| **b != 10).filter(|b| (32..127).contains(*b)).map(|b| *b as char).collect();
        let t = t.trim();
        match d[3] {
            0xFC => {
                o.insert("name".into(), json!(t));
            }
            0xFE if !t.is_empty() => texts.push(t.to_string()),
            _ => {}
        }
    }
    if !texts.is_empty() {
        o.insert("texts".into(), json!(texts));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passport_has_real_hardware() {
        let v = collect().expect("WMI");
        assert!(v["cpu"][0]["name"].as_str().is_some_and(|s| !s.is_empty()), "{v}");
        assert!(v["ram"]["sticks"].is_array() && v["disks"][0]["bytes"].as_u64().is_some_and(|b| b > 1 << 30), "{v}");
        if let Ok(p) = std::env::var("LIKDOM_DUMP") {
            std::fs::write(format!("{p}\\specs.json"), v.to_string()).unwrap();
        }
    }

    #[test]
    fn edid_and_battery_report_parsing() {
        let mut e = vec![0u8; 128];
        e[8..12].copy_from_slice(&[0x21, 0x63, 0x3D, 0x02]); // HKC, код 023D
        e[16] = 12;
        e[17] = 33;
        (e[21], e[22]) = (34, 19);
        e[57] = 0xFC;
        e[59..67].copy_from_slice(b"DELL U2\n");
        e[75] = 0xFE;
        e[77..85].copy_from_slice(b"MB156CS\n");
        let o = Value::Object(edid(&e));
        assert_eq!(o, json!({ "pnp": "HKC", "code": "023D", "year": 2023, "week": 12, "w_cm": 34, "h_cm": 19, "name": "DELL U2", "texts": ["MB156CS"] }));
        assert!(edid(&e[..127]).is_empty());

        assert_eq!(iso_seconds("PT2H40M13S"), Some(9613));
        assert_eq!(iso_seconds("P1DT5H"), Some(104400));
        assert_eq!((iso_seconds("PT0S"), iso_seconds(""), iso_seconds("PTxS")), (Some(0), None, None));
        let x = "<R><DesignCapacity><Capacity> 5 </Capacity></DesignCapacity></R>";
        assert_eq!(tag(x, "DesignCapacity").and_then(|d| tag(d, "Capacity")), Some("5"));
        assert_eq!(tag(x, "Net"), None);
    }
}
