//! Історія буфера обміну: тексти й картинки, які ти копіюєш, — лише в пам'яті хабу (після виходу зникає).
//! Вміст, який програми просять не зберігати (менеджери паролів тощо), пропускається.
//! Той самий слухач передає картинку зі «Скріншот → ШІ» на розпізнавання тексту.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    /// RGBA
    pub rgba: Arc<Vec<u8>>,
}

#[derive(Clone)]
pub enum Content {
    Text(String),
    Image(Image),
}

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub content: Content,
    pub at: SystemTime,
}

static HISTORY: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static NEXT: Mutex<u64> = Mutex::new(1);
/// до цього моменту (мс від старту) зміни буфера ігноруються — хаб сам тимчасово його використовує
static PAUSED_UNTIL: AtomicI64 = AtomicI64::new(0);
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
/// чекаємо на картинку від «Ножиць» для розпізнавання: (коли почали, що з нею зробити)
static AWAIT_SHOT: Mutex<Option<(Instant, fn(Image))>> = Mutex::new(None);
const MAX_IMAGES: usize = 10;
const MAX_IMAGE_PIXELS: usize = 4096 * 4096;

fn now_ms() -> i64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// Не записувати в історію зміни буфера найближчі `d` (коли хаб сам копіює/вставляє).
pub fn pause(d: Duration) {
    PAUSED_UNTIL.store(now_ms() + d.as_millis() as i64, Ordering::Relaxed);
}

/// Наступна картинка в буфері протягом 2 хв піде в `f` (а не лише в історію).
pub fn await_shot(f: fn(Image)) {
    *AWAIT_SHOT.lock().unwrap() = Some((Instant::now(), f));
}

pub fn entries() -> Vec<Entry> {
    HISTORY.lock().unwrap().clone()
}

pub fn remove(id: u64) {
    HISTORY.lock().unwrap().retain(|e| e.id != id);
}

pub fn clear() {
    HISTORY.lock().unwrap().clear();
}

fn push(content: Content) {
    let max = crate::config::get().clip_max.clamp(5, 500);
    let mut h = HISTORY.lock().unwrap();
    // той самий текст — піднімаємо нагору
    if let Content::Text(t) = &content {
        h.retain(|e| !matches!(&e.content, Content::Text(x) if x == t));
    }
    let id = {
        let mut n = NEXT.lock().unwrap();
        *n += 1;
        *n
    };
    h.insert(0, Entry { id, content, at: SystemTime::now() });
    let mut images = 0;
    h.retain(|e| match e.content {
        Content::Image(_) => {
            images += 1;
            images <= MAX_IMAGES
        }
        _ => true,
    });
    h.truncate(max);
}

fn format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

/// Програма попросила не зберігати цей вміст в історії (паролі тощо).
fn excluded() -> bool {
    unsafe {
        if IsClipboardFormatAvailable(format("ExcludeClipboardContentFromMonitorProcessing")) != 0
            || IsClipboardFormatAvailable(format("Clipboard Viewer Ignore")) != 0
        {
            return true;
        }
        let f = format("CanIncludeInClipboardHistory");
        if IsClipboardFormatAvailable(f) != 0 {
            let h = GetClipboardData(f);
            if !h.is_null() {
                let p = GlobalLock(h) as *const u32;
                let allowed = !p.is_null() && *p != 0;
                GlobalUnlock(h);
                return !allowed;
            }
        }
    }
    false
}

const CF_UNICODETEXT: u32 = 13;

fn read_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        let mut n = 0;
        while *p.add(n) != 0 && n < 4_000_000 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        GlobalUnlock(h);
        Some(s)
    }
}

fn on_change() {
    if now_ms() < PAUSED_UNTIL.load(Ordering::Relaxed) {
        return;
    }
    let cfg = crate::config::get();
    let shot = {
        let mut a = AWAIT_SHOT.lock().unwrap();
        match *a {
            Some((t, _)) if t.elapsed() > Duration::from_secs(120) => {
                *a = None;
                None
            }
            x => x.map(|(_, f)| f),
        }
    };
    if !cfg.clip_history && shot.is_none() {
        return;
    }
    // відкрити буфер може не вийти, якщо ним саме користується інша програма
    let mut opened = false;
    for _ in 0..10 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if !opened {
        return;
    }
    let skip = excluded();
    let text = if skip { None } else { read_text() };
    unsafe { CloseClipboard() };
    if skip {
        return;
    }
    if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
        if cfg.clip_history {
            push(Content::Text(t));
        }
        return;
    }
    // картинка — через arboard (розбирає DIB/PNG у RGBA)
    let Ok(img) = arboard::Clipboard::new().and_then(|mut c| c.get_image()) else { return };
    if img.width * img.height > MAX_IMAGE_PIXELS || img.width == 0 {
        return;
    }
    let image = Image { w: img.width, h: img.height, rgba: Arc::new(img.bytes.into_owned()) };
    if let Some(f) = shot {
        *AWAIT_SHOT.lock().unwrap() = None;
        std::thread::spawn(move || f(image.clone()));
        return; // скріншот для ШІ в історію не кладемо
    }
    if cfg.clip_history {
        push(Content::Image(image));
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const WM_CLIPBOARDUPDATE: u32 = 0x031D;
    // читаємо не одразу: програма-джерело ще може тримати буфер (OLE flush / відкладений рендер),
    // і негайне читання ламало їй копіювання. Кілька змін поспіль зливаються в одну.
    if msg == WM_CLIPBOARDUPDATE {
        unsafe { SetTimer(h, 1, 300, None) };
        return 0;
    }
    if msg == WM_TIMER && wp == 1 {
        unsafe { KillTimer(h, 1) };
        on_change();
        return 0;
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Запустити слухача буфера обміну (окремий потік із прихованим вікном повідомлень).
pub fn spawn() {
    now_ms();
    std::thread::spawn(|| unsafe {
        let name: Vec<u16> = "HubClipboardListener".encode_utf16().chain([0]).collect();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(),
                                   std::ptr::null_mut(), std::ptr::null());
        if hwnd.is_null() || AddClipboardFormatListener(hwnd) == 0 {
            return;
        }
        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    });
}

/// Покласти запис у буфер обміну.
pub fn set(e: &Entry) {
    pause(Duration::from_millis(800));
    let Ok(mut cb) = arboard::Clipboard::new() else { return };
    match &e.content {
        Content::Text(t) => {
            let _ = cb.set_text(t.clone());
        }
        Content::Image(i) => {
            let _ = cb.set_image(arboard::ImageData { width: i.w, height: i.h, bytes: (*i.rgba).clone().into() });
        }
    }
}
