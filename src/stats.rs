// «Статистика» за последние 24 часа — только в оперативной памяти, на диск ничего не пишется.
// Источники: время старта процессов Windows (для уже запущенных программ) + наблюдения Пульта каждые 5 с.
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DAY_MS: u64 = 86_400_000;
const TICK: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Track {
    /// минута (unix ms / 60000) → (секунды с окном, секунды в фоне)
    buckets: VecDeque<(u64, f64, f64)>,
    launches: VecDeque<u64>,
    /// время работы до запуска Пульта: (начало по Windows, момент запуска Пульта); режим окна неизвестен
    pre: Option<(u64, u64)>,
    running: bool,
    window: bool,
}

struct State {
    since: u64,
    apps: HashMap<String, Track>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn add(tr: &mut Track, now: u64, secs: f64, window: bool) {
    let minute = now / 60_000;
    match tr.buckets.back_mut() {
        Some(b) if b.0 == minute => {
            if window { b.1 += secs } else { b.2 += secs }
        }
        _ => tr.buckets.push_back(if window { (minute, secs, 0.0) } else { (minute, 0.0, secs) }),
    }
}

fn trim(tr: &mut Track, now: u64) {
    let min = now.saturating_sub(DAY_MS);
    while tr.buckets.front().map_or(false, |b| b.0 * 60_000 < min) {
        tr.buckets.pop_front();
    }
    while tr.launches.front().map_or(false, |&l| l < min) {
        tr.launches.pop_front();
    }
}

/// Один шаг наблюдения. runs: (path, запущена, есть окно, время старта по Windows).
fn step(st: &mut State, runs: &[(String, bool, bool, Option<u64>)], now: u64, dt: f64, first: bool) {
    for (path, running, window, started) in runs {
        let tr = st.apps.entry(path.clone()).or_default();
        if *running {
            if first {
                if let Some(s) = started.filter(|s| *s < now) {
                    tr.pre = Some((s.max(now.saturating_sub(DAY_MS)), now));
                    if s >= now.saturating_sub(DAY_MS) {
                        tr.launches.push_back(s);
                    }
                }
            } else {
                if !tr.running {
                    tr.launches.push_back(now);
                }
                add(tr, now, dt, *window);
            }
        }
        tr.running = *running;
        tr.window = *running && *window;
        trim(tr, now);
    }
}

fn period(st: &State, now: u64, hours: u64) -> Value {
    let from = now.saturating_sub(hours * 3_600_000);
    let mut out = Map::new();
    for (path, tr) in &st.apps {
        let (mut a, mut b) = (0.0, 0.0);
        for (m, x, y) in &tr.buckets {
            if m * 60_000 >= from {
                a += x;
                b += y;
            }
        }
        let pre = tr.pre.map_or(0.0, |(s, e)| (e.saturating_sub(s.max(from))) as f64 / 1000.0);
        let launches = tr.launches.iter().filter(|&&l| l >= from).count();
        if a + b + pre >= 1.0 || tr.running {
            out.insert(path.clone(), json!({ "active": a.round(), "bg": b.round(), "pre": pre.round(), "launches": launches, "running": tr.running, "window": tr.window }));
        }
    }
    Value::Object(out)
}

pub fn stats_json() -> Vec<u8> {
    let now = now_ms();
    let g = match STATE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let v = match g.as_ref() {
        Some(st) => json!({ "ready": true, "since": st.since, "now": now, "tick_s": TICK.as_secs(), "periods": { "1": period(st, now, 1), "6": period(st, now, 6), "24": period(st, now, 24) } }),
        None => json!({ "ready": false, "now": now }),
    };
    serde_json::to_vec(&v).unwrap_or_else(|_| b"{}".to_vec())
}

pub fn start(base: PathBuf) {
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let mut first = true;
        loop {
            let runs = super::procs::running_apps(&base);
            let dt = last.elapsed().as_secs_f64().min(15.0);
            last = Instant::now();
            let now = now_ms();
            if let Ok(mut g) = STATE.lock() {
                let st = g.get_or_insert_with(|| State { since: now, apps: HashMap::new() });
                step(st, &runs, now, dt, first);
            }
            first = false;
            std::thread::sleep(TICK);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_window_counts_real_observations_only() {
        let t0 = 1_800_000_000_000u64;
        let mut st = State { since: t0, apps: HashMap::new() };
        let p = "C:\\a.exe".to_string();
        // уже работала 2 часа до запуска Пульта
        step(&mut st, &[(p.clone(), true, true, Some(t0 - 7_200_000))], t0, 0.0, true);
        for i in 1..=12 {
            step(&mut st, &[(p.clone(), true, i % 2 == 0, None)], t0 + i * 5000, 5.0, false);
        }
        step(&mut st, &[(p.clone(), false, false, None)], t0 + 65_000, 5.0, false);
        let v = period(&st, t0 + 65_000, 1);
        assert_eq!(v[&p]["active"], json!(30.0));
        assert_eq!(v[&p]["bg"], json!(30.0));
        assert_eq!(v[&p]["pre"], json!(3535.0));
        assert_eq!(v[&p]["launches"], json!(0));
        let d = period(&st, t0 + 65_000, 24);
        assert_eq!(d[&p]["pre"], json!(7200.0));
        assert_eq!(d[&p]["launches"], json!(1));
        // через сутки всё старое уходит
        step(&mut st, &[(p.clone(), false, false, None)], t0 + DAY_MS + 3_600_000, 5.0, false);
        assert!(st.apps[&p].buckets.is_empty());
    }
}
