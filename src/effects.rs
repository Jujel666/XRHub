//! Ефект прозорості (акрилове розмиття фону за вікном) і заокруглення кутів системою.
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};

pub static HWND: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetWca = unsafe extern "system" fn(*mut c_void, *mut CompositionData) -> i32;

/// Недокументована функція user32 (немає в імпорт-бібліотеці) — шукаємо під час роботи.
fn set_wca() -> Option<SetWca> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    unsafe {
        let m = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        GetProcAddress(m, c"SetWindowCompositionAttribute".as_ptr().cast()).map(|f| std::mem::transmute::<_, SetWca>(f))
    }
}

/// Кнопка вікна на панелі задач (вікно налаштувань — так, лаунчер — ні). ITaskbarList вручну, без обгорток COM.
pub fn set_taskbar(show: bool) {
    let hwnd = HWND.load(Ordering::Relaxed) as *mut c_void;
    if hwnd.is_null() {
        return;
    }
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11d0_958A_006097C9A090);
    const IID_ITASKBAR_LIST: GUID = GUID::from_u128(0x56FDF342_FD6D_11d0_958A_006097C9A090);
    type Call = unsafe extern "system" fn(*mut c_void) -> i32;
    type CallHwnd = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
    unsafe {
        let mut p: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(&CLSID_TASKBAR_LIST, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_ITASKBAR_LIST, &mut p) != 0
            || p.is_null()
        {
            return;
        }
        // vtable: QueryInterface, AddRef, Release, HrInit, AddTab, DeleteTab, ActivateTab, SetActiveAlt
        let vt = *(p as *const *const usize);
        let release: Call = std::mem::transmute(*vt.add(2));
        let init: Call = std::mem::transmute(*vt.add(3));
        let tab: CallHwnd = std::mem::transmute(*vt.add(if show { 4 } else { 5 }));
        if init(p) == 0 {
            tab(p, hwnd);
        }
        release(p);
    }
}

/// Увімкнути/вимкнути розмиття. Кути тоді заокруглює система (власні прозорі кути з розмиттям не працюють).
pub fn set_vibrancy(on: bool, dark: bool) {
    let hwnd = HWND.load(Ordering::Relaxed) as *mut c_void;
    // вимкнення, коли розмиття й не вмикалося, ламає прозорі кути — нічого не чіпаємо
    static WAS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if hwnd.is_null() || (!on && !WAS_ON.swap(false, Ordering::Relaxed)) {
        return;
    }
    if on {
        WAS_ON.store(true, Ordering::Relaxed);
    }
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
    // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4; колір підкладки AABBGGRR — ледь помітний, основний тон дає сам інтерфейс
    let mut policy = AccentPolicy {
        // вимкнення: не «0» (тоді прозорі кути стають чорними), а прозорий градієнт без розмиття
        state: if on { 4 } else { 2 },
        flags: 2,
        gradient: if on { if dark { 0x1A20_1E1E } else { 0x1AF7_F5F5 } } else { 0 },
        animation: 0,
    };
    let mut data = CompositionData { attribute: 19, data: (&mut policy as *mut AccentPolicy).cast(), size: size_of::<AccentPolicy>() };
    let corner: u32 = if on { 2 } else { 1 }; // DWMWCP_ROUND / DWMWCP_DONOTROUND
    unsafe {
        if let Some(f) = set_wca() {
            f(hwnd, &mut data);
        }
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&corner as *const u32).cast(), 4);
    }
}
