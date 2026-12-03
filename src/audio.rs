//! Звук і медіа: гучність і пристрій виводу за замовчуванням (Core Audio), керування відтворенням
//! (системні медіаклавіші) і назва того, що зараз грає (Windows Media Control).

#![allow(non_snake_case)]

use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Audio {
    /// 0.0–1.0
    pub volume: f32,
    pub muted: bool,
    pub default_id: String,
    pub devices: Vec<Device>,
    pub now: Option<NowPlaying>,
}

fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    unsafe {
        let dev = enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn device_id(d: &IMMDevice) -> Option<String> {
    unsafe {
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn device_name(d: &IMMDevice) -> Option<String> {
    unsafe {
        let store = d.OpenPropertyStore(STGM_READ).ok()?;
        let v = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Поточний стан звуку. None — немає пристроїв виводу.
pub fn state() -> Option<Audio> {
    let en = enumerator()?;
    let mut a = Audio::default();
    unsafe {
        if let Ok(d) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
            a.default_id = device_id(&d).unwrap_or_default();
            if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                a.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                a.muted = v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            }
        }
        let col = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(d) = col.Item(i) else { continue };
            if let (Some(id), Some(name)) = (device_id(&d), device_name(&d)) {
                a.devices.push(Device { id, name });
            }
        }
    }
    a.now = now_playing();
    Some(a)
}

pub fn set_volume(v: f32) {
    std::thread::spawn(move || unsafe {
        if let Some(e) = endpoint_volume() {
            let _ = e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
            if v > 0.0 {
                let _ = e.SetMute(false, std::ptr::null());
            }
        }
    });
}

pub fn set_mute(m: bool) {
    std::thread::spawn(move || unsafe {
        if let Some(e) = endpoint_volume() {
            let _ = e.SetMute(m, std::ptr::null());
        }
    });
}

// Недокументований, але стабільний з Windows 7 інтерфейс, через який системні «Параметри» міняють
// пристрій за замовчуванням. Потрібен лише метод SetDefaultEndpoint; решта — заглушки за порядком vtable.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, a: PCWSTR, b: *mut *mut u8) -> HRESULT;
    fn GetDeviceFormat(&self, a: PCWSTR, b: i32, c: *mut *mut u8) -> HRESULT;
    fn ResetDeviceFormat(&self, a: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, a: PCWSTR, b: *mut u8, c: *mut u8) -> HRESULT;
    fn GetProcessingPeriod(&self, a: PCWSTR, b: i32, c: *mut i64, d: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, a: PCWSTR, b: *mut i64) -> HRESULT;
    fn GetShareMode(&self, a: PCWSTR, b: *mut u8) -> HRESULT;
    fn SetShareMode(&self, a: PCWSTR, b: *mut u8) -> HRESULT;
    fn GetPropertyValue(&self, a: PCWSTR, b: *const u8, c: *mut u8) -> HRESULT;
    fn SetPropertyValue(&self, a: PCWSTR, b: *const u8, c: *mut u8) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Зробити пристрій виводом за замовчуванням (для всіх ролей). Результат — у `done`.
pub fn set_default(id: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        com();
        let r = (|| -> Result<(), String> {
            let pc: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
                .map_err(|e| format!("Не вдалося змінити пристрій: {e}"))?;
            let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
            for role in [eConsole, eMultimedia, eCommunications] {
                pc.SetDefaultEndpoint(PCWSTR(w.as_ptr()), role).ok().map_err(|e| format!("Не вдалося змінити пристрій: {e}"))?;
            }
            Ok(())
        })();
        done(r);
    });
}

#[derive(Clone, Copy)]
pub enum Media {
    PlayPause,
    Next,
    Prev,
}

/// Керування відтворенням: як медіаклавіші клавіатури (працює з будь-яким плеєром і браузером).
pub fn media(m: Media) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let vk = match m {
        Media::PlayPause => VK_MEDIA_PLAY_PAUSE,
        Media::Next => VK_MEDIA_NEXT_TRACK,
        Media::Prev => VK_MEDIA_PREV_TRACK,
    };
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Що зараз грає (будь-яка програма, що повідомляє Windows про відтворення).
fn now_playing() -> Option<NowPlaying> {
    use windows::Media::Control::*;
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.join().ok()?;
    let s = mgr.GetCurrentSession().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.is_empty() {
        return None;
    }
    let playing = s.GetPlaybackInfo().ok()
        .and_then(|i| i.PlaybackStatus().ok())
        .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    Some(NowPlaying { title, artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(), playing })
}

// ---------------------------------------------------------------- звук окремих програм
// Той самий механізм, що «Параметри → Звук → Мікшер гучності → Пристрій виводу програми»
// (недокументований IAudioPolicyConfigFactory; так робить і EarTrumpet). Windows 10 21H2+ / 11.
// Перші три методи — IInspectable, далі 19 непотрібних нам — заглушки за порядком vtable.
#[interface("ab3d4648-e242-459f-b02f-541c70306324")]
unsafe trait IAudioPolicyConfigFactory: IUnknown {
    fn i0(&self) -> HRESULT;
    fn i1(&self) -> HRESULT;
    fn i2(&self) -> HRESULT;
    fn m0(&self) -> HRESULT;
    fn m1(&self) -> HRESULT;
    fn m2(&self) -> HRESULT;
    fn m3(&self) -> HRESULT;
    fn m4(&self) -> HRESULT;
    fn m5(&self) -> HRESULT;
    fn m6(&self) -> HRESULT;
    fn m7(&self) -> HRESULT;
    fn m8(&self) -> HRESULT;
    fn m9(&self) -> HRESULT;
    fn m10(&self) -> HRESULT;
    fn m11(&self) -> HRESULT;
    fn m12(&self) -> HRESULT;
    fn m13(&self) -> HRESULT;
    fn m14(&self) -> HRESULT;
    fn m15(&self) -> HRESULT;
    fn m16(&self) -> HRESULT;
    fn m17(&self) -> HRESULT;
    fn m18(&self) -> HRESULT;
    fn SetPersistedDefaultAudioEndpoint(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut std::ffi::c_void) -> HRESULT;
    fn GetPersistedDefaultAudioEndpoint(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut *mut std::ffi::c_void) -> HRESULT;
    fn ClearAllPersistedApplicationDefaultEndpoints(&self) -> HRESULT;
}

fn policy_factory() -> Option<IAudioPolicyConfigFactory> {
    let name = windows::core::HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
    unsafe { windows::Win32::System::WinRT::RoGetActivationFactory(&name).ok() }
}

fn full_id(id: &str) -> String {
    format!(r"\\?\SWD#MMDEVAPI#{id}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}")
}

/// Вивід процесу `pid` — у пристрій (повний шлях, як повертає Windows; порожньо — як у системи).
/// Процеси без звуку Windows відхиляє з E_INVALIDARG.
fn set_app_device(f: &IAudioPolicyConfigFactory, pid: u32, full: &str) -> windows::core::Result<()> {
    let h = windows::core::HSTRING::from(full);
    unsafe {
        let raw: *mut std::ffi::c_void = std::mem::transmute_copy(&h);
        for role in [eConsole, eMultimedia] {
            f.SetPersistedDefaultAudioEndpoint(pid, eRender, role, raw).ok()?;
        }
    }
    Ok(())
}

/// Куди зараз направлено процес (повний шлях; порожньо — за замовчуванням). None — у процесу немає звуку.
fn get_app_device(f: &IAudioPolicyConfigFactory, pid: u32) -> Option<String> {
    unsafe {
        let mut out: *mut std::ffi::c_void = std::ptr::null_mut();
        f.GetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, &mut out).ok().ok()?;
        let h: windows::core::HSTRING = std::mem::transmute(out);
        Some(h.to_string())
    }
}

/// Підключені пристрої виводу (без гучності й «що грає» — для фонової перевірки).
pub fn devices() -> Vec<Device> {
    let Some(en) = enumerator() else { return vec![] };
    let mut out = vec![];
    unsafe {
        if let Ok(col) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            for i in 0..col.GetCount().unwrap_or(0) {
                let Ok(d) = col.Item(i) else { continue };
                if let (Some(id), Some(name)) = (device_id(&d), device_name(&d)) {
                    out.push(Device { id, name });
                }
            }
        }
    }
    out
}

/// Що зараз діє за правилами: (програма, куди грає) — для показу у вкладці «Звук».
pub static ROUTES: std::sync::Mutex<Vec<(String, Option<String>)>> = std::sync::Mutex::new(Vec::new());
/// Остання помилка правил (напр. непідтримувана версія Windows).
pub static ROUTE_ERR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Фонова перевірка правил раз на 3 с: підключились навушники — програма грає в них, відключились — туди,
/// куди грала до цього (як було налаштовано в Windows). Працює й коли вікно хабу сховане.
pub fn spawn_router() {
    std::thread::spawn(|| {
        com();
        let mut factory: Option<IAudioPolicyConfigFactory> = None;
        // pid → (що поставив хаб, що було до хабу) — лише процеси, які хаб направив у пристрій
        let mut applied: std::collections::HashMap<u32, (String, String)> = Default::default();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let rules: Vec<_> = crate::config::get().audio_rules.iter()
                .filter(|r| r.enabled && !r.app.trim().is_empty() && !r.device.trim().is_empty()).cloned().collect();
            if rules.is_empty() && applied.is_empty() {
                ROUTES.lock().unwrap().clear();
                continue;
            }
            if factory.is_none() {
                factory = policy_factory();
                if factory.is_none() {
                    *ROUTE_ERR.lock().unwrap() = Some("Ця версія Windows не дозволяє вибирати пристрій для окремої програми".into());
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    continue;
                }
            }
            let f = factory.as_ref().unwrap();
            let devs = devices();
            let procs = crate::shell::processes();
            // pid → пристрій за правилом (None — пристрій зараз відключений)
            let mut want: std::collections::HashMap<u32, Option<String>> = Default::default();
            let mut routes = vec![];
            for r in &rules {
                let needle = r.device.to_lowercase();
                let dev = devs.iter().find(|d| d.name.to_lowercase().contains(&needle));
                let exe = r.app.trim().to_lowercase();
                let exe = if exe.ends_with(".exe") { exe } else { format!("{exe}.exe") };
                for (pid, _) in procs.iter().filter(|(_, n)| *n == exe) {
                    want.insert(*pid, dev.map(|d| full_id(&d.id)));
                }
                routes.push((r.app.clone(), dev.map(|d| d.name.clone())));
            }
            let mut err = None;
            // направлені хабом, але пристрій відключився або правило зняли — повертаємо як було
            for (pid, (_, orig)) in applied.clone() {
                if want.get(&pid).is_some_and(|t| t.is_some()) {
                    continue;
                }
                if procs.iter().any(|(p, _)| *p == pid) {
                    let _ = set_app_device(f, pid, &orig);
                }
                applied.remove(&pid);
            }
            for (pid, target) in want {
                let Some(target) = target else { continue };
                if applied.get(&pid).is_some_and(|(t, _)| *t == target) {
                    continue;
                }
                // у процесу немає звуку (Chrome має багато службових процесів) — пропускаємо
                let Some(cur) = get_app_device(f, pid) else { continue };
                let orig = applied.get(&pid).map(|(_, o)| o.clone()).unwrap_or(cur);
                match set_app_device(f, pid, &target) {
                    Ok(()) => {
                        applied.insert(pid, (target, orig));
                    }
                    Err(e) if e.code().0 == 0x80070057u32 as i32 => {}
                    Err(e) => err = Some(format!("Не вдалося перенаправити звук: {}", e.message())),
                }
            }
            *ROUTE_ERR.lock().unwrap() = err;
            *ROUTES.lock().unwrap() = routes;
        }
    });
}

#[cfg(test)]
mod tests {
    /// Діагностика: куди направлені процеси chrome.exe (нічого не змінює).
    #[test]
    #[ignore]
    fn policy_factory_available() {
        super::com();
        let f = super::policy_factory().expect("factory");
        for (pid, _) in crate::shell::processes().into_iter().filter(|(_, n)| n == "chrome.exe") {
            if let Some(cur) = super::get_app_device(&f, pid) {
                println!("chrome {pid}: '{cur}'");
            }
        }
    }
}
