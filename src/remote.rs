//! Керування хабом ззовні (Telegram-бот AI-агента): маленький HTTP-сервер лише на 127.0.0.1.
//!
//!   GET  /api/status   — стан ПК, перемикачі, звук, дисплей, «Мої програми»
//!   POST /api/action   — дія, тіло JSON {"op": "...", ...} (див. `action`)
//!
//! Кожен запит має містити заголовок `X-Hub-Token` зі вмістом файлу `remote.token` у теці даних хабу
//! (%APPDATA%\Hub). Файл створюється при першому запуску. Запити з браузера (заголовок Origin) і з чужим
//! Host відхиляються, тож сторінка в браузері не може керувати хабом навіть через DNS rebinding.
//! Вимкнути: "remote_enabled": false у hub.json; порт — "remote_port".
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const MAX_BODY: usize = 64 * 1024;

pub fn token_path() -> std::path::PathBuf {
    crate::config::data_dir().join("remote.token")
}

/// Токен доступу: читається з файлу, а якщо файлу немає — створюється.
fn token() -> std::io::Result<String> {
    let p = token_path();
    if let Ok(t) = std::fs::read_to_string(&p) {
        let t = t.trim().to_string();
        if t.len() >= 32 {
            return Ok(t);
        }
    }
    let t = random_hex();
    std::fs::write(&p, &t)?;
    Ok(t)
}

/// 256 біт: ключі RandomState беруться з генератора випадкових чисел ОС.
fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    (0..4u8)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(nanos);
            h.write_u32(std::process::id());
            h.write_u8(i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// Запустити сервер у фоні (якщо ввімкнено в налаштуваннях). Помилки пишуться в hub.log.
pub fn spawn() {
    let cfg = crate::config::get();
    if !cfg.remote_enabled {
        return;
    }
    let port = cfg.remote_port;
    std::thread::spawn(move || {
        let tok = match token() {
            Ok(t) => t,
            Err(e) => return log(&format!("remote: не вдалося створити токен: {e}")),
        };
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => return log(&format!("remote: порт {port} зайнятий чи недоступний: {e}")),
        };
        for s in listener.incoming().flatten() {
            let tok = tok.clone();
            std::thread::spawn(move || {
                let _ = serve(s, &tok, port);
            });
        }
    });
}

fn log(line: &str) {
    let line = format!("{:?} {line}\n", std::time::SystemTime::now());
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(crate::config::data_dir().join("hub.log"))
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn serve(mut s: TcpStream, tok: &str, port: u16) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    let (mut len, mut auth, mut origin, mut host) = (0usize, String::new(), false, String::new());
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        let Some((k, v)) = h.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "content-length" => len = v.parse().unwrap_or(0),
            "x-hub-token" => auth = v.to_string(),
            "origin" => origin = true,
            "host" => host = v.to_ascii_lowercase(),
            _ => {}
        }
    }
    let host_ok = [format!("127.0.0.1:{port}"), format!("localhost:{port}")].contains(&host);
    if origin || !host_ok {
        return reply(&mut s, 403, &json!({"ok": false, "error": "forbidden"}));
    }
    if !eq_ct(auth.as_bytes(), tok.as_bytes()) {
        return reply(&mut s, 401, &json!({"ok": false, "error": "bad token"}));
    }
    if len > MAX_BODY {
        return reply(&mut s, 413, &json!({"ok": false, "error": "body too large"}));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let (code, v) = match (method.as_str(), path.as_str()) {
        ("GET", "/api/status") => (200, status()),
        ("POST", "/api/action") => match serde_json::from_slice::<Value>(&body) {
            Ok(a) => match action(&a) {
                Ok(msg) => (200, json!({"ok": true, "msg": msg})),
                Err(e) => (400, json!({"ok": false, "error": e})),
            },
            Err(e) => (400, json!({"ok": false, "error": format!("bad json: {e}")})),
        },
        _ => (404, json!({"ok": false, "error": "not found"})),
    };
    reply(&mut s, code, &v)
}

fn eq_ct(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn reply(s: &mut TcpStream, code: u16, v: &Value) -> std::io::Result<()> {
    let body = v.to_string();
    let reason = match code { 200 => "OK", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", _ => "Error" };
    write!(s, "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
           body.len())?;
    s.flush()
}

// ------------------------------------------------------------------ стан

fn status() -> Value {
    let s = crate::sysmon::snapshot();
    let cfg = crate::config::get();
    let modules: Vec<Value> = cfg.modules.iter().enumerate().map(|(i, m)| {
        let running = (!m.process.is_empty()).then(|| s.running.contains(&m.process.to_lowercase()));
        json!({"index": i, "name": m.name, "running": running, "can_close": !m.process.is_empty(),
               "actions": m.actions.iter().map(|a| a.name.clone()).collect::<Vec<_>>()})
    }).collect();
    let r1 = |x: f32| (x as f64 * 10.0).round() / 10.0;
    let r2 = |x: f32| (x as f64 * 100.0).round() / 100.0;
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "game": crate::game_on(),
        "cpu": r1(s.cpu),
        "ram": {"used_gb": r1(s.ram_used_gb), "total_gb": r1(s.ram_total_gb)},
        "gpu": s.gpu.as_ref().map(|g| json!({"name": g.name, "temp": g.temp, "util": g.util,
                                             "vram_used_gb": r1(g.vram_used_gb), "vram_total_gb": r1(g.vram_total_gb)})),
        "llm": s.llm,
        "agent_mode": s.agent_mode,
        "voice_input": s.voice_input,
        "wifi": s.radios.wifi,
        "bt": s.radios.bt,
        "ssid": s.radios.ssid,
        "mouse": s.mouse.as_ref().map(|m| json!({"battery": m.battery, "online": m.online, "connected": m.connected,
                                                 "charging": m.charging})),
        "station": s.station.as_ref().map(|st| json!({"pct": st.pct, "label": st.label, "online": st.online})),
        "audio": s.audio.as_ref().map(|a| json!({
            "volume": (a.volume * 100.0).round() as i32,
            "muted": a.muted,
            "default_id": a.default_id,
            "devices": a.devices.iter().map(|d| json!({"id": d.id, "name": d.name})).collect::<Vec<_>>(),
            "now": a.now.as_ref().map(|n| json!({"title": n.title, "artist": n.artist, "playing": n.playing})),
        })),
        "display": {"custom": cfg.display_custom, "gamma": r2(cfg.gamma), "contrast": r2(cfg.contrast), "brightness": r2(cfg.brightness)},
        "modules": modules,
    })
}

// ------------------------------------------------------------------ дії

/// Виконати дію. Ok — короткий опис для людини, Err — причина.
fn action(a: &Value) -> Result<String, String> {
    let op = a["op"].as_str().ok_or("немає поля op")?;
    let on = a["on"].as_bool();
    match op {
        "wifi" | "bt" => {
            let wifi = op == "wifi";
            let cur = crate::shell::radios();
            let now = if wifi { cur.wifi } else { cur.bt }.ok_or("адаптер не знайдено")?;
            let want = on.unwrap_or(!now);
            wait(|done| crate::shell::set_radio(wifi, want, done), 10)?;
            Ok(format!("{} {}", if wifi { "Wi-Fi" } else { "Bluetooth" }, if want { "увімкнено" } else { "вимкнено" }))
        }
        "game" => {
            let want = on.unwrap_or(!crate::game_on());
            crate::set_game(want);
            Ok(if want { "Ігровий режим увімкнено" } else { "Ігровий режим вимкнено" }.into())
        }
        "display" => {
            let mut c = (*crate::config::get()).clone();
            if let Some(g) = a["gamma"].as_f64() {
                c.gamma = (g as f32).clamp(0.5, 2.0);
                c.display_custom = true;
            }
            if let Some(x) = a["custom"].as_bool() {
                c.display_custom = x;
            }
            crate::gamma::apply(c.display_custom, c.gamma_params())?;
            let msg = if c.display_custom { format!("Дисплей: свій профіль, гама {:.2}", c.gamma) } else { "Дисплей: звичайний".into() };
            crate::config::set(c).map_err(|e| e.to_string())?;
            crate::config_changed();
            Ok(msg)
        }
        "volume" => {
            let cur = crate::audio::state().ok_or("немає пристрою виводу")?;
            let v = if let Some(v) = a["value"].as_f64() {
                v as f32 / 100.0
            } else if let Some(d) = a["delta"].as_f64() {
                cur.volume + d as f32 / 100.0
            } else {
                return Err("потрібне value (0–100) або delta".into());
            }
            .clamp(0.0, 1.0);
            crate::audio::set_volume(v);
            Ok(format!("Гучність {}%", (v * 100.0).round() as i32))
        }
        "mute" => {
            let cur = crate::audio::state().ok_or("немає пристрою виводу")?;
            let want = on.unwrap_or(!cur.muted);
            crate::audio::set_mute(want);
            Ok(if want { "Звук вимкнено" } else { "Звук увімкнено" }.into())
        }
        "media" => {
            use crate::audio::Media;
            let (m, msg) = match a["cmd"].as_str().unwrap_or("play") {
                "next" => (Media::Next, "Наступний трек"),
                "prev" => (Media::Prev, "Попередній трек"),
                _ => (Media::PlayPause, "Відтворення / пауза"),
            };
            crate::audio::media(m);
            Ok(msg.into())
        }
        "audio_device" => {
            let cur = crate::audio::state().ok_or("немає пристроїв виводу")?;
            let dev = match (a["id"].as_str(), a["index"].as_u64()) {
                (Some(id), _) => cur.devices.iter().find(|d| d.id == id),
                (None, Some(i)) => cur.devices.get(i as usize),
                _ => return Err("потрібне id або index пристрою".into()),
            }
            .ok_or("пристрій не знайдено")?
            .clone();
            wait(|done| crate::audio::set_default(dev.id.clone(), done), 8)?;
            Ok(format!("Вивід звуку: {}", dev.name))
        }
        "module" => {
            let cfg = crate::config::get();
            let i = a["index"].as_u64().ok_or("потрібен index програми")? as usize;
            let m = cfg.modules.get(i).ok_or("немає програми з таким номером")?.clone();
            let need_proc = || if m.process.is_empty() { Err(format!("{}: не вказано процес, хаб не знає, що закривати", m.name)) } else { Ok(()) };
            match a["do"].as_str().unwrap_or("launch") {
                "launch" => {
                    m.launch();
                    Ok(format!("{} — запуск", m.name))
                }
                "close" => {
                    need_proc()?;
                    m.close(false);
                    Ok(format!("{} — закриваю", m.name))
                }
                "kill" => {
                    need_proc()?;
                    m.close(true);
                    Ok(format!("{} — завершено", m.name))
                }
                "restart" => {
                    need_proc()?;
                    m.close(true);
                    std::thread::sleep(Duration::from_millis(1200));
                    m.launch();
                    Ok(format!("{} — перезапуск", m.name))
                }
                "action" => {
                    let k = a["action"].as_u64().ok_or("потрібен номер дії action")? as usize;
                    let act = m.actions.get(k).ok_or("немає такої дії")?;
                    crate::modules::run_action(act);
                    Ok(format!("{}: {}", m.name, act.name))
                }
                other => Err(format!("невідома дія з програмою: {other}")),
            }
        }
        "launcher" => {
            crate::post_launcher();
            Ok("Лаунчер відкрито на ПК".into())
        }
        other => Err(format!("невідома дія: {other}")),
    }
}

/// Дочекатися результату функції з колбеком (перемикання радіо, пристрою звуку).
fn wait(f: impl FnOnce(Box<dyn FnOnce(Result<(), String>) + Send>), secs: u64) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    f(Box::new(move |r| {
        let _ = tx.send(r);
    }));
    rx.recv_timeout(Duration::from_secs(secs)).unwrap_or(Err("Windows не відповіла вчасно".into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn token_is_hex_256() {
        let t = super::random_hex();
        assert_eq!(t.len(), 64);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(t, super::random_hex());
    }

    #[test]
    fn constant_time_eq() {
        assert!(super::eq_ct(b"abc", b"abc"));
        assert!(!super::eq_ct(b"abc", b"abd"));
        assert!(!super::eq_ct(b"abc", b"ab"));
    }
}
