//! Гарячі клавіші саме з ПРАВИМ Ctrl (RegisterHotKey не розрізняє лівий і правий).
//! Низькорівневий хук клавіатури: коли затиснуто правий Ctrl (а лівий — ні) і натиснуто клавішу
//! з комбінації, хаб забирає це натискання собі. Лівий Ctrl працює в програмах як завжди.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Combo {
    vk: u32,
    shift: bool,
    alt: bool,
    win: bool,
}

/// [0] — відкрити хаб, [1] — дії з текстом, [2] — буфер обміну, [3] — скріншот
pub const N: usize = 4;
static COMBOS: Mutex<[Option<Combo>; N]> = Mutex::new([None; N]);
static HELD: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static FIRE: OnceLock<fn(usize)> = OnceLock::new();

/// «Ctrl+Space», «Ctrl+Shift+E»… → комбінація для хука; None — немає Ctrl або невідома клавіша.
pub fn parse(s: &str) -> Option<Combo> {
    let (mut ctrl, mut c) = (false, Combo { vk: 0, shift: false, alt: false, win: false });
    for part in s.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "rctrl" => ctrl = true,
            "shift" => c.shift = true,
            "alt" => c.alt = true,
            "win" | "super" | "meta" | "cmd" => c.win = true,
            _ => c.vk = vk(part)?,
        }
    }
    (ctrl && c.vk != 0).then_some(c)
}

fn vk(name: &str) -> Option<u32> {
    let n = name.strip_prefix("Key").or(name.strip_prefix("Digit")).unwrap_or(name);
    if n.len() == 1 {
        let ch = n.chars().next()?.to_ascii_uppercase();
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
    }
    if let Some(f) = n.strip_prefix('F').and_then(|d| d.parse::<u32>().ok()).filter(|f| (1..=24).contains(f)) {
        return Some(VK_F1 as u32 + f - 1);
    }
    Some(match n {
        "Space" => VK_SPACE, "Enter" => VK_RETURN, "Tab" => VK_TAB, "Backspace" => VK_BACK,
        "Insert" => VK_INSERT, "Delete" => VK_DELETE, "Home" => VK_HOME, "End" => VK_END,
        "PageUp" => VK_PRIOR, "PageDown" => VK_NEXT,
        "ArrowUp" | "Up" => VK_UP, "ArrowDown" | "Down" => VK_DOWN, "ArrowLeft" | "Left" => VK_LEFT, "ArrowRight" | "Right" => VK_RIGHT,
        "Slash" => VK_OEM_2, "Backquote" => VK_OEM_3, "BracketLeft" => VK_OEM_4, "Backslash" => VK_OEM_5,
        "BracketRight" => VK_OEM_6, "Quote" => VK_OEM_7, "Semicolon" => VK_OEM_1, "Comma" => VK_OEM_COMMA,
        "Period" => VK_OEM_PERIOD, "Minus" => VK_OEM_MINUS, "Equal" => VK_OEM_PLUS,
        _ => return None,
    } as u32)
}

/// Встановити комбінації (None — дія не через хук).
pub fn set(combos: [Option<Combo>; N]) {
    *COMBOS.lock().unwrap() = combos;
}

/// Запустити хук у власному потоці (один раз). `fire(0|1)` викликається в окремому потоці.
pub fn spawn(fire: fn(usize)) {
    if FIRE.set(fire).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), std::ptr::null_mut(), 0);
        if hook.is_null() {
            return;
        }
        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        UnhookWindowsHookEx(hook);
    });
}

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

unsafe extern "system" fn proc_(code: i32, wp: usize, lp: isize) -> isize {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let injected = k.flags & LLKHF_INJECTED != 0;
        let is_down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        let combos = *COMBOS.lock().unwrap();
        for (i, c) in combos.iter().enumerate() {
            let Some(c) = c else { continue };
            if k.vkCode != c.vk || injected {
                continue;
            }
            if !is_down {
                // відпускання клавіші, натискання якої ми забрали, теж ховаємо
                if HELD[i].swap(false, Ordering::Relaxed) {
                    return 1;
                }
                continue;
            }
            let ok = down(VK_RCONTROL)
                && !down(VK_LCONTROL)
                && down(VK_SHIFT) == c.shift
                && down(VK_MENU) == c.alt
                && (down(VK_LWIN) || down(VK_RWIN)) == c.win;
            if ok {
                // автоповтор утримуваної клавіші не запускає дію вдруге
                if !HELD[i].swap(true, Ordering::Relaxed) {
                    if let Some(f) = FIRE.get().copied() {
                        std::thread::spawn(move || f(i));
                    }
                }
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses() {
        assert_eq!(parse("Ctrl+Space").unwrap().vk, VK_SPACE as u32);
        assert_eq!(parse("Ctrl+E").unwrap().vk, 'E' as u32);
        assert!(parse("Ctrl+Shift+F5").unwrap().shift);
        assert!(parse("Alt+Space").is_none());
        assert!(parse("Ctrl+Nope").is_none());
    }
}
