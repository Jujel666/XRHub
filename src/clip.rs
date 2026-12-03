//! Захоплення виділеного тексту в будь-якій програмі (Ctrl+C) і вставлення результату назад (Ctrl+V).
//! Попередній вміст буфера обміну відновлюється.
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_C, VK_CONTROL,
    VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn ctrl(vk: u16) {
    let seq = [key(VK_CONTROL, false), key(vk, false), key(vk, true), key(VK_CONTROL, true)];
    unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) };
}

/// Чекаємо, поки людина відпустить клавіші гарячої комбінації: інакше Ctrl+C стане Ctrl+Shift+C.
fn wait_modifiers_released() {
    let end = Instant::now() + Duration::from_millis(1500);
    let held = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
    while Instant::now() < end && [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_SPACE, VK_CONTROL].into_iter().any(held) {
        std::thread::sleep(Duration::from_millis(15));
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// (виділений текст, вікно-джерело). Буфер обміну повертається до попереднього стану.
pub fn copy_selection() -> (Option<String>, isize) {
    let hwnd = foreground();
    wait_modifiers_released();
    crate::cliphist::pause(Duration::from_millis(1500));
    let Ok(mut cb) = arboard::Clipboard::new() else { return (None, hwnd) };
    let old = cb.get_text().ok();
    let _ = cb.clear();
    ctrl(VK_C);
    let mut got = None;
    let end = Instant::now() + Duration::from_millis(600);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(30));
        if let Ok(t) = cb.get_text() {
            if !t.is_empty() {
                got = Some(t);
                break;
            }
        }
    }
    if let Some(o) = old {
        let _ = cb.set_text(o);
    }
    (got, hwnd)
}

/// Повернутись у вікно-джерело й вставити текст замість виділеного.
pub fn paste_into(hwnd: isize, text: &str) {
    let text = text.to_string();
    std::thread::spawn(move || {
        crate::cliphist::pause(Duration::from_millis(1500));
        let Ok(mut cb) = arboard::Clipboard::new() else { return };
        let old = cb.get_text().ok();
        if cb.set_text(text).is_err() {
            return;
        }
        unsafe { SetForegroundWindow(hwnd as HWND) };
        std::thread::sleep(Duration::from_millis(150));
        ctrl(VK_V);
        std::thread::sleep(Duration::from_millis(400)); // програма має встигнути прочитати буфер
        if let Some(o) = old {
            let _ = cb.set_text(o);
        }
    });
}

/// Повернутись у вікно й натиснути Ctrl+V (вміст буфера вже підготовлено).
pub fn paste_to(hwnd: isize) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        unsafe { SetForegroundWindow(hwnd as HWND) };
        std::thread::sleep(Duration::from_millis(150));
        ctrl(VK_V);
    });
}

pub fn set_clipboard(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
}
