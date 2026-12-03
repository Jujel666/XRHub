//! Те, що «скопійовано» з панелі задач Windows: іконки трею (область сповіщень),
//! перемикачі Wi-Fi / Bluetooth і заряд мишки з програми AJ159.
//!
//! Іконки: Windows 11 зберігає знімок кожної іконки трею в реєстрі
//! (HKCU\Control Panel\NotifyIconSettings\<id>: ExecutablePath, InitialTooltip, IconSnapshot = PNG).
//! Показуємо лише ті, чиї процеси зараз запущені. Клік передаємо справжній іконці через
//! UI Automation (кнопки «SystemTrayIcon» на панелі задач і в меню прихованих іконок).
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone)]
pub struct TrayApp {
    pub exe: String,
    /// ім'я файлу в нижньому регістрі (для порівняння з процесами)
    pub file: String,
    pub name: String,
    pub tip: String,
    pub png: Arc<Vec<u8>>,
}

impl TrayApp {
    /// Слова, за якими шукаємо кнопку цієї програми в треї (назва кнопки = підказка іконки).
    fn hints(&self) -> Vec<String> {
        let stem = self.file.trim_end_matches(".exe").to_string();
        let mut h = vec![stem.clone(), stem.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()];
        let t = first_part(&self.tip).to_lowercase();
        if !t.is_empty() {
            h.push(t);
        }
        h.retain(|s| s.chars().count() >= 3);
        h.dedup();
        h
    }
}

fn first_part(s: &str) -> &str {
    let l = s.lines().next().unwrap_or("");
    match l.find(" — ").or_else(|| l.find(" - ")) {
        Some(i) => l[..i].trim(),
        None => l.trim(),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_get(path: &str, name: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_ANY};
    let (p, n) = (wide(path), wide(name));
    let mut size = 0u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, p.as_ptr(), n.as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if RegGetValueW(HKEY_CURRENT_USER, p.as_ptr(), n.as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
        buf.truncate(size as usize);
        Some(buf)
    }
}

fn reg_str(path: &str, name: &str) -> String {
    reg_get(path, name)
        .map(|b| {
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&w).trim_end_matches('\0').to_string()
        })
        .unwrap_or_default()
}

/// {GUID відомої папки}\шлях → звичайний шлях.
fn resolve(p: &str) -> String {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let win = env("SystemRoot");
    for (g, base) in [
        ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", win.clone()),
        ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", format!("{win}\\System32")),
        ("{6D809377-6AF0-444B-8957-A3773F02200E}", env("ProgramW6432")),
        ("{905E63B6-C1BF-494E-B29C-65B732D3D21A}", env("ProgramFiles")),
        ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", env("ProgramFiles(x86)")),
    ] {
        if p.len() > g.len() && p[..g.len()].eq_ignore_ascii_case(g) {
            return format!("{base}{}", &p[g.len()..]);
        }
    }
    p.to_string()
}

/// Іконки трею запущених програм, без дублікатів, за назвою.
pub fn tray_apps(running: &HashSet<String>) -> Vec<TrayApp> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    const ROOT: &str = "Control Panel\\NotifyIconSettings";
    let mut keys = vec![];
    unsafe {
        let mut h: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(ROOT).as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return vec![];
        }
        for i in 0.. {
            let mut name = [0u16; 128];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(h, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            keys.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        RegCloseKey(h);
    }
    let me = std::env::current_exe().ok().and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()));
    let mut out: Vec<TrayApp> = vec![];
    for k in keys {
        let path = format!("{ROOT}\\{k}");
        let exe = resolve(&reg_str(&path, "ExecutablePath"));
        let file = exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
        if file.is_empty() || file == "explorer.exe" || Some(&file) == me.as_ref() || !running.contains(&file) {
            continue;
        }
        let Some(png) = reg_get(&path, "IconSnapshot") else { continue };
        let tip = reg_str(&path, "InitialTooltip");
        if let Some(o) = out.iter_mut().find(|o| o.file == file) {
            if o.tip.is_empty() && !tip.is_empty() {
                o.tip = tip;
            }
            continue;
        }
        out.push(TrayApp { exe, file, name: String::new(), tip, png: Arc::new(png) });
    }
    for a in &mut out {
        let t = first_part(&a.tip);
        a.name = if !t.is_empty() {
            t.to_string()
        } else {
            let stem = a.exe.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches(".exe").trim_end_matches(".EXE");
            let mut c = stem.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
    }
    for a in &mut out {
        // «MSI Afterburner v4.6.6.16757» → «MSI Afterburner»
        if let Some(i) = a.name.rfind(" v") {
            if a.name[i + 2..].starts_with(|c: char| c.is_ascii_digit()) {
                a.name.truncate(i);
            }
        }
        if a.file == "securityhealthsystray.exe" {
            a.name = "Безпека Windows".into();
        }
    }
    let mut seen = HashSet::new();
    out.retain(|a| seen.insert(a.name.to_lowercase()));
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// PNG → RGBA для текстури egui.
pub fn decode_png(bytes: &[u8]) -> Option<eframe::egui::ColorImage> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// Клік по справжній іконці трею (ліва кнопка — як клік, права — її меню).
/// Якщо іконку не знайдено — просто запускаємо програму (більшість трей-програм тоді показують вікно).
pub fn click(app: &TrayApp, right: bool) {
    let hints = app.hints();
    let exe = app.exe.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150)); // хаб уже сховався
        let ok = unsafe { uia_click(&hints, right) }.unwrap_or(false);
        if !ok && std::path::Path::new(&exe).exists() {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new(&exe).creation_flags(0x0800_0000).spawn();
        }
    });
}

unsafe fn uia_click(hints: &[String], right: bool) -> windows::core::Result<bool> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let cond = uia.CreateTrueCondition()?;
        let matches = |e: &IUIAutomationElement| -> bool {
            let n = e.CurrentName().map(|b| b.to_string().to_lowercase()).unwrap_or_default();
            !n.is_empty() && hints.iter().any(|h| n.contains(h.as_str()))
        };
        // справжній клік мишею по іконці — програми реагують на нього надійніше, ніж на Invoke
        let act = |e: &IUIAutomationElement| -> windows::core::Result<bool> {
            let r = e.CurrentBoundingRectangle()?;
            mouse_click((r.left + r.right) / 2, (r.top + r.bottom) / 2, right);
            Ok(true)
        };
        // 1) видимі іконки на панелі задач
        let tb = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let all = uia.ElementFromHandle(tb)?.FindAll(TreeScope_Descendants, &cond)?;
        let mut chevron: Option<IUIAutomationElement> = None;
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            if e.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default() != "SystemTrayIcon" {
                continue;
            }
            if chevron.is_none() {
                chevron = Some(e); // перша — «Показати приховані піктограми»
                continue;
            }
            #[cfg(test)]
            eprintln!("taskbar: {:?}", e.CurrentName().map(|b| b.to_string()));
            if matches(&e) {
                return act(&e);
            }
        }
        // 2) меню прихованих іконок
        let find_ov = || FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok().filter(|h| IsWindowVisible(*h).as_bool());
        let mut ov = find_ov();
        let opened = ov.is_none();
        if opened {
            if let Some(c) = &chevron {
                let p: IUIAutomationInvokePattern = c.GetCurrentPatternAs(UIA_InvokePatternId)?;
                p.Invoke()?;
            }
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(40));
                ov = find_ov();
                if ov.is_some() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        #[cfg(test)]
        eprintln!("overflow window: {ov:?} opened={opened}");
        let Some(ov) = ov else { return Ok(false) };
        let all = uia.ElementFromHandle(ov)?.FindAll(TreeScope_Descendants, &cond)?;
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            #[cfg(test)]
            eprintln!("ov: {:?} {:?} {:?}", e.CurrentControlType(), e.CurrentName().map(|b| b.to_string()), e.CurrentAutomationId().map(|b| b.to_string()));
            if e.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default() == "NotifyItemIcon" && matches(&e) {
                return act(&e);
            }
        }
        // не знайшли — закрити меню, яке самі відкрили
        if opened {
            if let Some(c) = &chevron {
                if let Ok(p) = c.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    let _ = p.Invoke();
                }
            }
        }
        Ok(false)
    }
}

/// Клік у точці екрана. Після лівого кліку курсор повертається на місце;
/// після правого — лишається, бо меню програми відкривається біля курсора.
fn mouse_click(x: i32, y: i32, right: bool) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
    let mk = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } };
    let (down, up) = if right { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
    unsafe {
        let mut was = POINT::default();
        let _ = GetCursorPos(&mut was);
        let _ = SetCursorPos(x, y);
        std::thread::sleep(std::time::Duration::from_millis(40));
        SendInput(&[mk(down)], size_of::<INPUT>() as i32);
        std::thread::sleep(std::time::Duration::from_millis(30));
        SendInput(&[mk(up)], size_of::<INPUT>() as i32);
        if !right {
            std::thread::sleep(std::time::Duration::from_millis(60));
            let _ = SetCursorPos(was.x, was.y);
        }
    }
}

// ---------------------------------------------------------------- Wi-Fi / Bluetooth

#[derive(Clone, Default, PartialEq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bt: Option<bool>,
    pub ssid: Option<String>,
}

pub fn radios() -> Radios {
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    let mut r = Radios::default();
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.join()) else { return r };
    for x in list {
        let on = x.State().map(|s| s == RadioState::On).unwrap_or(false);
        match x.Kind() {
            Ok(RadioKind::WiFi) => r.wifi = Some(r.wifi.unwrap_or(false) || on),
            Ok(RadioKind::Bluetooth) => r.bt = Some(r.bt.unwrap_or(false) || on),
            _ => {}
        }
    }
    if r.wifi == Some(true) {
        r.ssid = unsafe { ssid() };
    }
    r
}

/// Увімкнути/вимкнути радіо (у фоні). Помилку повертає через колбек.
pub fn set_radio(wifi: bool, on: bool, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || {
        use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let res = (|| -> windows::core::Result<Result<(), String>> {
            let _ = Radio::RequestAccessAsync()?.join();
            let kind = if wifi { RadioKind::WiFi } else { RadioKind::Bluetooth };
            for x in Radio::GetRadiosAsync()?.join()? {
                if x.Kind()? == kind {
                    let st = x.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
                    if st != RadioAccessStatus::Allowed {
                        return Ok(Err("Windows не дозволила змінити стан радіо".into()));
                    }
                    return Ok(Ok(()));
                }
            }
            Ok(Err("Адаптер не знайдено".into()))
        })();
        done(res.unwrap_or_else(|e| Err(e.message())));
    });
}

unsafe fn ssid() -> Option<String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::NetworkManagement::WiFi::*;
    unsafe {
        let mut ver = 0u32;
        let mut h = HANDLE::default();
        if WlanOpenHandle(2, None, &mut ver, &mut h) != 0 {
            return None;
        }
        let mut out = None;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut list) == 0 && !list.is_null() {
            let l = &*list;
            let items = std::slice::from_raw_parts(l.InterfaceInfo.as_ptr(), l.dwNumberOfItems as usize);
            for it in items {
                if it.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut size = 0u32;
                let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
                if WlanQueryInterface(h, &it.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == 0
                    && !data.is_null()
                {
                    let a = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let s = &a.wlanAssociationAttributes.dot11Ssid;
                    out = Some(String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned());
                    WlanFreeMemory(data);
                    break;
                }
            }
            WlanFreeMemory(list as *const std::ffi::c_void);
        }
        WlanCloseHandle(h, None);
        out
    }
}

pub fn open_settings(page: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", page]).creation_flags(0x0800_0000).spawn();
}

// ---------------------------------------------------------------- зарядна станція (Marstek)

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Station {
    /// відсоток доступного заряду (з урахуванням буфера), або SOC
    pub pct: Option<f32>,
    pub soc: Option<f32>,
    /// charging | discharging | bypass | full | idle | offline
    pub code: String,
    pub label: String,
    pub online: bool,
    pub ups: bool,
    pub offgrid_w: f32,
    pub ongrid_w: f32,
    pub temp: Option<f32>,
    pub secs_left: Option<u64>,
    pub secs_full: Option<u64>,
}

/// Стан станції з локального шлюзу marstek-local (GET /api/state, без токена). None — шлюз не відповідає.
pub fn station(url: &str) -> Option<Station> {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return None;
    }
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_millis(1500)).build();
    let v: serde_json::Value = serde_json::from_str(&agent.get(&format!("{url}/api/state")).call().ok()?.into_string().ok()?).ok()?;
    let (s, e, sy) = (&v["summary"], &v["estimate"], &v["system"]);
    let f = |x: &serde_json::Value| x.as_f64().map(|n| n as f32);
    let soc = f(&e["soc_fine"]).or(f(&s["soc"]));
    Some(Station {
        pct: f(&e["usable_pct"]).or(f(&s["usable_pct"])).or(soc),
        soc,
        code: sy["code"].as_str().unwrap_or("").to_string(),
        label: sy["label"].as_str().unwrap_or("").to_string(),
        online: v["online"].as_bool().unwrap_or(false),
        ups: s["ups_mode"].as_bool().unwrap_or(false),
        offgrid_w: f(&s["offgrid_power"]).unwrap_or(0.0),
        ongrid_w: f(&s["ongrid_power"]).unwrap_or(0.0),
        temp: f(&s["bat_temp"]),
        secs_left: e["seconds_to_empty"].as_u64().or(e["seconds_backup"].as_u64()),
        secs_full: e["seconds_to_full"].as_u64(),
    })
}

pub fn open_url(url: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url.trim()]).creation_flags(0x0800_0000).spawn();
}

// ---------------------------------------------------------------- мишка (AJ159)

#[derive(Clone, PartialEq, Debug)]
pub struct Mouse {
    pub battery: Option<u8>,
    pub online: bool,
    pub connected: bool,
    pub charging: bool,
}

/// Стан мишки, який пише програма AJ159 (%APPDATA%\AJ159Control\status.json).
/// None — програма не запущена (файл старіший за 30 с) або старої версії.
pub fn mouse() -> Option<Mouse> {
    let p = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("AJ159Control").join("status.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(v["t"].as_u64()?) > 30 {
        return None;
    }
    Some(Mouse {
        battery: v["battery"].as_u64().map(|b| b.min(100) as u8),
        online: v["online"].as_bool().unwrap_or(false),
        connected: v["connected"].as_bool().unwrap_or(false),
        charging: v["charging"].as_bool().unwrap_or(false),
    })
}

/// Шлях до програми мишки — з автозапуску (HKCU\...\Run\AJ159Control).
pub fn mouse_app() -> Option<String> {
    let v = reg_str("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "AJ159Control");
    let v = v.trim();
    let exe = if let Some(rest) = v.strip_prefix('"') { rest.split('"').next()? } else { v.split(" --").next()? };
    (!exe.is_empty()).then(|| exe.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hints_and_names() {
        assert_eq!(first_part("Steam — Йде синхронізація"), "Steam");
        assert_eq!(first_part("AJ159 APEX"), "AJ159 APEX");
        let a = TrayApp { exe: String::new(), file: "obs64.exe".into(), name: String::new(), tip: String::new(), png: Arc::new(vec![]) };
        assert!(a.hints().contains(&"obs".to_string()));
    }
    #[test]
    #[ignore]
    fn click_live() {
        eprintln!("{:?}", unsafe { uia_click(&["steam".to_string()], false) });
    }
    #[test]
    #[ignore]
    fn list_live() {
        let mut sys = sysinfo::System::new().unwrap();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let running: HashSet<String> = sys.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect();
        for a in tray_apps(&running) {
            eprintln!("{} | {} | {} | png {} | {:?}", a.name, a.file, a.tip.lines().next().unwrap_or(""), a.png.len(),
                      decode_png(&a.png).map(|i| i.size));
        }
        eprintln!("{:?}", radios().ssid);
        eprintln!("mouse {:?} app {:?}", mouse(), mouse_app());
    }
}

/// Усі процеси: (pid, ім'я exe малими літерами). Дешево — без відкриття процесів.
pub fn processes() -> Vec<(u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}
