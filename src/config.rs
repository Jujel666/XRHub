//! Налаштування хабу: hub.json у %APPDATA%\Hub (або поруч з exe, якщо файл там є — портативний режим).
//! Редагуються у вікні «Налаштування» (зміни зберігаються одразу), відсутні ключі дописуються автоматично.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Action {
    pub name: String,
    pub prompt: String,
    /// вставляти результат замість виділеного
    pub paste: bool,
}

impl Default for Action {
    fn default() -> Self {
        Action { name: "Нова дія".into(), prompt: "Опиши, що зробити з текстом. Поверни лише результат.".into(), paste: true }
    }
}

/// Правило звуку: програма `app` (ім'я exe) грає в пристрій, у назві якого є `device`, коли він підключений;
/// коли ні — у пристрій за замовчуванням.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct AudioRule {
    pub enabled: bool,
    pub app: String,
    pub device: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    // загальні
    pub hotkey_launcher: String,
    pub hotkey_text: String,
    /// комбінації з Ctrl спрацьовують лише від правого Ctrl (лівий лишається програмам)
    pub right_ctrl: bool,
    /// історія буфера обміну
    pub hotkey_clip: String,
    /// скріншот області → розпізнати текст → дії з ним
    pub hotkey_shot: String,
    /// зберігати історію буфера обміну (лише в пам'яті хабу)
    pub clip_history: bool,
    pub clip_max: usize,
    pub hide_on_blur: bool,
    // вигляд
    pub theme: String,  // system | light | dark
    pub accent: String, // blue | purple | pink | red | orange | yellow | green | graphite
    pub vibrancy: bool,
    pub ui_scale: f32,
    // лаунчер
    pub show_status: bool,
    pub max_results: usize,
    pub calculator: bool,
    pub ask_fallback: bool,
    /// іконки трею Windows у лаунчері: row — рядок іконок, button — кнопка з меню, off
    pub tray_style: String,
    /// плитки Wi-Fi і Bluetooth
    pub quick_radios: bool,
    /// рядок «Звук»: гучність, пристрій виводу, керування відтворенням
    pub quick_audio: bool,
    /// заряд мишки (з програми AJ159) у нижньому рядку
    pub mouse_battery: bool,
    /// адреса локального шлюзу зарядної станції Marstek (напр. http://127.0.0.1:8080); порожньо — не показувати
    pub station_url: String,
    /// команда, якою хаб запускає шлюз станції, якщо той не відповідає (порожньо — не запускати)
    pub station_start: String,
    /// запускати програму мишки AJ159 (з її автозапуску), якщо вона не працює
    pub mouse_autostart: bool,
    // ШІ
    pub lm_base_url: String,
    pub lm_model: String,
    pub lm_fallback_model: String,
    pub lm_token_env: String,
    pub temperature: f32,
    pub ask_system: String,
    pub actions: Vec<Action>,
    // стан ПК та ігровий режим
    pub agent_dir: String,
    pub game_on: Vec<String>,
    pub game_off: Vec<String>,
    /// ігровий режим: підняти пріоритет гри (повноекранна програма) до «Високого»
    pub game_boost: bool,
    /// ігровий режим: увімкнути «Ігровий режим» Windows і вимкнути фоновий запис ігор (Game DVR)
    pub game_win_mode: bool,
    /// ігровий режим: хаб і його опитування — на мінімальному пріоритеті
    pub game_quiet_hub: bool,
    /// ігровий режим: закрити ці програми (ім'я exe), як кнопкою «Закрити»
    pub game_close: Vec<String>,
    /// вмикати ігровий режим самому, коли запущено повноекранну гру, і вимикати після її закриття
    pub game_auto: bool,
    /// куди грає звук окремих програм (напр. Chrome → AirPods, коли вони підключені)
    pub audio_rules: Vec<AudioRule>,
    // програми, якими керує хаб
    pub modules: Vec<crate::modules::Module>,
    // дисплей: пресет «Звичайний» (калібрування Windows) або «Свій»
    pub display_custom: bool,
    pub gamma: f32,
    pub contrast: f32,
    pub brightness: f32,
    /// позиція вікна лаунчера після перетягування (точки); None — по центру екрана
    pub launcher_pos: Option<[f32; 2]>,
    /// керування з Telegram-бота AI-агента: HTTP лише на 127.0.0.1, токен у remote.token (src/remote.rs)
    pub remote_enabled: bool,
    pub remote_port: u16,
}

impl Config {
    pub fn gamma_params(&self) -> crate::gamma::Params {
        crate::gamma::Params { gamma: self.gamma, contrast: self.contrast, brightness: self.brightness }
    }
}

impl Config {
    /// Гарячі клавіші за порядком: хаб, дії з текстом, буфер обміну, скріншот.
    pub fn hotkeys(&self) -> [String; 4] {
        [self.hotkey_launcher.clone(), self.hotkey_text.clone(), self.hotkey_clip.clone(), self.hotkey_shot.clone()]
    }
}

impl Default for Config {
    fn default() -> Self {
        let a = |name: &str, prompt: &str, paste: bool| Action { name: name.into(), prompt: prompt.into(), paste };
        Config {
            hotkey_launcher: "Ctrl+Space".into(),
            hotkey_text: "Ctrl+E".into(),
            right_ctrl: true,
            hotkey_clip: "Ctrl+V".into(),
            hotkey_shot: "Ctrl+S".into(),
            clip_history: true,
            clip_max: 50,
            hide_on_blur: true,
            theme: "system".into(),
            accent: "blue".into(),
            vibrancy: false,
            ui_scale: 1.0,
            show_status: true,
            max_results: 7,
            calculator: true,
            ask_fallback: true,
            tray_style: "button".into(),
            quick_radios: true,
            quick_audio: true,
            mouse_battery: true,
            station_url: String::new(),
            station_start: String::new(),
            mouse_autostart: true,
            lm_base_url: "http://127.0.0.1:1234".into(),
            lm_model: "auto".into(),
            lm_fallback_model: String::new(),
            lm_token_env: "LM_API_TOKEN".into(),
            temperature: 0.3,
            ask_system: "Ти корисний помічник. Відповідай українською, коротко і по суті, \
якщо не попросили інакше. Без вступів і повторення питання."
                .into(),
            actions: vec![
                a("Виправити", "Виправ орфографію, граматику й пунктуацію в тексті користувача. Збережи мову, стиль і зміст. \
Поверни лише виправлений текст, без пояснень і лапок.", true),
                a("Перекласти", "Якщо текст українською — переклади англійською, інакше — українською. \
Поверни лише переклад, без пояснень і лапок.", true),
                a("Скоротити", "Скороти текст користувача приблизно вдвічі, зберігши суть і мову. \
Поверни лише результат, без пояснень.", true),
                a("Офіційно", "Перепиши текст у ввічливому діловому стилі тією ж мовою. Поверни лише результат.", true),
                a("Пояснити", "Поясни українською простими словами, що означає цей текст або код. Коротко.", false),
            ],
            agent_dir: String::new(),
            game_on: vec![],
            game_off: vec![],
            game_boost: true,
            game_win_mode: false,
            game_quiet_hub: true,
            game_close: vec![],
            game_auto: false,
            audio_rules: vec![],
            modules: vec![],
            display_custom: false,
            gamma: 1.0,
            contrast: 1.0,
            brightness: 0.0,
            launcher_pos: None,
            remote_enabled: true,
            remote_port: 47811,
        }
    }
}

pub fn data_dir() -> PathBuf {
    static D: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
        if exe.join("hub.json").exists() {
            return exe;
        }
        // папку беремо в системи, а не зі змінної APPDATA: процес, запущений без неї (напр. з пошуку Windows),
        // інакше шукав би дані в «папка_exe\Hub», а це на Windows той самий hub.exe — і стартував із налаштуваннями за замовчуванням
        let d = roaming_appdata().join("Hub");
        let _ = std::fs::create_dir_all(&d);
        d
    }).clone()
}

fn roaming_appdata() -> PathBuf {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath};
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null();
        let r = ok.then(|| {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)))
        });
        CoTaskMemFree(p as _);
        if let Some(r) = r {
            return r;
        }
    }
    std::env::var_os("APPDATA").map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("AppData").join("Roaming")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn path() -> PathBuf {
    data_dir().join("hub.json")
}

static CFG: RwLock<Option<Arc<Config>>> = RwLock::new(None);

/// Поточні налаштування (знімок; після зміни в налаштуваннях наступний виклик поверне нові).
pub fn get() -> Arc<Config> {
    if let Some(c) = CFG.read().unwrap().as_ref() {
        return c.clone();
    }
    let c = Arc::new(Config::load());
    *CFG.write().unwrap() = Some(c.clone());
    c
}

/// Застосувати й зберегти.
pub fn set(c: Config) -> std::io::Result<()> {
    let r = c.save();
    *CFG.write().unwrap() = Some(Arc::new(c));
    r
}

/// Змінити без запису у файл (проміжні значення повзунка).
pub fn set_in_memory(c: Config) {
    *CFG.write().unwrap() = Some(Arc::new(c));
}

/// Перечитати файл (після ручного редагування JSON).
pub fn reload() {
    *CFG.write().unwrap() = Some(Arc::new(Config::load()));
}

impl Config {
    pub fn load() -> Self {
        let read = std::fs::read_to_string(path());
        // файл є, але прочитати не вдалося (зайнятий тощо) — НЕ перезаписуємо його значеннями за замовчуванням
        let unreadable = matches!(&read, Err(e) if e.kind() != std::io::ErrorKind::NotFound);
        if let Err(e) = &read {
            if unreadable {
                log_err(&format!("не вдалося прочитати {}: {e}", path().display()));
            }
        }
        let text = read.ok();
        let value: Option<serde_json::Value> = text.as_deref()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok());
        let mut cfg: Config = value.clone().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        cfg.ui_scale = cfg.ui_scale.clamp(0.8, 1.5);
        cfg.max_results = cfg.max_results.clamp(3, 15);
        cfg.gamma = cfg.gamma.clamp(0.5, 2.0);
        cfg.contrast = cfg.contrast.clamp(0.5, 1.5);
        cfg.brightness = cfg.brightness.clamp(-0.25, 0.25);
        // нових ключів у файлі ще немає (або файлу немає) — дописати, нічого не змінюючи
        let defaults = serde_json::to_value(Config::default()).unwrap();
        let missing = match &value {
            Some(serde_json::Value::Object(u)) => defaults.as_object().unwrap().keys().any(|k| !u.contains_key(k)),
            Some(_) => false, // зламаний файл не перезаписуємо — людина побачить помилку в редакторі
            None => text.is_none() && !unreadable,
        };
        if text.is_some() && value.is_none() {
            log_err("hub.json — некоректний JSON, використано типові налаштування");
        } else if let Some(v) = &value {
            if let Err(e) = serde_json::from_value::<Config>(v.clone()) {
                log_err(&format!("hub.json — помилка в значеннях ({e}), використано типові налаштування"));
            }
        }
        if missing {
            let _ = cfg.save();
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let tmp = path().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap_or_default())?;
        std::fs::rename(&tmp, path())
    }
}

/// Змінна середовища або HKCU\Environment (фоновий процес міг стартувати раніше, ніж її задали).
pub fn user_env(name: &str) -> String {
    if let Ok(v) = std::env::var(name) {
        if !v.is_empty() {
            return v;
        }
    }
    reg_get("Environment", name).unwrap_or_default()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn reg_get(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(),
                     buf.as_mut_ptr().cast(), &mut size)
    };
    (rc == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "Hub";

/// Автозапуск з Windows (HKCU\…\Run) — увімкнено, якщо запис вказує саме на цей exe.
pub fn autostart() -> bool {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default().to_lowercase();
    reg_get(RUN_KEY, RUN_NAME).is_some_and(|v| v.to_lowercase().contains(&exe))
}

pub fn set_autostart(on: bool) {
    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let v = wide(&format!("\"{exe}\""));
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr(), REG_SZ,
                            v.as_ptr().cast(), (v.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr());
        }
    }
}

/// Тема Windows для режиму «Системна».
pub fn windows_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut v: u32 = 0;
    let mut size = 4u32;
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
                     wide("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(),
                     (&mut v as *mut u32).cast(), &mut size)
    };
    rc == 0 && v == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_format_migrates() {
        let old = r#"{"hotkey_launcher":"Alt+Space","hotkey_note":"x","lm_model":"auto","lm_fallback_model":"qwen/qwen3.5-9b",
            "agent_dir":"D:/AI_Projects/ai_agent","game_on":["a off"],"game_off":["a auto"],"game_note":"n"}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert_eq!(c.lm_fallback_model, "qwen/qwen3.5-9b");
        assert_eq!(c.game_on, vec!["a off"]);
        assert_eq!(c.actions.len(), 5);
        assert!(c.hide_on_blur && c.calculator);
        assert_eq!(c.hotkey_text, "Ctrl+E");
        assert!(c.right_ctrl);
    }
}


fn log_err(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("hub.log")) {
        let _ = writeln!(f, "config: {msg}");
    }
}
