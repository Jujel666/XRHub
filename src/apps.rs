//! Пошук програм: усе з меню «Пуск» (і класичні, і з Microsoft Store) через Get-StartApps,
//! запуск через shell:AppsFolder. Частота запусків підтягує улюблені програми вгору.
use serde_json::Value;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::sync::{Arc, Mutex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct App {
    pub name: String,
    pub id: String,
}

#[derive(Default)]
pub struct Index {
    pub apps: Vec<App>,
    pub usage: HashMap<String, u32>,
    pub ready: bool,
}

fn usage_path() -> std::path::PathBuf {
    crate::config::data_dir().join("usage.json")
}

/// Індексування у фоні (~1 с): PowerShell повертає назву й AppID кожного ярлика «Пуску».
pub fn spawn_index(index: Arc<Mutex<Index>>) {
    std::thread::spawn(move || {
        let usage: HashMap<String, u32> = std::fs::read_to_string(usage_path()).ok()
            .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command",
                   "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let mut apps = vec![];
        if let Ok(o) = out {
            if let Ok(Value::Array(a)) = serde_json::from_slice::<Value>(&o.stdout) {
                for x in a {
                    let (Some(n), Some(id)) = (x["Name"].as_str(), x["AppID"].as_str()) else { continue };
                    let low = n.to_lowercase();
                    const JUNK: &[&str] = &["uninstall", "видалити", "удалить", "readme", "documentation", "reference",
                                            "manual", "license", "release notes", "help", "website", "довідка"];
                    if JUNK.iter().any(|w| low.contains(w)) {
                        continue;
                    }
                    apps.push(App { name: n.to_string(), id: id.to_string() });
                }
            }
        }
        apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        apps.dedup_by(|a, b| a.name == b.name);
        let mut i = index.lock().unwrap();
        i.apps = apps;
        i.usage = usage;
        i.ready = true;
    });
}

/// Оцінка збігу: початок назви > початок слова > підрядок > літери по порядку. 0 = не підходить.
fn score(name: &str, q: &str) -> i32 {
    let n = name.to_lowercase();
    if n.starts_with(q) {
        return 1000 - n.len() as i32;
    }
    if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) {
        return 800 - n.len() as i32;
    }
    if n.contains(q) {
        return 600 - n.len() as i32;
    }
    // абревіатура / літери по порядку: "vsc" → "Visual Studio Code"
    let mut it = n.chars();
    let mut gaps = 0;
    for qc in q.chars() {
        let mut found = false;
        for c in it.by_ref() {
            if c == qc {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return 0;
        }
    }
    (300 - gaps).max(1)
}

pub fn search(index: &Index, query: &str, limit: usize) -> Vec<App> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let mut v: Vec<(i32, &App)> = index.apps.iter()
        .map(|a| (score(&a.name, &q), a))
        .filter(|(s, _)| *s > 0)
        .map(|(s, a)| (s + 40 * index.usage.get(&a.id).copied().unwrap_or(0).min(10) as i32, a))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(limit).map(|(_, a)| a.clone()).collect()
}

pub fn launch(index: &Arc<Mutex<Index>>, app: &App) {
    let _ = std::process::Command::new("explorer.exe").arg(format!("shell:AppsFolder\\{}", app.id)).spawn();
    let mut i = index.lock().unwrap();
    *i.usage.entry(app.id.clone()).or_insert(0) += 1;
    let _ = std::fs::write(usage_path(), serde_json::to_string(&i.usage).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::score;
    #[test]
    fn ranking() {
        assert!(score("Google Chrome", "chr") > score("Microsoft Edge", "chr"));
        assert!(score("Chrome", "chr") > score("Google Chrome", "chr"));
        assert!(score("Visual Studio Code", "vsc") > 0);
        assert_eq!(score("Notepad", "xyz"), 0);
    }
}

/// Забути історію запусків (порядок результатів знову лише за збігом назви).
pub fn clear_usage(index: &Arc<Mutex<Index>>) {
    index.lock().unwrap().usage.clear();
    let _ = std::fs::remove_file(usage_path());
}
