//! Заряд мишки (AJ159) і зарядної станції (шлюз marstek-local) — окремий фоновий потік.
//! - працює завжди, а не лише коли вікно відкрите: при відкритті одразу є свіже значення;
//! - пам'ятає останнє відоме значення: короткий збій читання не перетворюється на прочерк;
//! - сам запускає програму мишки й шлюз станції, якщо вони не працюють (напр. після аварійного перезавантаження).

use crate::shell::{Mouse, Station};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Batt {
    /// останнє відоме значення і коли його отримано
    pub mouse: Option<(Mouse, Instant)>,
    pub station: Option<(Station, Instant)>,
    /// що хаб зробив сам (для підказки)
    pub mouse_note: Option<String>,
    pub station_note: Option<String>,
}

static STATE: Mutex<Option<Batt>> = Mutex::new(None);

pub fn get() -> Batt {
    STATE.lock().unwrap().clone().unwrap_or_default()
}

/// Значення вважається свіжим перші 60 с; старіше — показується сірим; після 30 хв — прочерк.
pub const FRESH: Duration = Duration::from_secs(60);
pub const KEEP: Duration = Duration::from_secs(30 * 60);

/// Свіже значення мишки (для Telegram і там, де давнє не підходить).
pub fn mouse_now() -> Option<Mouse> {
    get().mouse.filter(|(_, t)| t.elapsed() < FRESH).map(|(m, _)| m)
}

pub fn station_now() -> Option<Station> {
    get().station.filter(|(_, t)| t.elapsed() < FRESH).map(|(s, _)| s)
}

fn running(names: &[&str]) -> bool {
    crate::shell::processes().iter().any(|(_, n)| names.contains(&n.as_str()))
}

fn spawn_hidden(cmd: &str) -> bool {
    use std::os::windows::process::CommandExt;
    // raw_arg + зовнішні лапки: cmd /C ""exe" args" знімає лише зовнішню пару, команда з лапками лишається цілою
    std::process::Command::new("cmd").arg("/C").raw_arg(format!("\"{cmd}\"")).creation_flags(0x0800_0000).spawn().is_ok()
}

/// Журнал дій (що й коли хаб перезапускав) — %APPDATA%\Hubattery.log, не більше ~64 КБ.
fn log(msg: &str) {
    use std::io::Write;
    let p = crate::config::data_dir().join("battery.log");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::rename(&p, p.with_extension("old.log"));
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{secs} {msg}");
    }
}

pub fn spawn(repaint: fn()) {
    std::thread::spawn(move || {
        let start = Instant::now();
        log("старт");
        let mut station_fails = 0u32;
        let mut mouse_fails = 0u32;
        let mut last_mouse_start: Option<Instant> = None;
        let mut last_station_start: Option<Instant> = None;
        loop {
            let cfg = crate::config::get();
            let mut b = get();
            // ---- мишка
            if cfg.mouse_battery {
                match crate::shell::mouse() {
                    Some(m) => {
                        mouse_fails = 0;
                        b.mouse = Some((m, Instant::now()));
                        b.mouse_note = None;
                    }
                    None => {
                        mouse_fails += 1;
                        if mouse_fails == 3 {
                            log("мишка: немає свіжих даних");
                        }
                        // нова програма не працює кілька перевірок поспіль — запускаємо (не частіше разу на 5 хв);
                        // якщо працює стара .NET-версія, не чіпаємо її — підказка пояснить
                        let old = running(&["aj159control.exe"]);
                        let new = running(&["aj159-control.exe"]);
                        if cfg.mouse_autostart && mouse_fails >= 3 && !new && !old
                            && last_mouse_start.is_none_or(|t| t.elapsed() > Duration::from_secs(300))
                            && start.elapsed() > Duration::from_secs(20)
                        {
                            if let Some(exe) = crate::shell::mouse_app() {
                                last_mouse_start = Some(Instant::now());
                                let r = std::process::Command::new(&exe).arg("--tray").spawn();
                                log(&format!("мишка: запуск {exe} -> {:?}", r.as_ref().map(|c| c.id())));
                                let ok = r.is_ok();
                                b.mouse_note = Some(if ok { "Програма мишки не працювала — хаб запустив її".into() }
                                                    else { format!("Не вдалося запустити {exe}") });
                            }
                        }
                    }
                }
            }
            // ---- станція
            let url = cfg.station_url.trim();
            if !url.is_empty() {
                match crate::shell::station(url) {
                    Some(s) => {
                        station_fails = 0;
                        b.station = Some((s, Instant::now()));
                        b.station_note = None;
                    }
                    None => {
                        station_fails += 1;
                        let cmd = cfg.station_start.trim();
                        if !cmd.is_empty() && station_fails >= 3
                            && last_station_start.is_none_or(|t| t.elapsed() > Duration::from_secs(120))
                        {
                            last_station_start = Some(Instant::now());
                            log(&format!("станція: не відповідає, запуск: {cmd}"));
                            b.station_note = Some(if spawn_hidden(cmd) { "Шлюз станції не відповідав — хаб запустив його".into() }
                                                  else { "Не вдалося запустити шлюз станції".into() });
                        }
                    }
                }
            }
            *STATE.lock().unwrap() = Some(b);
            repaint();
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
