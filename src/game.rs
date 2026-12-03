//! Ігровий режим: звільнити ресурси й віддати їх грі.
//! - твої команди (напр. вивантажити модель ШІ, щоб звільнити відеопам'ять);
//! - пріоритет гри (повноекранної програми на передньому плані) → «Високий», після вимкнення — як був;
//! - «Ігровий режим» Windows увімкнути, фоновий запис ігор (Game DVR) вимкнути — після вимкнення як було;
//! - хаб — на найнижчому пріоритеті;
//! - закрити вибрані програми (м'яко, як кнопкою «Закрити»);
//! - автоматично: увімкнути, коли запущено повноекранну гру, вимкнути, коли її закрито.
//! Схему живлення хаб НЕ міняє (на цьому ПК перемикання схеми спричиняло BSOD).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static ON: AtomicBool = AtomicBool::new(false);
/// гра, через яку режим увімкнувся сам (0 — увімкнено вручну)
static AUTO_PID: AtomicU32 = AtomicU32::new(0);
/// pid → пріоритет до підняття
static BOOSTED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// гра, яку зараз видно (для показу у вкладці)
pub static CURRENT: Mutex<Option<String>> = Mutex::new(None);

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn is_auto() -> bool {
    AUTO_PID.load(Ordering::Relaxed) != 0
}

// ---------------------------------------------------------------- реєстр

const GAMEBAR: &str = r"Software\Microsoft\GameBar";
const DVR_STORE: &str = r"System\GameConfigStore";
const DVR_CAPTURE: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
/// (розділ, значення, що ставимо в ігровому режимі)
const TWEAKS: [(&str, &str, u32); 4] = [
    (GAMEBAR, "AutoGameModeEnabled", 1),
    (GAMEBAR, "AllowAutoGameMode", 1),
    (DVR_STORE, "GameDVR_Enabled", 0),
    (DVR_CAPTURE, "AppCaptureEnabled", 0),
];

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn reg_get(key: &str, name: &str) -> Option<u32> {
    let (k, n) = (w(key), w(name));
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(),
                     &mut v as *mut u32 as _, &mut size)
    };
    (r == 0).then_some(v)
}

fn reg_set(key: &str, name: &str, v: Option<u32>) {
    let (k, n) = (w(key), w(name));
    unsafe {
        match v {
            Some(v) => {
                RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, &v as *const u32 as _, 4);
            }
            None => {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr());
            }
        }
    }
}

/// Файл з попередніми значеннями — щоб повернути їх навіть після аварійного виходу хабу.
fn backup_path() -> std::path::PathBuf {
    crate::config::data_dir().join("game-restore.json")
}

fn apply_tweaks() {
    if backup_path().exists() {
        return; // уже застосовано, оригінал збережено раніше
    }
    let old: HashMap<String, Option<u32>> =
        TWEAKS.iter().map(|(k, n, _)| (format!("{k}|{n}"), reg_get(k, n))).collect();
    if std::fs::write(backup_path(), serde_json::to_string(&old).unwrap_or_default()).is_err() {
        return;
    }
    for (k, n, v) in TWEAKS {
        reg_set(k, n, Some(v));
    }
}

/// Повернути налаштування Windows, змінені ігровим режимом (якщо є що повертати).
pub fn restore_tweaks() {
    let Ok(t) = std::fs::read_to_string(backup_path()) else { return };
    if let Ok(old) = serde_json::from_str::<HashMap<String, Option<u32>>>(&t) {
        for (key, v) in old {
            if let Some((k, n)) = key.split_once('|') {
                reg_set(k, n, v);
            }
        }
    }
    let _ = std::fs::remove_file(backup_path());
}

// ---------------------------------------------------------------- пріоритети

fn set_priority(pid: u32, class: u32) -> Option<u32> {
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let old = GetPriorityClass(h);
        let ok = old != 0 && SetPriorityClass(h, class) != 0;
        CloseHandle(h);
        ok.then_some(old)
    }
}

fn boost(pid: u32) {
    let mut b = BOOSTED.lock().unwrap();
    if b.iter().any(|(p, _)| *p == pid) {
        return;
    }
    if let Some(old) = set_priority(pid, HIGH_PRIORITY_CLASS) {
        // вже високий чи реального часу — не чіпаємо й не «повертаємо»
        if old == HIGH_PRIORITY_CLASS || old == REALTIME_PRIORITY_CLASS {
            return;
        }
        b.push((pid, old));
    }
}

fn unboost_all() {
    for (pid, old) in BOOSTED.lock().unwrap().drain(..) {
        let _ = set_priority(pid, old);
    }
}

fn quiet_hub(on: bool) {
    unsafe {
        SetPriorityClass(GetCurrentProcess(), if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
    }
}

// ---------------------------------------------------------------- пошук гри

/// Програми на весь екран, які не є іграми.
const NOT_GAMES: &[&str] = &[
    "explorer.exe", "hub.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "vivaldi.exe",
    "vlc.exe", "mpv.exe", "mpc-hc64.exe", "mpc-be64.exe", "potplayermini64.exe", "wmplayer.exe", "video.ui.exe",
    "applicationframehost.exe", "powerpnt.exe", "lockapp.exe", "searchhost.exe", "shellexperiencehost.exe",
    "startmenuexperiencehost.exe", "textinputhost.exe", "obs64.exe", "snippingtool.exe", "screenclippinghost.exe",
    "windowsterminal.exe", "code.exe", "claude.exe", "telegram.exe", "discord.exe",
];

fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        ok.then(|| {
            let p = String::from_utf16_lossy(&buf[..n as usize]);
            p.rsplit('\\').next().unwrap_or(&p).to_lowercase()
        })
    }
}

/// Повноекранна програма на передньому плані, схожа на гру: (pid, exe).
fn fullscreen_game() -> Option<(u32, String)> {
    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return None;
        }
        let m = mi.rcMonitor;
        if r.left > m.left || r.top > m.top || r.right < m.right || r.bottom < m.bottom {
            return None;
        }
        // розгорнуте звичайне вікно з рамкою — не повноекранна гра
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let exe = exe_of(pid)?;
        (!NOT_GAMES.contains(&exe.as_str())).then_some((pid, exe))
    }
}

fn alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let r = windows_sys::Win32::System::Threading::GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        r != 0 && code == 259 // STILL_ACTIVE
    }
}

// ---------------------------------------------------------------- увімкнення

/// Увімкнути або вимкнути режим. `auto` — через автовизначення гри (тоді команди з powercfg пропускаються).
/// Повертає коротке пояснення для сповіщення.
pub fn set(on: bool, auto: bool) -> String {
    let cfg = crate::config::get();
    ON.store(on, Ordering::Relaxed);
    let mut done = vec![];
    if on {
        if !auto {
            AUTO_PID.store(0, Ordering::Relaxed);
        }
        let cmds: Vec<String> = cfg.game_on.iter()
            .filter(|c| !(auto && c.to_lowercase().contains("powercfg"))).cloned().collect();
        if !cmds.is_empty() {
            done.push("команди");
            std::thread::spawn(move || {
                let _ = crate::sysmon::run_commands(&cmds);
            });
        }
        if cfg.game_win_mode {
            apply_tweaks();
            done.push("Game Mode Windows");
        }
        if cfg.game_quiet_hub {
            quiet_hub(true);
        }
        if !cfg.game_close.is_empty() {
            use std::os::windows::process::CommandExt;
            let running = crate::shell::processes();
            let mut n = 0;
            for exe in &cfg.game_close {
                let e = exe.trim().to_lowercase();
                let e = if e.ends_with(".exe") { e } else { format!("{e}.exe") };
                if running.iter().any(|(_, x)| *x == e) {
                    // без /f — програма закривається як від кнопки «Закрити» і може зберегти дані
                    let _ = std::process::Command::new("taskkill").args(["/im", &e]).creation_flags(0x0800_0000).spawn();
                    n += 1;
                }
            }
            if n > 0 {
                done.push("закрито програми");
            }
        }
        if cfg.game_boost {
            done.push("пріоритет гри");
            if let Some((pid, _)) = fullscreen_game() {
                boost(pid);
            }
        }
    } else {
        AUTO_PID.store(0, Ordering::Relaxed);
        unboost_all();
        restore_tweaks();
        quiet_hub(false);
        let cmds = cfg.game_off.iter().filter(|c| !(auto && c.to_lowercase().contains("powercfg"))).cloned().collect::<Vec<_>>();
        if !cmds.is_empty() {
            std::thread::spawn(move || {
                let _ = crate::sysmon::run_commands(&cmds);
            });
        }
    }
    match (on, done.is_empty()) {
        (true, true) => "Ігровий режим увімкнено".into(),
        (true, false) => format!("Ігровий режим увімкнено: {}", done.join(", ")),
        (false, _) => "Ігровий режим вимкнено, усе повернуто як було".into(),
    }
}

/// Фонова перевірка раз на 2 с: підняти пріоритет гри, автоматично ввімкнути/вимкнути режим.
/// `request(on)` просить вікно хабу перемкнути режим (щоб оновились трей і сповіщення).
pub fn spawn_watcher(request: fn(bool)) {
    restore_tweaks(); // хаб міг закритися з увімкненим режимом
    std::thread::spawn(move || {
        let mut seen: Option<(u32, u8)> = None; // гра й скільки перевірок поспіль її видно
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let cfg = crate::config::get();
            let game = if cfg.game_auto || (is_on() && cfg.game_boost) { fullscreen_game() } else { None };
            *CURRENT.lock().unwrap() = game.as_ref().map(|g| g.1.clone());
            if is_on() && cfg.game_boost {
                if let Some((pid, _)) = &game {
                    boost(*pid);
                }
            }
            if !cfg.game_auto {
                seen = None;
                continue;
            }
            match (&game, is_on()) {
                // гру видно ~4 с — вмикаємо
                (Some((pid, _)), false) => {
                    let n = match seen {
                        Some((p, n)) if p == *pid => n + 1,
                        _ => 1,
                    };
                    seen = Some((*pid, n));
                    if n >= 2 {
                        AUTO_PID.store(*pid, Ordering::Relaxed);
                        request(true);
                    }
                }
                // режим увімкнувся сам, а гру закрито — вимикаємо
                (_, true) => {
                    let p = AUTO_PID.load(Ordering::Relaxed);
                    if p != 0 && !alive(p) {
                        request(false);
                    }
                }
                _ => seen = None,
            }
        }
    });
}
