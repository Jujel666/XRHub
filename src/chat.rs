//! Чат з AI-агентом (ai_agent) через його чергу: повідомлення → `inbox\hub-*.txt`,
//! відповідь ← `outbox\hub-*.answer.txt`. Агент у режимі черги (`agent.py --inbox`) пам'ятає розмову,
//! доки його не перезапустять або не надішлють `/new`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
pub enum Who {
    Me,
    Agent,
    Info,
}

#[derive(Default)]
pub struct Chat {
    pub msgs: Vec<(Who, String)>,
    /// чекаємо відповідь на цей файл
    pub waiting: Option<(String, Instant)>,
    /// агент у режимі черги запущений (None — ще не перевірено)
    pub queue_running: Option<bool>,
}

pub type Shared = Arc<Mutex<Chat>>;

fn dirs(agent_dir: &str) -> Option<(PathBuf, PathBuf)> {
    let d = Path::new(agent_dir);
    d.join("agent.py").exists().then(|| (d.join("inbox"), d.join("outbox")))
}

/// Чи запущено `agent.py --inbox` (перевірка у фоні).
pub fn check_queue(chat: Shared, repaint: fn()) {
    std::thread::spawn(move || {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let Ok(mut sys) = System::new() else { return };
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always));
        let on = sys.processes().values().any(|p| {
            let cmd: Vec<String> = p.cmd().iter().map(|s| s.to_string_lossy().to_lowercase()).collect();
            cmd.iter().any(|s| s.ends_with("agent.py")) && cmd.iter().any(|s| s == "--inbox")
        });
        chat.lock().unwrap().queue_running = Some(on);
        repaint();
    });
}

/// Запустити агента в режимі черги (окремим процесом, без вікна).
pub fn start_queue(agent_dir: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    dirs(agent_dir).ok_or("Не знайдено agent.py — вкажи папку агента в Налаштування → AI-агент")?;
    std::process::Command::new("uv").args(["run", "--python", "3.12", "agent.py", "--inbox"])
        .current_dir(agent_dir).creation_flags(0x0800_0000).spawn()
        .map_err(|e| format!("Не вдалося запустити агента (потрібен uv): {e}"))?;
    Ok(())
}

/// Надіслати повідомлення агенту й чекати відповідь у фоні.
pub fn send(chat: Shared, agent_dir: &str, text: &str, repaint: fn()) -> Result<(), String> {
    let (inbox, outbox) = dirs(agent_dir).ok_or("Не знайдено agent.py — вкажи папку агента в Налаштування → AI-агент")?;
    std::fs::create_dir_all(&inbox).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let name = format!("hub-{stamp}");
    // спершу тимчасовий файл, потім перейменування — агент не прочитає недописане
    let tmp = inbox.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, inbox.join(format!("{name}.txt"))).map_err(|e| e.to_string())?;
    {
        let mut c = chat.lock().unwrap();
        if text != "/new" {
            c.msgs.push((Who::Me, text.to_string()));
            c.waiting = Some((name.clone(), Instant::now()));
        }
    }
    repaint();
    if text == "/new" {
        return Ok(());
    }
    std::thread::spawn(move || {
        let ans = outbox.join(format!("{name}.answer.txt"));
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30 * 60) {
            std::thread::sleep(Duration::from_millis(700));
            if chat.lock().unwrap().waiting.as_ref().map(|w| &w.0) != Some(&name) {
                return; // скасовано
            }
            if let Ok(t) = std::fs::read_to_string(&ans) {
                let _ = std::fs::remove_file(&ans);
                let mut c = chat.lock().unwrap();
                c.msgs.push((Who::Agent, t.trim_start_matches('\u{feff}').trim().to_string()));
                c.waiting = None;
                drop(c);
                repaint();
                return;
            }
        }
        let mut c = chat.lock().unwrap();
        c.msgs.push((Who::Info, "Агент не відповів за 30 хв.".into()));
        c.waiting = None;
        drop(c);
        repaint();
    });
    Ok(())
}
