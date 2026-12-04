//! Модулі: програми, якими керує хаб. Запуск, закриття, стан (чи запущена) і власні дії-команди.
//! Додаються з пошуку встановлених програм, через «Огляд…» у Провіднику або з готових шаблонів.
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::Path;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct ModAction {
    pub name: String,
    /// команда cmd (без вікна)
    pub command: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Module {
    pub name: String,
    /// шлях до exe / ярлика / файлу або shell:AppsFolder\<id>
    pub target: String,
    pub args: String,
    /// ім'я процесу для стану й закриття (напр. app.exe); порожньо — стан невідомий
    pub process: String,
    pub actions: Vec<ModAction>,
    /// лівий клік по плитці на головній вмикає/вимикає програму (меню — правим кліком)
    pub click_toggle: bool,
}

impl Module {
    pub fn is_exe(&self) -> bool {
        self.target.to_lowercase().ends_with(".exe")
    }

    pub fn launch(&self) {
        let r = if self.is_exe() {
            let mut c = std::process::Command::new(&self.target);
            if let Some(dir) = Path::new(&self.target).parent() {
                c.current_dir(dir);
            }
            if !self.args.trim().is_empty() {
                c.raw_arg(&self.args);
            }
            c.spawn().map(|_| ())
        } else {
            // ярлики, документи, програми з «Пуску» — як подвійний клік у Провіднику
            std::process::Command::new("explorer.exe").arg(&self.target).spawn().map(|_| ())
        };
        let _ = r;
    }

    /// Закрити (м'яко — програма може запитати про збереження) або завершити примусово.
    pub fn close(&self, force: bool) {
        if self.process.is_empty() {
            return;
        }
        let mut args = vec!["/IM", self.process.as_str(), "/T"];
        if force {
            args.push("/F");
        }
        let _ = std::process::Command::new("taskkill").args(&args).creation_flags(CREATE_NO_WINDOW).spawn();
    }

    pub fn folder(&self) -> Option<String> {
        let p = Path::new(&self.target);
        if p.is_dir() {
            return Some(self.target.clone());
        }
        p.parent().filter(|d| d.is_dir()).map(|d| d.display().to_string())
    }
}

pub fn run_action(a: &ModAction) {
    let cmd = a.command.clone();
    std::thread::spawn(move || crate::sysmon::run_commands(&[cmd]));
}

/// Модуль із файлу, вибраного в Провіднику.
pub fn from_path(path: &str) -> Module {
    let p = Path::new(path);
    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    let process = if path.to_lowercase().ends_with(".exe") {
        p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        String::new()
    };
    Module { name, target: path.to_string(), process, ..Default::default() }
}

/// Модуль із програми меню «Пуск» (AppID класичних програм часто містить шлях до exe).
pub fn from_app(app: &crate::apps::App) -> Module {
    let low = app.id.to_lowercase();
    let process = if low.ends_with(".exe") {
        app.id.rsplit(['\\', '/']).next().unwrap_or_default().to_string()
    } else {
        String::new()
    };
    Module { name: app.name.clone(), target: format!("shell:AppsFolder\\{}", app.id), process, ..Default::default() }
}

/// Готові шаблони для того, що знайдено на цьому ПК.
pub fn templates(agent_dir: &str) -> Vec<Module> {
    let mut v = vec![];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let exe = Path::new(&local).join("Programs").join("VoiceInput").join("voice-input.exe");
        if exe.exists() {
            v.push(Module {
                name: "Голосовий ввід".into(),
                target: exe.display().to_string(),
                process: "voice-input.exe".into(),
                actions: vec![ModAction { name: "Зупинити".into(), command: "taskkill /F /IM voice-input.exe".into() }],
                ..Default::default()
            });
        }
    }
    if !agent_dir.is_empty() && Path::new(agent_dir).join("ai.bat").exists() {
        let bat = Path::new(agent_dir).join("ai.bat").display().to_string();
        let a = |name: &str, mode: &str| ModAction { name: name.into(), command: format!("\"{bat}\" {mode}") };
        v.push(Module {
            name: "AI-агент".into(),
            target: agent_dir.to_string(),
            actions: vec![a("Режим ON", "on"), a("Режим AUTO", "auto"), a("Режим OFF", "off")],
            ..Default::default()
        });
    }
    v
}

/// Діалог вибору файлу (блокує — викликати з окремого потоку).
pub fn pick_file() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
    let filter: Vec<u16> = "Програми та ярлики\0*.exe;*.lnk;*.bat;*.cmd\0Усі файли\0*.*\0\0".encode_utf16().collect();
    let title: Vec<u16> = "Додати програму до хабу\0".encode_utf16().collect();
    let mut buf = vec![0u16; 1024];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = crate::effects::HWND.load(std::sync::atomic::Ordering::Relaxed) as _;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&buf[..n]))
}
