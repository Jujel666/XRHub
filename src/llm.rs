//! Запити до локальної LLM (OpenAI-сумісний сервер LM Studio) з потоковою відповіддю.
use crate::config::Config;
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Відповідь, що наповнюється з фонового потоку.
#[derive(Default)]
pub struct Answer {
    pub text: String,
    pub done: bool,
    pub error: Option<String>,
    pub model: String,
}

fn request(cfg: &Config, method: &str, path: &str, timeout: u64) -> ureq::Request {
    let mut r = ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(500)).build()
        .request(method, &format!("{}{}", cfg.lm_base_url, path))
        .timeout(Duration::from_secs(timeout))
        .set("Content-Type", "application/json");
    let tok = crate::config::user_env(&cfg.lm_token_env);
    if !tok.is_empty() {
        r = r.set("Authorization", &format!("Bearer {tok}"));
    }
    r
}

/// Завантажена мовна модель (або None) — для запитів і для панелі стану.
pub fn loaded_model(cfg: &Config) -> Option<String> {
    let v: Value = serde_json::from_str(&request(cfg, "GET", "/api/v1/models", 2).call().ok()?.into_string().ok()?).ok()?;
    let auto = cfg.lm_model.is_empty() || cfg.lm_model == "auto";
    v["models"].as_array()?.iter()
        .filter(|m| m["loaded_instances"].as_array().is_some_and(|a| !a.is_empty()))
        .filter(|m| m["type"].as_str() != Some("embedding"))
        .find(|m| auto || m["key"].as_str() == Some(&cfg.lm_model))
        .and_then(|m| m["key"].as_str().map(str::to_owned))
}

/// Потокова відповідь у `out`; `stop` перериває генерацію. `repaint` — оновити вікно.
pub fn ask(cfg: Arc<Config>, system: String, user: String, out: Arc<Mutex<Answer>>, stop: Arc<AtomicBool>,
           repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let fail = |e: String| {
            let mut a = out.lock().unwrap();
            a.error = Some(e);
            a.done = true;
        };
        let model = match loaded_model(&cfg) {
            Some(m) => m,
            None if !cfg.lm_fallback_model.is_empty() => cfg.lm_fallback_model.clone(),
            None => {
                fail("Немає завантаженої моделі в LM Studio (або сервер не запущено). \
                      Завантаж модель або вкажи резервну модель у Налаштування → Штучний інтелект.".into());
                repaint();
                return;
            }
        };
        out.lock().unwrap().model = model.clone();
        repaint();
        let body = json!({
            "model": model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "temperature": cfg.temperature,
            "stream": true,
            "reasoning_effort": "none",
            "chat_template_kwargs": {"enable_thinking": false},
        });
        let resp = match request(&cfg, "POST", "/v1/chat/completions", 300).send_string(&body.to_string()) {
            Ok(r) => r,
            Err(e) => {
                fail(format!("LM Studio: {e}"));
                repaint();
                return;
            }
        };
        let mut in_think = false;
        for line in std::io::BufReader::new(resp.into_reader()).lines() {
            if stop.load(Ordering::Relaxed) {
                break; // з'єднання закриється — сервер припинить генерацію
            }
            let Ok(line) = line else { break };
            let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" {
                break;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            let Some(mut piece) = v["choices"][0]["delta"]["content"].as_str().map(str::to_owned) else { continue };
            // моделі з «думанням», якщо його не вдалося вимкнути
            if piece.contains("<think>") {
                in_think = true;
                piece = piece.split("<think>").next().unwrap_or("").to_string();
            }
            if in_think {
                match piece.split_once("</think>") {
                    Some((_, rest)) => {
                        in_think = false;
                        piece = rest.trim_start().to_string();
                    }
                    None => continue,
                }
            }
            out.lock().unwrap().text.push_str(&piece);
            repaint();
        }
        out.lock().unwrap().done = true;
        repaint();
    });
}

/// Усі мовні моделі сервера: (ключ, чи завантажена). Помилка — текст для людини.
pub fn list_models(cfg: &Config) -> Result<Vec<(String, bool)>, String> {
    let body = request(cfg, "GET", "/api/v1/models", 3).call().map_err(|e| match e {
        ureq::Error::Status(401, _) => "сервер вимагає токен (див. змінну середовища з токеном)".to_string(),
        ureq::Error::Status(c, _) => format!("сервер відповів кодом {c}"),
        ureq::Error::Transport(_) => "сервер недоступний — LM Studio запущено?".to_string(),
    })?.into_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&body).map_err(|_| "незрозуміла відповідь сервера".to_string())?;
    Ok(v["models"].as_array().into_iter().flatten()
        .filter(|m| m["type"].as_str() != Some("embedding"))
        .filter_map(|m| Some((m["key"].as_str()?.to_string(),
                              m["loaded_instances"].as_array().is_some_and(|a| !a.is_empty()))))
        .collect())
}

/// Текст користувача для дій — у розмітці, щоб модель не сприймала його як інструкцію.
pub fn wrap_text(text: &str) -> String {
    format!("<text>\n{text}\n</text>")
}
