// Обновление без закрытия панели: раз в 6 часов спрашиваем GitHub о последнем релизе.
// Если версия новее — интерфейс показывает кнопку «Обновить». По нажатию скачиваем likdom-hub.exe,
// сверяем SHA-256 с тем, что публикует GitHub, и подпись своим ключом (src/sign.rs), подменяем файл и перезапускаемся.
// Релиз без likdom-hub.exe.sig или с чужой подписью не ставится — даже если аккаунт GitHub взломан.
// GitVerse не годится как источник: его API требует токен, а сайт отдаёт 429 программам (защита от ботов).
use crate::{EventLoopProxy, UserEvent};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/xARSx/likdom-hub/releases/latest";
const DL_PREFIX: &str = "https://github.com/xARSx/likdom-hub/releases/download/";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
struct Latest {
    version: String,
    url: String,
    sha256: String,
    /// Адрес likdom-hub.exe.sig того же релиза.
    sig_url: String,
}

static LATEST: Mutex<Option<Latest>> = Mutex::new(None);
static BUSY: Mutex<bool> = Mutex::new(false);

/// Итог последней попытки проверки: таймер и кнопка в настройках пользуются одним запросом.
struct Check {
    running: bool,
    /// Номер завершённой попытки: по нему окно отличает свежий ответ от старого.
    attempt: u64,
    ok: bool,
    /// Время последней успешной проверки, unix ms.
    at: Option<u64>,
}
static CHECK: Mutex<Check> = Mutex::new(Check { running: false, attempt: 0, ok: false, at: None });

/// true — попытка наша, запускаем запрос; false — проверка уже идёт, её результата и ждём.
fn begin() -> bool {
    CHECK.lock().is_ok_and(|mut c| !std::mem::replace(&mut c.running, true))
}

fn finish(got: Option<Latest>) -> bool {
    let ok = got.is_some();
    if let (Some(l), Ok(mut g)) = (got, LATEST.lock()) {
        *g = Some(l);
    }
    if let Ok(mut c) = CHECK.lock() {
        c.running = false;
        c.attempt += 1;
        c.ok = ok;
        if ok {
            c.at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
        }
    }
    ok
}

/// Кнопка «Проверить обновления». Повторное нажатие во время запроса второй запрос не запускает.
pub fn check_now() {
    if begin() {
        std::thread::spawn(|| finish(fetch()));
    }
}

/// Фоновая проверка + уборка файлов, оставшихся от прошлого обновления.
pub fn start() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = std::fs::remove_file(dir.join("likdom-hub.old.exe"));
            let _ = std::fs::remove_file(dir.join("likdom-hub.new.exe"));
        }
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(15));
        loop {
            let ok = begin() && finish(fetch());
            // Сорвавшийся запрос (нет сети, GitHub или компьютер заняты) повторяем через 2 мин, а не через 6 ч.
            std::thread::sleep(Duration::from_secs(if ok { 6 * 3600 } else { 120 }));
        }
    });
}

fn fetch() -> Option<Latest> {
    let script = format!(
        "$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.Encoding]::UTF8;\
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12;\
$r=Invoke-RestMethod -UseBasicParsing -TimeoutSec 20 -Headers @{{'User-Agent'='likdom-hub'}} '{API}';\
$a=@($r.assets|?{{$_.name -eq 'likdom-hub.exe'}})[0];\
$s=@($r.assets|?{{$_.name -eq 'likdom-hub.exe.sig'}})[0];\
[ordered]@{{tag=[string]$r.tag_name;url=[string]$a.browser_download_url;digest=[string]$a.digest;sig=[string]$s.browser_download_url}}|ConvertTo-Json -Compress"
    );
    parse(&crate::sysinfo::run_ps(&script, Duration::from_secs(40))?)
}

/// Ответ GitHub → Latest. Ссылка обязана вести на наш релиз, хэш — sha256 из 64 hex-символов, подпись — рядом с exe.
fn parse(v: &Value) -> Option<Latest> {
    let g = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let version = g("tag").trim_start_matches('v').to_string();
    let url = g("url");
    let sha256 = g("digest").strip_prefix("sha256:")?.to_lowercase();
    let ok_url = url.starts_with(DL_PREFIX) && url.ends_with("/likdom-hub.exe") && !url.contains('\'') && !url.contains("..");
    let ok_hash = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let ok_ver = !version.is_empty() && version.split('.').all(|p| p.parse::<u64>().is_ok());
    let sig_url = g("sig");
    let ok_sig = sig_url == format!("{url}.sig");
    (ok_url && ok_hash && ok_ver && ok_sig).then_some(Latest { version, url, sha256, sig_url })
}

/// a новее b: сравнение по числам («0.5.10» > «0.5.9»).
fn newer(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

fn available() -> Option<Latest> {
    LATEST.lock().ok()?.clone().filter(|l| newer(&l.version, CURRENT))
}

pub fn status_json() -> Vec<u8> {
    let mut v = match available() {
        Some(l) => json!({ "available": true, "version": l.version, "current": CURRENT }),
        None => json!({ "available": false, "current": CURRENT }),
    };
    if let Ok(c) = CHECK.lock() {
        v["checking"] = json!(c.running);
        v["attempt"] = json!(c.attempt);
        v["ok"] = json!(c.ok);
        v["checkedAt"] = json!(c.at);
    }
    serde_json::to_vec(&v).unwrap_or_default()
}

/// Кнопка «Обновить»: скачать, проверить, подменить .exe и перезапуститься. Ошибку — в интерфейс.
pub fn install(proxy: &EventLoopProxy<UserEvent>) -> Result<(), String> {
    let l = available().ok_or("Обновлений нет")?;
    {
        let mut b = BUSY.lock().map_err(|_| "занято")?;
        if *b {
            return Ok(());
        }
        *b = true;
    }
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        let r = apply(&l);
        if let Ok(mut b) = BUSY.lock() {
            *b = false;
        }
        let _ = match r {
            Ok(()) => proxy.send_event(UserEvent::Exit),
            Err(e) => proxy.send_event(UserEvent::Js(format!(
                "window.updFail({})",
                serde_json::to_string(&format!("Обновление не удалось: {e}")).unwrap_or_default()
            ))),
        };
    });
    Ok(())
}

fn apply(l: &Latest) -> Result<(), String> {
    let mut exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Запущенный файл мог быть переименован при ручной установке (likdom-hub.old2.exe) — ставим на штатное имя.
    if exe.file_name().map_or(false, |n| n.to_string_lossy().to_lowercase().starts_with("likdom-hub.old")) {
        exe = exe.with_file_name("likdom-hub.exe");
    }
    replace(&exe, l)?;
    let dir = exe.parent().ok_or("нет папки программы")?;
    std::process::Command::new(&exe)
        .args(["--after-update", &std::process::id().to_string()])
        .current_dir(dir)
        .spawn()
        .map_err(|e| {
            let _ = std::fs::rename(&exe, dir.join("likdom-hub.new.exe"));
            let _ = std::fs::rename(dir.join("likdom-hub.old.exe"), &exe);
            format!("не удалось запустить новую версию: {e}")
        })?;
    Ok(())
}

/// Скачать новую версию рядом с exe, сверить SHA-256 и подпись, поменять файлы местами (старый → likdom-hub.old.exe).
fn replace(exe: &Path, l: &Latest) -> Result<(), String> {
    let dir = exe.parent().ok_or("нет папки программы")?;
    let new = dir.join("likdom-hub.new.exe");
    let sig = dir.join("likdom-hub.new.sig");
    let old = dir.join("likdom-hub.old.exe");
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop';[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12;\
$ProgressPreference='SilentlyContinue';\
Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -Headers @{{'User-Agent'='likdom-hub'}} -Uri '{}' -OutFile '{}';\
Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 -Headers @{{'User-Agent'='likdom-hub'}} -Uri '{}' -OutFile '{}';\
'true'",
        l.url,
        q(&new),
        l.sig_url,
        q(&sig)
    );
    let downloaded = crate::sysinfo::run_ps(&script, Duration::from_secs(180)) == Some(Value::Bool(true));
    let checked = (|| {
        if !downloaded {
            return Err("не удалось скачать файл обновления или подпись");
        }
        let bytes = std::fs::read(&new).map_err(|_| "не удалось прочитать скачанный файл обновления")?;
        let sig_text = std::fs::read_to_string(&sig).map_err(|_| "не удалось прочитать скачанную подпись")?;
        validate_payload(&bytes, &l.sha256, &sig_text)
    })();
    let _ = std::fs::remove_file(&sig);
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&new);
        return Err(e.into());
    }
    let _ = std::fs::remove_file(&old);
    // Запущенный .exe нельзя перезаписать, но можно переименовать.
    std::fs::rename(exe, &old).map_err(|e| format!("нет доступа к папке программы: {e}"))?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e.to_string());
    }
    Ok(())
}

fn validate_payload(bytes: &[u8], expected_sha256: &str, signature: &str) -> Result<(), &'static str> {
    if !crate::sign::matches_sha256(bytes, expected_sha256) {
        return Err("контрольная сумма не совпала — файл удалён");
    }
    if !crate::sign::verify(bytes, signature) {
        return Err("подпись обновления не совпала с ключом разработчика — файл удалён");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_release_check() {
        assert!(newer("0.5.10", "0.5.9"));
        assert!(newer("0.6.0", "0.5.99"));
        assert!(!newer("0.5.4", "0.5.4"));
        assert!(!newer("0.5.3", "0.5.4"));
        let h = "b269e9343ddd53fedbd7e2301f1ac733b11ee0cc5c345fede185e9db684ac1e3";
        let u = "https://github.com/xARSx/likdom-hub/releases/download/v0.5.4/likdom-hub.exe";
        let ok = json!({"tag": "v0.5.4", "url": u, "digest": format!("sha256:{h}"), "sig": format!("{u}.sig")});
        assert_eq!(parse(&ok).map(|l| l.version), Some("0.5.4".into()));
        let nosig = json!({"tag": "v0.5.4", "url": u, "digest": format!("sha256:{h}"), "sig": ""});
        assert!(parse(&nosig).is_none(), "релиз без подписи не ставится");
        let othersig = json!({"tag": "v0.5.4", "url": u, "digest": format!("sha256:{h}"), "sig": "https://evil.example/likdom-hub.exe.sig"});
        assert!(parse(&othersig).is_none());
        let evil = json!({"tag": "v9.9.9", "url": "https://evil.example/likdom-hub.exe", "digest": format!("sha256:{h}")});
        assert!(parse(&evil).is_none());
        let nohash = json!({"tag": "v9.9.9", "url": "https://github.com/xARSx/likdom-hub/releases/download/v9.9.9/likdom-hub.exe", "digest": ""});
        assert!(parse(&nohash).is_none());
    }

    #[test]
    fn check_reports_fresh_attempts_only() {
        let st = || serde_json::from_slice::<Value>(&status_json()).unwrap();
        assert!(begin());
        assert!(!begin(), "второй запрос параллельно не запускается");
        assert_eq!(st()["checking"], true);
        let l = Latest { version: "0.0.1".into(), url: String::new(), sha256: String::new(), sig_url: String::new() };
        assert!(finish(Some(l)));
        let a = st();
        assert_eq!((&a["checking"], &a["ok"], &a["available"]), (&json!(false), &json!(true), &json!(false)), "старую версию не предлагаем");
        assert!(begin() && !finish(None));
        let b = st();
        assert_eq!(b["ok"], false);
        assert_eq!(b["attempt"].as_u64(), a["attempt"].as_u64().map(|n| n + 1));
        assert_eq!(b["checkedAt"], a["checkedAt"], "ошибка не стирает время успешной проверки");
    }

    /// Живая замена в пустой папке: настоящая загрузка с GitHub, сверка хэша, обмен файлов.
    #[test]
    fn verify_checksum_and_signature() {
        let bytes = b"likdom-test";
        let hash = "3ee8aee4ab934e64f347039c031388a324ec8c5dcb43f37c7927db3afd82cef5";
        let sig = "9a8145a78953f16e5bf2753b493cf98db3c2d2a9bb3e5f30252a9fb1c2222ed91a158830d5b37e8bec3231e0f00ee3a1534b9115359370237d1d2a0deb7c26ff";
        assert!(validate_payload(bytes, hash, sig).is_ok());
        assert!(validate_payload(b"likdom-tesT", hash, sig).unwrap_err().contains("контрольная сумма"));
        assert!(validate_payload(bytes, hash, &"00".repeat(64)).unwrap_err().contains("подпись"));
    }

    #[test]
    #[ignore]
    fn live_replace() {
        let l = fetch().expect("GitHub ответил");
        let dir = std::env::temp_dir().join(format!("likdom-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("likdom-hub.exe");
        std::fs::write(&exe, b"old").unwrap();
        replace(&exe, &l).expect("замена");
        assert_eq!(std::fs::read(dir.join("likdom-hub.old.exe")).unwrap(), b"old");
        assert!(std::fs::metadata(&exe).unwrap().len() > 500_000);
        assert!(!dir.join("likdom-hub.new.exe").exists());
        // Подменённый хэш: файл скачивается, но не ставится.
        let bad = Latest { sha256: "0".repeat(64), ..l.clone() };
        assert!(replace(&exe, &bad).is_err());
        assert!(!dir.join("likdom-hub.new.exe").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Живая проверка GitHub: cargo test live_update -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_update() {
        let l = fetch().expect("GitHub ответил");
        println!("{l:?}");
    }
}
