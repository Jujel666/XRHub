//! Панель стану: CPU, RAM, GPU (NVML), модель у LM Studio, режим AI-агента, голосовий ввід.
//! Оновлюється у фоні лише поки вікно відкрите (у простої хаб нічого не опитує).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default, Clone)]
pub struct Status {
    pub cpu: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu: Option<Gpu>,
    pub llm: Option<String>,
    pub llm_checked: bool,
    pub agent_mode: Option<String>,
    pub voice_input: Option<bool>,
    /// імена запущених процесів (нижній регістр) — для стану модулів
    pub running: std::collections::HashSet<String>,
    /// іконки трею запущених програм
    pub tray: Vec<crate::shell::TrayApp>,
    pub radios: crate::shell::Radios,
    pub mouse: Option<crate::shell::Mouse>,
    pub station: Option<crate::shell::Station>,
    pub audio: Option<crate::audio::Audio>,
}

#[derive(Clone)]
pub struct Gpu {
    pub name: String,
    pub temp: u32,
    pub util: u32,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
}

pub fn spawn(out: Arc<Mutex<Status>>, active: Arc<AtomicBool>, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
        let Ok(mut sys) = System::new() else { return };
        let nvml = nvml_wrapper::Nvml::init().ok();
        let mut tick = 0u32;
        let mut was_active = false;
        let mut cpu = CpuMeter::default();
        cpu.sample();
        loop {
            if !active.load(Ordering::Relaxed) {
                was_active = false;
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            // вікно щойно відкрили — повільні перевірки (мишка, станція, звук) одразу, а не через ~3 с
            if !was_active {
                tick = 0;
                was_active = true;
            }
            sys.refresh_memory();
            let gpu = nvml.as_ref().and_then(|n| {
                let d = n.device_by_index(0).ok()?;
                let m = d.memory_info().ok()?;
                Some(Gpu {
                    name: d.name().unwrap_or_default().replace("NVIDIA GeForce ", ""),
                    temp: d.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).unwrap_or(0),
                    util: d.utilization_rates().map(|u| u.gpu).unwrap_or(0),
                    vram_used_gb: m.used as f32 / 1e9,
                    vram_total_gb: m.total as f32 / 1e9,
                })
            });
            // повільніші перевірки — раз на ~3 с
            let slow = tick % 3 == 0;
            let cfg = crate::config::get();
            let (llm, agent, voice) = if slow {
                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
                let running: std::collections::HashSet<String> =
                    sys.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect();
                let voice = running.contains("voice-input.exe");
                let agent = (!cfg.agent_dir.is_empty()).then(|| {
                    std::fs::read_to_string(std::path::Path::new(&cfg.agent_dir).join("state").join("mode.json")).ok()
                        .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
                        .and_then(|v| v["mode"].as_str().map(str::to_uppercase))
                        .unwrap_or_else(|| "?".into())
                });
                // мережа й COM — поза блокуванням стану (інакше вікно чекає до 1,5 с на відповідь станції)
                (Some((crate::llm::loaded_model(&cfg), crate::shell::radios(), crate::shell::mouse(),
                       crate::shell::station(&cfg.station_url), crate::audio::state())), agent, Some((voice, running)))
            } else {
                (None, None, None)
            };
            {
                let mut s = out.lock().unwrap();
                s.cpu = cpu.sample();
                s.ram_used_gb = sys.used_memory() as f32 / 1e9;
                s.ram_total_gb = sys.total_memory() as f32 / 1e9;
                s.gpu = gpu;
                if let Some((l, radios, mouse, station, audio)) = llm {
                    s.llm = l;
                    s.llm_checked = true;
                    s.agent_mode = agent;
                    if let Some((v, r)) = voice {
                        s.voice_input = Some(v);
                        s.tray = crate::shell::tray_apps(&r);
                        s.running = r;
                    }
                    s.radios = radios;
                    s.mouse = mouse;
                    s.station = station;
                    s.audio = audio;
                }
            }
            repaint();
            tick += 1;
            std::thread::sleep(Duration::from_millis(1000));
        }
    });
}

/// Разовий знімок стану (для керування з Telegram, коли вікно сховане і фонове опитування стоїть). ~0.3 с.
pub fn snapshot() -> Status {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let cfg = crate::config::get();
    let mut s = Status::default();
    let mut cpu = CpuMeter::default();
    cpu.sample();
    if let Ok(mut sys) = System::new() {
        sys.refresh_memory();
        s.ram_used_gb = sys.used_memory() as f32 / 1e9;
        s.ram_total_gb = sys.total_memory() as f32 / 1e9;
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        s.running = sys.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect();
    }
    s.voice_input = Some(s.running.contains("voice-input.exe"));
    s.gpu = nvml_wrapper::Nvml::init().ok().and_then(|n| {
        let d = n.device_by_index(0).ok()?;
        let m = d.memory_info().ok()?;
        Some(Gpu {
            name: d.name().unwrap_or_default().replace("NVIDIA GeForce ", ""),
            temp: d.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).unwrap_or(0),
            util: d.utilization_rates().map(|u| u.gpu).unwrap_or(0),
            vram_used_gb: m.used as f32 / 1e9,
            vram_total_gb: m.total as f32 / 1e9,
        })
    });
    s.llm = crate::llm::loaded_model(&cfg);
    s.llm_checked = true;
    s.agent_mode = (!cfg.agent_dir.is_empty()).then(|| {
        std::fs::read_to_string(std::path::Path::new(&cfg.agent_dir).join("state").join("mode.json")).ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| v["mode"].as_str().map(str::to_uppercase))
            .unwrap_or_else(|| "?".into())
    });
    s.radios = crate::shell::radios();
    s.mouse = crate::shell::mouse();
    s.station = crate::shell::station(&cfg.station_url);
    s.audio = crate::audio::state();
    std::thread::sleep(Duration::from_millis(300));
    s.cpu = cpu.sample();
    s
}

/// Ігровий режим: команди з налаштувань (cmd /c), без вікон. Повертає опис результату.
pub fn run_commands(cmds: &[String]) -> String {
    use std::os::windows::process::CommandExt;
    let mut fails = vec![];
    for c in cmds {
        let ok = std::process::Command::new("cmd").args(["/C", c]).creation_flags(0x0800_0000)
            .status().is_ok_and(|s| s.success());
        if !ok {
            fails.push(c.as_str());
        }
    }
    if fails.is_empty() { format!("виконано команд: {}", cmds.len()) } else { format!("не вдалося: {}", fails.join("; ")) }
}

/// Навантаження процесора через GetSystemTimes (PDH-лічильники на деяких твікнутих системах вимкнені).
#[derive(Default)]
struct CpuMeter {
    prev: (u64, u64),
}

impl CpuMeter {
    fn sample(&mut self) -> f32 {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetSystemTimes;
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 3];
        if unsafe { GetSystemTimes(&mut t[0], &mut t[1], &mut t[2]) } == 0 {
            return 0.0;
        }
        let v = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        let (idle, total) = (v(&t[0]), v(&t[1]) + v(&t[2])); // kernel уже містить idle
        let (di, dt) = (idle.saturating_sub(self.prev.0), total.saturating_sub(self.prev.1));
        self.prev = (idle, total);
        if dt == 0 { 0.0 } else { (100.0 * (1.0 - di as f32 / dt as f32)).clamp(0.0, 100.0) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cpu_usage_nonzero() {
        let mut m = super::CpuMeter::default();
        m.sample();
        let t = std::time::Instant::now();
        while t.elapsed().as_millis() < 300 { std::hint::black_box(0u64.wrapping_add(1)); }
        let v = m.sample();
        assert!(v > 0.0 && v <= 100.0, "cpu {v}");
    }
}
