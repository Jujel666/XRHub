//! Гама, контраст і яскравість дисплея через таблиці гами відеокарти (те саме, що робить
//! «Калібрування кольорів дисплея» Windows). Пресети: «Звичайний» — повернути калібрування Windows,
//! «Свій» — власні значення. Застосовується до всіх моніторів.
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Params {
    pub gamma: f32,      // 1.0 — без змін; більше — світліші півтони
    pub contrast: f32,   // 1.0 — без змін
    pub brightness: f32, // 0.0 — без змін, діапазон ±0.25
}

impl Params {
    pub const NEUTRAL: Params = Params { gamma: 1.0, contrast: 1.0, brightness: 0.0 };
}

/// Що зараз застосовано (щоб не перезаписувати таблиці без потреби).
static APPLIED: Mutex<Option<(bool, Params)>> = Mutex::new(None);

fn ramp(p: Params) -> [[u16; 256]; 3] {
    let mut r = [[0u16; 256]; 3];
    for i in 0..256 {
        let v = i as f32 / 255.0;
        let g = v.powf(1.0 / p.gamma.clamp(0.3, 3.0));
        let out = ((g - 0.5) * p.contrast + 0.5 + p.brightness).clamp(0.0, 1.0);
        let x = (out * 65535.0).round() as u16;
        for ch in &mut r {
            ch[i] = x;
        }
    }
    r
}

fn displays() -> Vec<Vec<u16>> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP};
    let mut out = vec![];
    for i in 0.. {
        let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            break;
        }
        if d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0 {
            let n = d.DeviceName.iter().position(|&c| c == 0).unwrap_or(d.DeviceName.len());
            out.push(d.DeviceName[..=n.min(d.DeviceName.len() - 1)].to_vec());
        }
    }
    out
}

/// Записати таблицю на всі монітори. Ok(кількість), або помилка (Windows відхиляє надто сильні зміни).
fn set_all(r: &[[u16; 256]; 3]) -> Result<usize, String> {
    use windows_sys::Win32::Graphics::Gdi::{CreateDCW, DeleteDC};
    use windows_sys::Win32::UI::ColorSystem::SetDeviceGammaRamp;
    let mut ok = 0;
    let all = displays();
    for name in &all {
        unsafe {
            let dc = CreateDCW(std::ptr::null(), name.as_ptr(), std::ptr::null(), std::ptr::null());
            if dc.is_null() {
                continue;
            }
            if SetDeviceGammaRamp(dc, r.as_ptr().cast()) != 0 {
                ok += 1;
            }
            DeleteDC(dc);
        }
    }
    if ok == 0 {
        Err("Windows не прийняла таку гаму — спробуй м'якші значення".into())
    } else {
        Ok(ok)
    }
}

/// Старт програми: «Свій» — застосувати; «Звичайний» — нічого не чіпати (таблицю могли задати
/// калібрування Windows чи панель NVIDIA), лише запам'ятати стан.
pub fn init(custom: bool, p: Params) -> Result<(), String> {
    if custom {
        return apply(true, p);
    }
    *APPLIED.lock().unwrap() = Some((false, p));
    Ok(())
}

/// Застосувати пресет: custom = false → калібрування Windows, true → власні значення.
pub fn apply(custom: bool, p: Params) -> Result<(), String> {
    let mut a = APPLIED.lock().unwrap();
    match *a {
        Some((c, q)) if c == custom && (q == p || !custom) => return Ok(()), // у «Звичайному» значення не важать
        _ => {}
    }
    if custom {
        set_all(&ramp(p))?;
    } else {
        // спершу нейтральна таблиця, потім Windows сама поверне своє калібрування (якщо воно є)
        let _ = set_all(&ramp(Params::NEUTRAL));
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("schtasks")
            .args(["/run", "/tn", r"\Microsoft\Windows\WindowsColorSystem\Calibration Loader"])
            .creation_flags(0x0800_0000)
            .spawn();
    }
    *a = Some((custom, p));
    Ok(())
}

/// Прочитати поточну таблицю основного монітора (для перевірки).
#[cfg(test)]
pub fn read_primary() -> Option<[[u16; 256]; 3]> {
    use windows_sys::Win32::Graphics::Gdi::{CreateDCW, DeleteDC};
    use windows_sys::Win32::UI::ColorSystem::GetDeviceGammaRamp;
    let mut r = [[0u16; 256]; 3];
    let names = displays();
    eprintln!("displays: {:?}", names.iter().map(|n| String::from_utf16_lossy(n)).collect::<Vec<_>>());
    unsafe {
        let dc = CreateDCW(std::ptr::null(), names.first()?.as_ptr(), std::ptr::null(), std::ptr::null());
        let ok = GetDeviceGammaRamp(dc, r.as_mut_ptr().cast());
        eprintln!("dc null: {}, ok: {ok}, err: {}", dc.is_null(), std::io::Error::last_os_error());
        DeleteDC(dc);
        (ok != 0).then_some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_is_identity() {
        let r = ramp(Params::NEUTRAL);
        assert_eq!(r[0][0], 0);
        assert_eq!(r[0][255], 65535);
        assert!((r[0][128] as i32 - 128 * 257).abs() < 300);
    }
    #[test]
    #[ignore] // лише читає таблиці: cargo test -- --ignored gamma_read --nocapture
    fn gamma_read() {
        let r = read_primary().unwrap();
        eprintln!("ramp[0,32,64,128,192,255] = {:?}", [0, 32, 64, 128, 192, 255].map(|i| r[0][i]));
    }
}
