//! Хаб — одне вікно, що з'являється за гарячою клавішею:
//!   Ctrl+Space        лаунчер: програми, калькулятор, «?питання» до LLM, стан ПК, ігровий режим
//!   Ctrl+Shift+Space  дії з виділеним текстом (налаштовуються)
//! Іконка в треї: клік — відкрити, меню — ігровий режим, налаштування, вихід.
#![windows_subsystem = "windows"]

mod apps;
mod audio;
mod calc;
mod chat;
mod cliphist;
mod clip;
mod config;
mod ctxmenu;
mod effects;
mod gamma;
mod icon;
mod llm;
mod modules;
mod battery;
mod game;
mod rctrl;
mod remote;
mod settings;
mod shot;
mod shell;
mod sysmon;
mod theme;
mod widgets;

use eframe::egui::{self, Color32, CornerRadius, FontId, Key, Margin, Modifiers, RichText, Sense, Stroke, ViewportCommand};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyManager};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use theme::{p, semibold};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

const W: f32 = 720.0;
/// вкладки головного екрана: (значок, назва)
const TABS: [(&str, &str); 3] = [("⌂", "Головна"), ("♪", "Звук"), ("🎮", "Гра")];
const H: f32 = 600.0;
pub const SW: f32 = 860.0;
pub const SH: f32 = 600.0;

/// Запити з гарячих клавіш і трея (інші потоки) → вікно.
enum Request {
    Launcher,
    Text { text: Option<String>, hwnd: isize },
    Settings,
    /// дія з контекстного меню Провідника
    Context { verb: String, paths: Vec<std::path::PathBuf> },
    /// історія буфера обміну
    Clip,
    /// текст, розпізнаний на скріншоті (або помилка)
    Shot(Result<String, String>),
}

static CTX: OnceLock<egui::Context> = OnceLock::new();
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static MENU: Mutex<Vec<MenuId>> = Mutex::new(Vec::new());
/// id системних гарячих клавіш: хаб, дії з текстом, буфер обміну, скріншот
static IDS: [AtomicU32; rctrl::N] = [const { AtomicU32::new(0) }; rctrl::N];
/// помилка перемикання Wi-Fi/Bluetooth із фонового потоку
static RADIO_ERR: Mutex<Option<String>> = Mutex::new(None);
/// ігровий режим (глобально: його перемикає і вікно, і Telegram-бот через remote.rs)
static GAME: AtomicBool = AtomicBool::new(false);
/// тимчасово (до перезапуску хабу) гарячі клавіші працюють і з лівим Ctrl — перемикач у меню трею
pub static LEFT_CTRL_TMP: AtomicBool = AtomicBool::new(false);
/// стан змінено ззовні — оновити трей / чернетку налаштувань у наступному кадрі
static GAME_DIRTY: AtomicBool = AtomicBool::new(false);
static CFG_DIRTY: AtomicBool = AtomicBool::new(false);

pub fn game_on() -> bool {
    GAME.load(Ordering::Relaxed)
}

/// пояснення до останнього перемикання ігрового режиму (для сповіщення у вікні)
static GAME_MSG: Mutex<Option<String>> = Mutex::new(None);

/// Увімкнути/вимкнути ігровий режим вручну (вікно, трей, Telegram). Що саме робить — див. game.rs.
pub fn set_game(on: bool) {
    set_game_ex(on, false);
}

/// `auto` — перемкнуло автовизначення гри.
fn set_game_ex(on: bool, auto: bool) {
    if on == game_on() {
        return;
    }
    GAME.store(on, Ordering::Relaxed);
    *GAME_MSG.lock().unwrap() = Some(game::set(on, auto));
    GAME_DIRTY.store(true, Ordering::Relaxed);
    wake();
}

/// Налаштування змінено ззовні (дисплей із Telegram).
pub fn config_changed() {
    CFG_DIRTY.store(true, Ordering::Relaxed);
    wake();
}

pub fn post_launcher() {
    post(Request::Launcher);
}

fn wake() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

static START_CHAT: AtomicBool = AtomicBool::new(false);
static START_TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn set_chat_on_start() {
    START_CHAT.store(true, Ordering::Relaxed);
    wake();
}

fn post(r: Request) {
    *REQUEST.lock().unwrap() = Some(r);
    wake();
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Launcher,
    Text,
    Settings,
    Chat,
}

enum Item {
    Calc(String),
    App(apps::App),
    Ask(String),
    Mod(usize, ModOp),
    /// написати AI-агенту
    Chat(String),
}

#[derive(Clone, Copy)]
enum ModOp {
    Launch,
    Close,
    Kill,
    Restart,
    Action(usize),
    Folder,
}

struct Job {
    answer: Arc<Mutex<llm::Answer>>,
    stop: Arc<AtomicBool>,
    title: String,
    pasteable: bool,
}

struct Hotkeys {
    manager: GlobalHotKeyManager,
    /// (зареєстрована системна клавіша — None, якщо працює через хук правого Ctrl чи вимкнена; текст комбінації)
    keys: [(Option<HotKey>, String); rctrl::N],
    rctrl: bool,
}

/// Дія гарячої клавіші: 0 — відкрити хаб, 1 — дії з виділеним текстом, 2 — буфер обміну, 3 — скріншот.
fn fire(i: usize) {
    match i {
        0 => post(Request::Launcher),
        1 => {
            // копіювання виділеного — не в потоці подій (там чекаємо відпускання клавіш)
            std::thread::spawn(|| {
                let (text, hwnd) = clip::copy_selection();
                post(Request::Text { text, hwnd });
            });
        }
        2 => post(Request::Clip),
        _ => shot::start(|r| post(Request::Shot(r))),
    }
}

/// Як показувати комбінацію користувачу: з правим Ctrl — «Правий Ctrl+Space».
pub fn shown_hotkey(s: &str) -> String {
    if config::get().right_ctrl && rctrl::parse(s).is_some() {
        s.replacen("Ctrl", "Правий Ctrl", 1)
    } else {
        s.to_string()
    }
}

/// Зареєструвати всі комбінації: з правим Ctrl — через хук, інші — системно; порожня — дія без клавіші.
fn bind(m: &GlobalHotKeyManager, keys: &[String; rctrl::N], rc: bool) -> Result<[Option<HotKey>; rctrl::N], String> {
    let mut parsed: [Option<HotKey>; rctrl::N] = [None; rctrl::N];
    for (i, s) in keys.iter().enumerate() {
        if s.trim().is_empty() {
            continue;
        }
        let k = s.parse::<HotKey>().map_err(|_| format!("«{s}» — невідома комбінація"))?;
        if parsed.iter().flatten().any(|p| p.id() == k.id()) {
            return Err(format!("«{s}» уже призначено іншій дії"));
        }
        parsed[i] = Some(k);
    }
    let mut hooks = [None; rctrl::N];
    let mut global: [Option<HotKey>; rctrl::N] = [None; rctrl::N];
    for i in 0..rctrl::N {
        let Some(k) = parsed[i] else { continue };
        if let Some(c) = rc.then(|| rctrl::parse(&keys[i])).flatten() {
            hooks[i] = Some(c);
        } else if m.register(k).is_ok() {
            global[i] = Some(k);
        } else {
            for g in global.iter().flatten() {
                let _ = m.unregister(*g);
            }
            return Err(format!("«{}» вже використовує інша програма — обери іншу", keys[i]));
        }
    }
    rctrl::set(hooks);
    for i in 0..rctrl::N {
        IDS[i].store(parsed[i].map(|k| k.id()).unwrap_or(0), Ordering::Relaxed);
    }
    Ok(global)
}

struct Hub {
    index: Arc<Mutex<apps::Index>>,
    status: Arc<Mutex<sysmon::Status>>,
    monitor_on: Arc<AtomicBool>,
    visible: bool,
    shown_at: Instant,
    mode: Mode,
    query: String,
    pending_query: Option<String>,
    selected: usize,
    scroll_to_sel: bool,
    focus_input: bool,
    source: Option<String>,
    source_hwnd: isize,
    custom: String,
    job: Option<Job>,
    notice: Option<(String, Instant)>,
    tray: TrayIcon,
    menu_open: MenuItem,
    menu_game: CheckMenuItem,
    ids: [MenuId; 5], // відкрити, ігровий режим, налаштування, вийти, лівий Ctrl
    menu_left: CheckMenuItem,
    hk: Hotkeys,
    /// показати/сховати кнопку на панелі задач — у наступному кадрі, коли вікно вже видиме
    pending_taskbar: Option<bool>,
    /// лаунчер перетягнули — запам'ятати позицію при закритті
    dragged_to: Option<egui::Pos2>,
    dragging: bool,
    /// текстури іконок трею: файл → (розмір PNG, текстура)
    tray_tex: std::collections::HashMap<String, (usize, egui::TextureHandle)>,
    /// файли / папки з контекстного меню (порожньо — звичайні дії з виділеним текстом)
    files: Vec<std::path::PathBuf>,
    /// відкрито пунктом «Доручити AI-агенту…»: Enter у полі запускає агента
    agent_task: bool,
    /// лаунчер показує історію буфера обміну
    clip_view: bool,
    /// вікно, активне до появи хабу (сюди вставляємо з історії буфера)
    prev_hwnd: isize,
    chat: chat::Shared,
    chat_input: String,
    chat_scroll: bool,
    /// активна вкладка головного екрана
    tab: usize,
    /// мініатюри картинок з історії буфера
    clip_tex: std::collections::HashMap<u64, egui::TextureHandle>,
    // налаштування
    set: settings::State,
}

impl Hub {
    fn show(&mut self, ctx: &egui::Context, mode: Mode) {
        let cfg = config::get();
        theme::apply(ctx, &cfg); // «системна» тема могла змінитися
        effects::set_vibrancy(cfg.vibrancy, p().dark);
        if self.mode == Mode::Settings && mode != Mode::Settings {
            self.set.flush(); // перехід із налаштувань у лаунчер — нічого не губимо
        }
        self.mode = mode;
        self.selected = 0;
        self.focus_input = true;
        self.stop_job();
        if mode == Mode::Launcher {
            self.query = self.pending_query.take().unwrap_or_default();
            self.clip_view = false;
        }
        if mode == Mode::Chat {
            chat::check_queue(self.chat.clone(), wake);
            self.chat_scroll = true;
        }
        if mode == Mode::Settings {
            self.set.open();
        }
        self.custom.clear();
        self.monitor_on.store(true, Ordering::Relaxed);
        let (w, h) = if mode == Mode::Settings { (self.set.size.x, self.set.size.y) } else { (W, H) };
        // розмір змінюється лише у вікна налаштувань (за край або кут)
        ctx.send_viewport_cmd(ViewportCommand::Resizable(mode == Mode::Settings));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(if mode == Mode::Settings {
            egui::vec2(720.0, 460.0)
        } else {
            egui::vec2(W, H)
        }));
        self.pending_taskbar = Some(mode == Mode::Settings);
        // по центру монітора: лаунчер — у верхній третині, налаштування — посередині
        let ppp = ctx.pixels_per_point();
        let (sw, sh) = unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
            (GetSystemMetrics(SM_CXSCREEN) as f32 / ppp, GetSystemMetrics(SM_CYSCREEN) as f32 / ppp)
        };
        let y = if mode == Mode::Settings { (sh - h) / 2.0 } else { sh * 0.2 };
        let mut pos = egui::pos2((sw - w) / 2.0, y.max(20.0));
        if mode != Mode::Settings {
            if let Some([x, y]) = config::get().launcher_pos {
                // збережена позиція, але в межах усіх моніторів (монітор могли відключити)
                let (vx, vy, vw, vh) = unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
                                                                        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
                    (GetSystemMetrics(SM_XVIRTUALSCREEN) as f32 / ppp, GetSystemMetrics(SM_YVIRTUALSCREEN) as f32 / ppp,
                     GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32 / ppp, GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32 / ppp)
                };
                pos = egui::pos2(x.clamp(vx, (vx + vw - w).max(vx)), y.clamp(vy, (vy + vh - h).max(vy)));
            }
        }
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(w, h)));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if mode == Mode::Settings {
            egui::WindowLevel::Normal
        } else {
            egui::WindowLevel::AlwaysOnTop
        }));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.visible = true;
        self.shown_at = Instant::now();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.stop_job();
        self.dragging = false;
        if let Some(p) = self.dragged_to.take() {
            let mut c = (*config::get()).clone();
            c.launcher_pos = Some([p.x, p.y]);
            let _ = config::set(c);
            self.set.open_draft_refresh();
        }
        self.set.flush();
        self.visible = false;
        self.monitor_on.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn stop_job(&mut self) {
        if let Some(j) = self.job.take() {
            j.stop.store(true, Ordering::Relaxed);
        }
    }

    fn start_job(&mut self, title: String, system: &str, user: String, pasteable: bool) {
        self.stop_job();
        let answer = Arc::new(Mutex::new(llm::Answer::default()));
        let stop = Arc::new(AtomicBool::new(false));
        llm::ask(config::get(), system.to_string(), user, answer.clone(), stop.clone(), wake);
        self.job = Some(Job { answer, stop, title, pasteable });
    }

    fn note(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }

    fn toggle_game(&mut self) {
        set_game(!game_on());
    }

    /// Іконка трею й позначка в меню — за поточним станом ігрового режиму.
    fn sync_game(&mut self) {
        let on = game_on();
        let msg = GAME_MSG.lock().unwrap().take()
            .unwrap_or_else(|| if on { "Ігровий режим увімкнено".into() } else { "Ігровий режим вимкнено".into() });
        self.menu_game.set_checked(on);
        let n = 32;
        if let Ok(i) = tray_icon::Icon::from_rgba(icon::draw(n, if on { icon::GAME } else { icon::BLUE }), n, n) {
            let _ = self.tray.set_icon(Some(i));
        }
        self.note(msg);
    }

    /// Перереєструвати гарячі клавіші; у разі помилки старі залишаються.
    fn apply_hotkeys(&mut self, keys: &[String; rctrl::N], rc: bool) -> Result<(), String> {
        let m = &self.hk.manager;
        for k in self.hk.keys.iter().filter_map(|k| k.0) {
            let _ = m.unregister(k);
        }
        match bind(m, keys, rc) {
            Ok(g) => {
                for i in 0..rctrl::N {
                    self.hk.keys[i] = (g[i], keys[i].clone());
                }
                self.hk.rctrl = rc;
            }
            Err(e) => {
                // повертаємо попередні
                let old: [String; rctrl::N] = std::array::from_fn(|i| self.hk.keys[i].1.clone());
                if let Ok(g) = bind(m, &old, self.hk.rctrl) {
                    for i in 0..rctrl::N {
                        self.hk.keys[i].0 = g[i];
                    }
                }
                return Err(e);
            }
        }
        let (sl, st) = (shown_hotkey(&keys[0]), shown_hotkey(&keys[1]));
        self.menu_open.set_text(format!("Відкрити ({sl})"));
        let _ = self.tray.set_tooltip(Some(format!("Хаб — {sl} / {st}")));
        Ok(())
    }

    fn items(&self) -> Vec<Item> {
        let cfg = config::get();
        let q = self.query.trim();
        if let Some(rest) = q.strip_prefix('?') {
            return vec![Item::Ask(rest.trim().to_string())];
        }
        let mut v = vec![];
        if cfg.calculator {
            if let Some(x) = calc::eval(q) {
                v.push(Item::Calc(calc::format(x)));
            }
        }
        // модулі: «голос» → «Голосовий ввід: Запустити / Зупинити …»
        let ql = q.to_lowercase();
        if !ql.is_empty() {
            let running = self.status.lock().unwrap().running.clone();
            for (i, m) in cfg.modules.iter().enumerate() {
                if !m.name.to_lowercase().contains(&ql) {
                    continue;
                }
                let on = !m.process.is_empty() && running.contains(&m.process.to_lowercase());
                v.push(Item::Mod(i, if on { ModOp::Close } else { ModOp::Launch }));
                v.extend((0..m.actions.len()).map(|k| Item::Mod(i, ModOp::Action(k))));
            }
        }
        let idx = self.index.lock().unwrap();
        v.extend(apps::search(&idx, q, cfg.max_results).into_iter().map(Item::App));
        if !q.is_empty() && cfg.ask_fallback {
            v.push(Item::Ask(q.to_string()));
        }
        if !q.is_empty() && !cfg.agent_dir.is_empty() {
            v.push(Item::Chat(q.to_string()));
        }
        v
    }

    fn activate(&mut self, ctx: &egui::Context, item: Item) {
        match item {
            Item::Calc(r) => {
                clip::set_clipboard(&r);
                self.note(format!("{r} скопійовано"));
            }
            Item::App(a) => {
                apps::launch(&self.index, &a);
                self.hide(ctx);
            }
            Item::Ask(q) if !q.is_empty() => {
                let sys = config::get().ask_system.clone();
                self.start_job(q.clone(), &sys, q, false)
            }
            Item::Ask(_) => {}
            Item::Mod(i, op) => self.module_op(ctx, i, op),
            Item::Chat(q) => {
                self.show(ctx, Mode::Chat);
                self.chat_send(&q);
            }
        }
    }

    fn module_op(&mut self, ctx: &egui::Context, i: usize, op: ModOp) {
        let cfg = config::get();
        let Some(m) = cfg.modules.get(i) else { return };
        match op {
            ModOp::Launch => {
                m.launch();
                self.note(format!("{} — запуск", m.name));
            }
            ModOp::Close => {
                m.close(false);
                self.note(format!("{} — закриваю", m.name));
            }
            ModOp::Kill => {
                m.close(true);
                self.note(format!("{} — завершено", m.name));
            }
            ModOp::Restart => {
                m.close(true);
                let m2 = m.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1200));
                    m2.launch();
                });
                self.note(format!("{} — перезапуск", m.name));
            }
            ModOp::Action(k) => {
                if let Some(a) = m.actions.get(k) {
                    modules::run_action(a);
                    self.note(format!("{}: {}", m.name, a.name));
                }
            }
            ModOp::Folder => {
                if let Some(d) = m.folder() {
                    let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                    self.hide(ctx);
                }
            }
        }
    }


/// Звук: вимкнення, гучність, пристрій виводу; що грає і керування відтворенням.
    fn sound_row(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let Some(mut a) = self.status.lock().unwrap().audio.clone() else { return };
        let before = a.clone();
        let mut switch_to: Option<audio::Device> = None;
        egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let glyph = if a.muted || a.volume <= 0.001 { "🔇" } else if a.volume < 0.4 { "🔉" } else { "🔊" };
                let m = ui.add(egui::Button::new(RichText::new(glyph).size(16.0).color(pal.accent)).frame(false))
                    .on_hover_text(if a.muted { "Увімкнути звук" } else { "Вимкнути звук" })
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                m.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Вимкнути звук"));
                if m.clicked() {
                    a.muted = !a.muted;
                    audio::set_mute(a.muted);
                }
                ui.label(RichText::new("Звук").size(13.5));
                ui.add_space(6.0);
                let mut pct = (a.volume * 100.0).round();
                ui.spacing_mut().slider_width = 150.0;
                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).step_by(1.0).show_value(false)).changed() {
                    a.volume = pct / 100.0;
                    a.muted = false;
                    audio::set_volume(a.volume);
                }
                ui.label(RichText::new(format!("{pct:.0}%")).size(12.5).color(if a.muted { pal.text3 } else { pal.text2 }));
                ui.add_space(6.0);
                let cur = a.devices.iter().find(|d| d.id == a.default_id).map(|d| d.name.clone()).unwrap_or("Пристрій".into());
                let short = |s: &str| if s.chars().count() > 26 { s.chars().take(25).collect::<String>() + "…" } else { s.to_string() };
                egui::ComboBox::from_id_salt("audio_dev").width(210.0).selected_text(short(&cur)).show_ui(ui, |ui| {
                    for d in &a.devices {
                        if ui.selectable_label(d.id == a.default_id, &d.name).clicked() && d.id != a.default_id {
                            switch_to = Some(d.clone());
                        }
                    }
                }).response.on_hover_text("Пристрій виводу звуку");
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let playing = a.now.as_ref().is_some_and(|n| n.playing);
                for (g, what, m) in [("⏮", "Попередній трек", audio::Media::Prev),
                                     (if playing { "⏸" } else { "▶" }, "Пауза / відтворення", audio::Media::PlayPause),
                                     ("⏭", "Наступний трек", audio::Media::Next)] {
                    let b = ui.add(egui::Button::new(RichText::new(g).size(15.0)).frame(false).min_size(egui::vec2(28.0, 24.0)))
                        .on_hover_text(what).on_hover_cursor(egui::CursorIcon::PointingHand);
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, what));
                    if b.clicked() {
                        audio::media(m);
                        if let (audio::Media::PlayPause, Some(n)) = (m, a.now.as_mut()) {
                            n.playing = !n.playing;
                        }
                    }
                }
                ui.add_space(8.0);
                match &a.now {
                    Some(n) => {
                        let t = if n.artist.is_empty() { n.title.clone() } else { format!("{} — {}", n.artist, n.title) };
                        ui.add(egui::Label::new(RichText::new(t).size(12.5).color(pal.text2)).truncate());
                    }
                    None => {
                        ui.label(RichText::new("Нічого не грає").size(12.5).color(pal.text3));
                    }
                }
            });
        });
        if let Some(d) = switch_to {
            a.default_id = d.id.clone();
            let name = d.name.clone();
            audio::set_default(d.id, move |r| {
                *RADIO_ERR.lock().unwrap() = Some(match r {
                    Ok(()) => format!("Звук: {name}"),
                    Err(e) => e,
                });
                wake();
            });
        }
        if a != before {
            self.status.lock().unwrap().audio = Some(a); // одразу, справжній стан прийде з опитуванням
        }
    }

    /// Плитки програм-модулів із меню дій.
    fn modules_row(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pal = p();
        let cfg = config::get();
        let running = self.status.lock().unwrap().running.clone();
        let mut op: Option<(usize, ModOp)> = None;
        let mut open_settings = false;
        ui.label(RichText::new("Програми").font(semibold(13.0)).color(pal.text2));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for (i, m) in cfg.modules.iter().enumerate() {
                let known = !m.process.is_empty();
                let on = known && running.contains(&m.process.to_lowercase());
                let quick = known && m.click_toggle;
                let resp = egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin { left: 8, right: 12, top: 6, bottom: 6 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let g = m.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        let r = widgets::badge(ui, &g, name_color(&m.name), 24.0).rect;
                        if known {
                            let c = r.right_bottom() + egui::vec2(-2.0, -2.0);
                            ui.painter().circle_filled(c, 5.0, pal.window);
                            ui.painter().circle_filled(c, 3.5, if on { pal.green } else { pal.text3 });
                        }
                        ui.label(RichText::new(&m.name).size(13.5));
                        if !quick {
                            ui.label(RichText::new("⌄").size(12.0).color(pal.text3));
                        }
                    });
                }).response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &m.name));
                let resp = if quick {
                    if resp.clicked() {
                        op = Some((i, if on { ModOp::Close } else { ModOp::Launch }));
                    }
                    resp.on_hover_text(format!("{} — клік: {}; правий клік — меню",
                                               if on { "запущено" } else { "не запущено" }, if on { "закрити" } else { "запустити" }))
                } else {
                    resp
                };
                if resp.hovered() {
                    ui.painter().rect_filled(resp.rect, CornerRadius::same(12), pal.hover);
                }
                let popup = if quick { egui::Popup::context_menu(&resp) } else { egui::Popup::menu(&resp) };
                popup.show(|ui| {
                    ui.set_min_width(200.0);
                    ui.label(RichText::new(&m.name).font(semibold(13.0)));
                    if known {
                        ui.label(RichText::new(if on { "запущено" } else { "не запущено" }).size(11.5)
                            .color(if on { pal.green } else { pal.text3 }));
                    }
                    ui.separator();
                    if (!on || !known) && ui.button("▶  Запустити").clicked() {
                        op = Some((i, ModOp::Launch));
                    }
                    if on {
                        if ui.button("↻  Перезапустити").clicked() {
                            op = Some((i, ModOp::Restart));
                        }
                        if ui.button("✕  Закрити").clicked() {
                            op = Some((i, ModOp::Close));
                        }
                        if ui.button(RichText::new("⏻  Завершити примусово").color(pal.red)).clicked() {
                            op = Some((i, ModOp::Kill));
                        }
                    }
                    if !m.actions.is_empty() {
                        ui.separator();
                        for (k, a) in m.actions.iter().enumerate() {
                            if ui.button(format!("✦  {}", a.name)).clicked() {
                                op = Some((i, ModOp::Action(k)));
                            }
                        }
                    }
                    ui.separator();
                    if m.folder().is_some() && ui.button("📁  Відкрити папку").clicked() {
                        op = Some((i, ModOp::Folder));
                    }
                    if ui.button("⚙  Налаштувати…").clicked() {
                        open_settings = true;
                    }
                });
            }
            let add = egui::Frame::new().stroke(Stroke::new(1.0, pal.sep)).corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
                ui.label(RichText::new("+  Додати програму").size(13.0).color(pal.text2));
            }).response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Додати програму"));
            if add.clicked() {
                open_settings = true;
            }
        });
        if let Some((i, o)) = op {
            self.module_op(&ctx, i, o);
        }
        if open_settings {
            self.set.goto("modules");
            self.show(&ctx, Mode::Settings);
        }
    }

    fn tray_texture(&mut self, ctx: &egui::Context, a: &shell::TrayApp) -> Option<egui::TextureHandle> {
        if let Some((n, t)) = self.tray_tex.get(&a.file) {
            if *n == a.png.len() {
                return Some(t.clone());
            }
        }
        let img = shell::decode_png(&a.png)?;
        let t = ctx.load_texture(format!("tray-{}", a.file), img, egui::TextureOptions::LINEAR);
        self.tray_tex.insert(a.file.clone(), (a.png.len(), t.clone()));
        Some(t)
    }

    /// Іконка програми з трею: клік — як по іконці в треї, правий клік — її меню.
    fn tray_icon(&mut self, ui: &mut egui::Ui, a: &shell::TrayApp, size: f32, label: bool) -> bool {
        let ctx = ui.ctx().clone();
        let pal = p();
        let tex = self.tray_texture(&ctx, a);
        let w = if label { 76.0 } else { size + 12.0 };
        let h = if label { size + 30.0 } else { size + 12.0 };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &a.name));
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(8), pal.hover);
        }
        let icon = egui::Rect::from_center_size(
            if label { egui::pos2(rect.center().x, rect.top() + 6.0 + size / 2.0) } else { rect.center() },
            egui::vec2(size, size));
        match tex {
            Some(t) => {
                ui.painter().image(t.id(), icon, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let g = a.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                ui.painter().rect_filled(icon, CornerRadius::same(4), name_color(&a.name));
                ui.painter().text(icon.center(), egui::Align2::CENTER_CENTER, g, semibold(size * 0.6), Color32::WHITE);
            }
        }
        if label {
            let mut name = a.name.clone();
            if name.chars().count() > 11 {
                name = name.chars().take(10).collect::<String>() + "…";
            }
            ui.painter().text(egui::pos2(rect.center().x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, name,
                              FontId::proportional(11.0), pal.text2);
        }
        let tip = if a.tip.is_empty() { a.name.clone() } else { a.tip.clone() };
        let resp = resp.on_hover_text(format!("{tip}\nКлік — відкрити · правий клік — меню програми"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let right = resp.secondary_clicked();
        if resp.clicked() || right {
            shell::click(a, right);
            self.hide(&ctx);
            return true;
        }
        false
    }

    /// Варіант «Рядок»: іконки трею завжди на виду.
    fn tray_row(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let apps = self.status.lock().unwrap().tray.clone();
        ui.label(RichText::new("Трей").font(semibold(13.0)).color(pal.text2));
        ui.add_space(6.0);
        egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                if apps.is_empty() {
                    ui.label(RichText::new("  Завантажую…").size(12.5).color(pal.text3));
                }
                for a in &apps {
                    if self.tray_icon(ui, a, 20.0, false) {
                        break;
                    }
                }
            });
        });
    }


    /// Меню з усіма іконками трею під кнопкою `resp`.
    fn tray_popup(&mut self, resp: &egui::Response, apps: &[shell::TrayApp]) {
        let pal = p();
        egui::Popup::menu(resp).show(|ui| {
            ui.label(RichText::new("Іконки трею").font(semibold(13.0)));
            ui.label(RichText::new("Клік — відкрити, правий клік — меню програми").size(11.5).color(pal.text3));
            ui.add_space(4.0);
            egui::Grid::new("tray-grid").spacing(egui::vec2(2.0, 2.0)).show(ui, |ui| {
                for (i, a) in apps.iter().enumerate() {
                    if self.tray_icon(ui, a, 24.0, true) {
                        break;
                    }
                    if i % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        });
    }


    /// Клік — увімкнути/вимкнути радіо, правий клік — його параметри Windows.
    fn radio_click(&mut self, ui: &egui::Ui, resp: &egui::Response, wifi: bool, on: bool) {
        if resp.clicked() {
            // одразу показуємо новий стан, справжній прийде з наступним опитуванням
            {
                let mut s = self.status.lock().unwrap();
                if wifi { s.radios.wifi = Some(!on); s.radios.ssid = None; } else { s.radios.bt = Some(!on); }
            }
            shell::set_radio(wifi, !on, |res| {
                if let Err(e) = res {
                    *RADIO_ERR.lock().unwrap() = Some(e);
                    wake();
                }
            });
        }
        if resp.secondary_clicked() {
            shell::open_settings(if wifi { "ms-settings:network-wifi" } else { "ms-settings:bluetooth" });
            let ctx = ui.ctx().clone();
            self.hide(&ctx);
        }
    }

    /// Пункт контекстного меню Провідника.
    fn context_action(&mut self, ctx: &egui::Context, verb: &str, paths: Vec<std::path::PathBuf>) {
        match verb {
            "module" => {
                let mut c = (*config::get()).clone();
                for p in &paths {
                    c.modules.push(modules::from_path(&p.display().to_string()));
                }
                let n = paths.len();
                let _ = config::set(c);
                self.set.goto("modules");
                self.show(ctx, Mode::Settings);
                self.note(format!("Додано до програм: {n}"));
            }
            "copy" => {
                clip::set_clipboard(&ctxmenu::describe(&paths));
                self.show(ctx, Mode::Launcher);
                self.note(format!("Скопійовано для чату ШІ: {}", ctxmenu::title(&paths)));
            }
            _ => {
                self.source = Some(ctxmenu::describe(&paths));
                self.source_hwnd = 0;
                self.files = paths;
                self.agent_task = verb == "agent";
                self.custom.clear();
                self.show(ctx, Mode::Text);
                if verb == "summary" {
                    let src = self.source.clone().unwrap_or_default();
                    self.start_job("Підсумок".into(), "Коротко підсумуй українською, що в цих файлах / папці: призначення, \
головне, на що звернути увагу. Списком, без вступу.", llm::wrap_text(&src), false);
                }
                if self.agent_task {
                    self.focus_input = true;
                }
            }
        }
    }

    fn handle_external(&mut self, ctx: &egui::Context) {
        if GAME_DIRTY.swap(false, Ordering::Relaxed) {
            self.sync_game();
        }
        if CFG_DIRTY.swap(false, Ordering::Relaxed) {
            self.set.refresh_display(); // інакше відкрите вікно налаштувань затре зміну старою чернеткою
        }
        if let Some(r) = REQUEST.lock().unwrap().take() {
            match r {
                Request::Launcher => {
                    if self.visible && self.mode == Mode::Launcher && !self.clip_view {
                        self.hide(ctx); // та сама клавіша вдруге — сховати
                    } else {
                        if !self.visible {
                            self.prev_hwnd = clip::foreground();
                        }
                        self.show(ctx, Mode::Launcher);
                    }
                }
                Request::Clip => {
                    if self.visible && self.clip_view {
                        self.hide(ctx);
                    } else {
                        if !self.visible {
                            self.prev_hwnd = clip::foreground();
                        }
                        self.show(ctx, Mode::Launcher);
                        self.clip_view = true;
                    }
                }
                Request::Shot(Ok(text)) => {
                    self.source = Some(text);
                    self.source_hwnd = 0;
                    self.files.clear();
                    self.agent_task = false;
                    self.show(ctx, Mode::Text);
                }
                Request::Shot(Err(e)) => {
                    self.show(ctx, Mode::Launcher);
                    self.note(e);
                }
                Request::Settings => self.show(ctx, Mode::Settings),
                Request::Text { text, hwnd } => {
                    self.source = text.filter(|t| !t.trim().is_empty());
                    self.source_hwnd = hwnd;
                    self.files.clear();
                    self.agent_task = false;
                    self.show(ctx, Mode::Text);
                }
                Request::Context { verb, paths } => self.context_action(ctx, &verb, paths),
            }
        }
        let ids: Vec<MenuId> = std::mem::take(&mut *MENU.lock().unwrap());
        for id in ids {
            if id == self.ids[0] {
                self.show(ctx, Mode::Launcher);
            } else if id == self.ids[1] {
                self.toggle_game();
            } else if id == self.ids[2] {
                self.show(ctx, Mode::Settings);
            } else if id == self.ids[3] {
                self.set.flush();
                std::process::exit(0);
            } else if id == self.ids[4] {
                let left = !LEFT_CTRL_TMP.load(Ordering::Relaxed);
                LEFT_CTRL_TMP.store(left, Ordering::Relaxed);
                let cfg = config::get();
                let keys = cfg.hotkeys();
                let msg = match self.apply_hotkeys(&keys, cfg.right_ctrl && !left) {
                    Ok(()) if left => "Гарячі клавіші працюють і з лівим Ctrl (до перезапуску хабу)".to_string(),
                    Ok(()) => "Гарячі клавіші — знову лише правий Ctrl".to_string(),
                    Err(e) => {
                        LEFT_CTRL_TMP.store(!left, Ordering::Relaxed);
                        format!("Не вдалося: {e}")
                    }
                };
                self.menu_left.set_checked(LEFT_CTRL_TMP.load(Ordering::Relaxed));
                self.note(msg.clone());
                let _ = self.tray.set_tooltip(Some(format!("Хаб · {msg}")));
            }
        }
    }

    // ------------------------------------------------------------------ лаунчер
    fn search_bar(&mut self, ui: &mut egui::Ui, hint: &str) -> egui::Response {
        let pal = p();
        ui.horizontal(|ui| {
            ui.set_min_height(38.0);
            ui.add_space(14.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
            magnifier(ui.painter(), rect.center(), pal.text2);
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut self.query)
                .hint_text(RichText::new(hint).color(pal.text3))
                .font(FontId::proportional(16.0))
                .frame(egui::Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(ui.available_width() - 16.0))
        }).inner
    }

    fn launcher(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pal = p();
        let items = self.items();
        let n = items.len();
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) && n > 0 {
            self.selected = (self.selected + 1) % n;
            self.scroll_to_sel = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) && n > 0 {
            self.selected = (self.selected + n - 1) % n;
            self.scroll_to_sel = true;
        }
        self.selected = self.selected.min(n.saturating_sub(1));

        if self.clip_view {
            self.clip_list(ui);
            return;
        }
        let r = self.search_bar(ui, "Пошук програм, 2+2 або ?питання");
        if self.focus_input {
            r.request_focus();
            self.focus_input = false;
        }
        if r.changed() {
            self.selected = 0;
            self.stop_job();
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        hsep(ui);

        let body_h = ui.available_height() - 38.0;
        let mut pick = None;
        egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_height(body_h - 16.0);
            ui.set_width(ui.available_width());
            if self.job.is_some() {
                self.answer_view(ui);
                return;
            }
            if self.query.trim().is_empty() {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.home(ui));
                return;
            }
            let mut clicked = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, it) in items.iter().enumerate() {
                    let (glyph, color, text, hint) = match it {
                        Item::Calc(r) => ("=".to_string(), pal.orange, r.clone(), "Копіювати"),
                        Item::App(a) => (a.name.chars().next().unwrap_or('?').to_uppercase().to_string(),
                                         name_color(&a.name), a.name.clone(), "Програма"),
                        Item::Ask(q) => ("✦".to_string(), Color32::from_rgb(0xBF, 0x5A, 0xF2),
                                         if q.is_empty() { "Запитати ШІ…".into() } else { format!("Запитати ШІ: {q}") }, "ШІ"),
                        Item::Chat(q) => ("💬".to_string(), Color32::from_rgb(0x30, 0xB0, 0xC7),
                                          format!("Написати агенту: {q}"), "Агент"),
                        Item::Mod(i, op) => {
                            let cfg = config::get();
                            let m = &cfg.modules[*i];
                            let what = match op {
                                ModOp::Launch => "Запустити".to_string(),
                                ModOp::Close => "Закрити".to_string(),
                                ModOp::Action(k) => m.actions.get(*k).map(|a| a.name.clone()).unwrap_or_default(),
                                _ => String::new(),
                            };
                            (m.name.chars().next().unwrap_or('?').to_uppercase().to_string(), name_color(&m.name),
                             format!("{}: {what}", m.name), "Дія")
                        }
                    };
                    let sel = i == self.selected;
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 40.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, sel, &text));
                    if sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.accent);
                        if self.scroll_to_sel {
                            resp.scroll_to_me(None);
                        }
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.hover);
                    }
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(8.0, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)));
                    widgets::badge(&mut row, &glyph, color, 26.0);
                    row.add_space(6.0);
                    let tc = if sel { Color32::WHITE } else { pal.text };
                    row.add(egui::Label::new(RichText::new(text).size(15.0).color(tc)).truncate());
                    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(hint).size(12.0)
                            .color(if sel { Color32::from_white_alpha(200) } else { pal.text3 }));
                    });
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.selected = i;
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                if items.is_empty() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new("Нічого не знайдено").color(pal.text2)));
                }
            });
            self.scroll_to_sel = false;
            pick = clicked.or((enter && n > 0).then_some(self.selected));
        });
        if let Some(i) = pick {
            if let Some(item) = items.into_iter().nth(i) {
                self.activate(&ctx, item);
            }
        }
        self.footer(ui, if self.job.is_some() {
            &[("Esc", "Назад")]
        } else if self.query.trim().is_empty() {
            &[]
        } else {
            &[("↑↓", "Вибір"), ("⏎", "Відкрити"), ("Esc", "Закрити")]
        });
    }

    /// Порожній запит: вкладки «Головна», «Звук», «Гра».
    fn home(&mut self, ui: &mut egui::Ui) {
        // Ctrl+Tab / Ctrl+Shift+Tab — наступна / попередня вкладка
        let n = TABS.len();
        if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Tab)) {
            self.tab = (self.tab + 1) % n;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)) {
            self.tab = (self.tab + n - 1) % n;
        }
        self.tab = self.tab.min(n - 1);
        self.tab_bar(ui);
        ui.add_space(10.0);
        match self.tab {
            0 => self.tab_main(ui),
            1 => self.tab_sound(ui),
            _ => self.tab_game(ui),
        }
        if !self.index.lock().unwrap().ready {
            ui.add_space(6.0);
            ui.label(RichText::new("Індексую програми…").size(12.0).color(p().text3));
        }
    }

    /// Смуга вкладок: значок + назва, активна — з підкресленням кольору акценту.
    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(w, 30.0), Sense::hover());
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, pal.sep));
        let tw = w / TABS.len() as f32;
        for (i, (glyph, name)) in TABS.iter().enumerate() {
            let r = egui::Rect::from_min_size(egui::pos2(bar.left() + tw * i as f32, bar.top()), egui::vec2(tw, bar.height()));
            let resp = ui.interact(r, ui.make_persistent_id(("hub-tab", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, self.tab == i, *name));
            let sel = self.tab == i;
            if resp.hovered() && !sel {
                ui.painter().rect_filled(r.shrink2(egui::vec2(4.0, 3.0)), CornerRadius::same(7), pal.hover);
            }
            let color = if sel { pal.accent } else if resp.hovered() { pal.text } else { pal.text2 };
            let font = if sel { semibold(13.5) } else { FontId::proportional(13.5) };
            let g = ui.painter().layout_no_wrap(glyph.to_string(), FontId::proportional(14.0), color);
            let t = ui.painter().layout_no_wrap(name.to_string(), font, color);
            let total = g.size().x + 6.0 + t.size().x;
            let x0 = r.center().x - total / 2.0;
            let cy = r.center().y - 2.0;
            ui.painter().galley(egui::pos2(x0, cy - g.size().y / 2.0), g.clone(), color);
            ui.painter().galley(egui::pos2(x0 + g.size().x + 6.0, cy - t.size().y / 2.0), t, color);
            if sel {
                let u = egui::Rect::from_center_size(egui::pos2(r.center().x, bar.bottom() - 1.5), egui::vec2(total + 12.0, 3.0));
                ui.painter().rect_filled(u, CornerRadius::same(2), pal.accent);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tab = i;
            }
        }
    }

    /// «Головна»: як раніше, але звук — на окремій вкладці.
    fn tab_main(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pal = p();
        let cfg = config::get();
        let s = self.status.lock().unwrap().clone();
        let gap = 8.0;
        if cfg.show_status {
            let tile_w = (ui.available_width() - 3.0 * gap) / 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let ram = if s.ram_total_gb > 0.0 { s.ram_used_gb / s.ram_total_gb } else { 0.0 };
                ring_tile(ui, tile_w, "Процесор", s.cpu / 100.0, format!("{:.0}%", s.cpu), String::new(),
                          Color32::from_rgb(0x0A, 0x84, 0xFF));
                ring_tile(ui, tile_w, "Пам'ять", ram, format!("{:.0}%", ram * 100.0),
                          format!("{:.1} з {:.0} ГБ", s.ram_used_gb, s.ram_total_gb), Color32::from_rgb(0x30, 0xD1, 0x58));
                match &s.gpu {
                    Some(g) => {
                        ring_tile(ui, tile_w, "Відеокарта", g.util as f32 / 100.0, format!("{}%", g.util),
                                  format!("{}°C · {}", g.temp, g.name), Color32::from_rgb(0xFF, 0x9F, 0x0A));
                        let v = if g.vram_total_gb > 0.0 { g.vram_used_gb / g.vram_total_gb } else { 0.0 };
                        ring_tile(ui, tile_w, "Відеопам'ять", v, format!("{:.0}%", v * 100.0),
                                  format!("{:.1} з {:.0} ГБ", g.vram_used_gb, g.vram_total_gb), Color32::from_rgb(0xBF, 0x5A, 0xF2));
                    }
                    None => ring_tile(ui, tile_w, "Відеокарта", 0.0, "—".into(), "NVIDIA не знайдено".into(), pal.text3),
                }
            });
            ui.add_space(gap);
        }

        // квадратні кнопки в один ряд
        #[derive(Clone, Copy)]
        enum T { Wifi(bool), Bt(bool), Game, Tray, Clip, Shot, Chat, Settings }
        let mut tiles = vec![];
        if cfg.quick_radios {
            if let Some(on) = s.radios.wifi { tiles.push(T::Wifi(on)); }
            if let Some(on) = s.radios.bt { tiles.push(T::Bt(on)); }
        }
        tiles.push(T::Game);
        if cfg.tray_style == "button" { tiles.push(T::Tray); }
        tiles.push(T::Clip);
        tiles.push(T::Shot);
        if !cfg.agent_dir.is_empty() { tiles.push(T::Chat); }
        tiles.push(T::Settings);
        let n = tiles.len() as f32;
        let tw = (ui.available_width() - gap * (n - 1.0)) / n;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for t in tiles {
                match t {
                    T::Wifi(on) => {
                        let tip = s.radios.ssid.clone().filter(|_| on).map(|x| format!("Мережа: {x}\n")).unwrap_or_default();
                        let r = square_tile(ui, tw, TileIcon::Paint(paint_wifi), if on { "Wi-Fi" } else { "Wi-Fi вимк." }, on)
                            .on_hover_text(format!("{tip}Клік — увімкнути/вимкнути\nПравий клік — параметри мережі"));
                        self.radio_click(ui, &r, true, on);
                    }
                    T::Bt(on) => {
                        let r = square_tile(ui, tw, TileIcon::Paint(paint_bt), if on { "Bluetooth" } else { "Bluetooth вимк." }, on)
                            .on_hover_text("Клік — увімкнути/вимкнути\nПравий клік — параметри Bluetooth");
                        self.radio_click(ui, &r, false, on);
                    }
                    T::Game => {
                        if square_tile(ui, tw, TileIcon::Glyph("🎮"), "Гра", game_on())
                            .on_hover_text("Ігровий режим · налаштування на вкладці «Гра»").clicked() {
                            self.toggle_game();
                        }
                    }
                    T::Tray => {
                        let r = square_tile(ui, tw, TileIcon::Glyph("▦"), &format!("Трей · {}", s.tray.len()), false);
                        self.tray_popup(&r, &s.tray);
                    }
                    T::Clip => {
                        if square_tile(ui, tw, TileIcon::Glyph("📋"), "Буфер", false)
                            .on_hover_text(format!("Історія скопійованого · {}", shown_hotkey(&cfg.hotkey_clip))).clicked() {
                            self.clip_view = true;
                            self.query.clear();
                            self.focus_input = true;
                        }
                    }
                    T::Shot => {
                        if square_tile(ui, tw, TileIcon::Glyph("✂"), "Скрін → ШІ", false)
                            .on_hover_text(format!("Виділи область екрана — хаб розпізнає текст · {}", shown_hotkey(&cfg.hotkey_shot))).clicked() {
                            self.hide(&ctx);
                            shot::start(|r| post(Request::Shot(r)));
                        }
                    }
                    T::Chat => {
                        if square_tile(ui, tw, TileIcon::Glyph("💬"), "Агент", false).on_hover_text("Чат з AI-агентом").clicked() {
                            self.show(&ctx, Mode::Chat);
                        }
                    }
                    T::Settings => {
                        if square_tile(ui, tw, TileIcon::Glyph("⚙"), "Параметри", false).on_hover_text("Налаштування хабу").clicked() {
                            self.show(&ctx, Mode::Settings);
                        }
                    }
                }
            }
        });
        if let Some(e) = RADIO_ERR.lock().unwrap().take() {
            self.note(e);
        }
        ui.add_space(gap + 2.0);
        self.gamma_slider(ui);
        if cfg.quick_audio {
            ui.add_space(4.0);
            self.volume_slider(ui);
        }
        ui.add_space(gap + 2.0);
        self.modules_row(ui);
        if cfg.tray_style == "row" {
            ui.add_space(gap);
            self.tray_row(ui);
        }
    }

    /// Повзунок гами: ☀ ——●—— 1.50 (правий клік по значку — звичайне калібрування Windows).
    fn gamma_slider(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let mut cfg = (*config::get()).clone();
        let before = cfg.clone();
        let mut save = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let sun = ui.add(egui::Button::new(RichText::new("☀").size(16.0).color(Color32::from_rgb(0xFF, 0xD6, 0x0A))).frame(false))
                .on_hover_text(if cfg.display_custom { "Гама дисплея\nКлік — повернути звичайне калібрування Windows" } else { "Гама дисплея: звичайна" })
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if sun.clicked() && cfg.display_custom {
                cfg.display_custom = false;
                save = true;
            }
            let value = if cfg.display_custom { format!("Гама {:.2}", cfg.gamma) } else { "Гама: звичайна".into() };
            ui.spacing_mut().slider_width = ui.available_width() - 130.0;
            let r = ui.add(egui::Slider::new(&mut cfg.gamma, 0.5..=2.0).step_by(0.01).show_value(false));
            if r.changed() {
                cfg.display_custom = true;
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                save = true;
            }
            ui.label(RichText::new(value).size(12.5).color(pal.text2));
        });
        if cfg != before || save {
            if let Err(e) = gamma::apply(cfg.display_custom, cfg.gamma_params()) {
                self.note(e);
            }
            if save {
                let _ = config::set(cfg);
            } else {
                config::set_in_memory(cfg);
            }
        }
    }

    /// Повзунок гучності: 🔊 ——●—— 50% · пристрій (клік по пристрою — вкладка «Звук»).
    fn volume_slider(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let Some(mut a) = self.status.lock().unwrap().audio.clone() else { return };
        let before = a.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let glyph = if a.muted || a.volume <= 0.001 { "🔇" } else if a.volume < 0.4 { "🔉" } else { "🔊" };
            let m = ui.add(egui::Button::new(RichText::new(glyph).size(15.0).color(pal.accent)).frame(false))
                .on_hover_text(if a.muted { "Увімкнути звук" } else { "Вимкнути звук" })
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if m.clicked() {
                a.muted = !a.muted;
                audio::set_mute(a.muted);
            }
            let mut pct = (a.volume * 100.0).round();
            ui.spacing_mut().slider_width = ui.available_width() - 130.0;
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).step_by(1.0).show_value(false)).changed() {
                a.volume = pct / 100.0;
                a.muted = false;
                audio::set_volume(a.volume);
            }
            let dev = a.devices.iter().find(|d| d.id == a.default_id).map(|d| d.name.clone()).unwrap_or_default();
            let dev = dev.split(" (").next().unwrap_or("").to_string();
            let txt = if dev.is_empty() { format!("{pct:.0}%") } else { format!("{pct:.0}% · {dev}") };
            let l = ui.add(egui::Label::new(RichText::new(txt).size(12.5).color(if a.muted { pal.text3 } else { pal.text2 }))
                .truncate().sense(Sense::click()))
                .on_hover_text("Пристрій виводу — клік відкриває вкладку «Звук»")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if l.clicked() {
                self.tab = 1;
            }
        });
        if a != before {
            self.status.lock().unwrap().audio = Some(a);
        }
    }

    /// «Звук»: гучність, пристрій, медіа і правила для окремих програм.
    fn tab_sound(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let mut cfg = (*config::get()).clone();
        self.sound_row(ui);
        if self.status.lock().unwrap().audio.is_none() {
            ui.label(RichText::new("Пристроїв виводу звуку не знайдено").size(12.5).color(pal.text3));
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Звук програм").font(semibold(13.5)));
        ui.label(RichText::new("Програма грає в пристрій, коли він підключений; коли відключений — туди, куди грала раніше (як налаштовано у Windows).")
            .size(12.0).color(pal.text2));
        ui.add_space(6.0);
        let devices: Vec<String> = self.status.lock().unwrap().audio.as_ref()
            .map(|a| a.devices.iter().map(|d| d.name.clone()).collect()).unwrap_or_default();
        let routes = audio::ROUTES.lock().unwrap().clone();
        let mut del = None;
        let mut changed = false;
        for (i, r) in cfg.audio_rules.iter_mut().enumerate() {
            egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    changed |= widgets::toggle(ui, &mut r.enabled).changed();
                    ui.add_space(4.0);
                    changed |= ui.add(egui::TextEdit::singleline(&mut r.app).desired_width(110.0).hint_text("chrome.exe")).changed();
                    ui.label(RichText::new("→").color(pal.text2));
                    changed |= ui.add(egui::TextEdit::singleline(&mut r.device).desired_width(140.0).hint_text("назва пристрою")).changed();
                    egui::ComboBox::from_id_salt(("rule_dev", i)).width(24.0).selected_text("").show_ui(ui, |ui| {
                        for d in &devices {
                            if ui.selectable_label(false, d).clicked() {
                                r.device = d.clone();
                                changed = true;
                            }
                        }
                    }).response.on_hover_text("Вибрати з підключених");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x = ui.add(egui::Button::new(RichText::new("✕").color(pal.text2)).frame(false)).on_hover_text("Прибрати правило");
                        if x.clicked() {
                            del = Some(i);
                        }
                        let live = routes.iter().find(|(a, _)| a == &r.app).and_then(|(_, d)| d.clone());
                        let (t, c) = match (r.enabled, live) {
                            (false, _) => ("вимкнено".to_string(), pal.text3),
                            (true, Some(_)) => ("грає в пристрій".to_string(), pal.green),
                            (true, None) => ("пристрій відключено — грає як налаштовано у Windows".to_string(), pal.text3),
                        };
                        ui.label(RichText::new(t).size(12.0).color(c));
                    });
                });
            });
            ui.add_space(6.0);
        }
        if let Some(i) = del {
            cfg.audio_rules.remove(i);
            changed = true;
        }
        ui.horizontal(|ui| {
            if ui.button("+ Правило").clicked() {
                cfg.audio_rules.push(config::AudioRule { enabled: true, ..Default::default() });
                changed = true;
            }
            if !cfg.audio_rules.iter().any(|r| r.app.to_lowercase().starts_with("chrome")) && ui.button("+ Chrome → AirPods").clicked() {
                cfg.audio_rules.push(config::AudioRule { enabled: true, app: "chrome.exe".into(), device: "AirPods".into() });
                changed = true;
            }
        });
        if let Some(e) = audio::ROUTE_ERR.lock().unwrap().clone() {
            ui.add_space(4.0);
            ui.label(RichText::new(e).size(12.0).color(pal.red));
        }
        ui.add_space(4.0);
        ui.label(RichText::new("Достатньо частини назви (напр. «AirPods»). Якщо звук не перейшов одразу — постав відтворення на паузу й продовж.")
            .size(11.5).color(pal.text3));
        if changed {
            let _ = config::set(cfg);
        }
    }

    /// «Гра»: ігровий режим і що він робить.
    fn tab_game(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let mut cfg = (*config::get()).clone();
        let mut changed = false;
        egui::Frame::new().fill(if game_on() { pal.accent } else { pal.group }).corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let tc = if game_on() { Color32::WHITE } else { pal.text };
                ui.label(RichText::new("🎮").size(26.0).color(tc));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(if game_on() { "Ігровий режим увімкнено" } else { "Ігровий режим вимкнено" })
                        .font(semibold(16.0)).color(tc));
                    let sub = match (game_on(), game::is_auto(), game::CURRENT.lock().unwrap().clone()) {
                        (true, true, g) => format!("Увімкнувся сам{} — вимкнеться після закриття гри", g.map(|g| format!(": {g}")).unwrap_or_default()),
                        (true, false, Some(g)) => format!("Гра: {g} — пріоритет «Високий»"),
                        (true, false, None) => "Відкрий гру — хаб підніме їй пріоритет".into(),
                        (false, _, _) => "Звільняє ресурси й віддає їх грі. Вимкнення повертає все як було.".into(),
                    };
                    ui.label(RichText::new(sub).size(12.5).color(if game_on() { Color32::from_white_alpha(220) } else { pal.text2 }));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = game_on();
                    if widgets::toggle(ui, &mut on).changed() {
                        self.toggle_game();
                    }
                });
            });
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Що робить").font(semibold(13.5)));
        ui.add_space(4.0);
        let mut opt = |ui: &mut egui::Ui, v: &mut bool, title: &str, sub: &str| {
            ui.horizontal(|ui| {
                changed |= widgets::toggle(ui, v).changed();
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(title).size(13.5));
                    ui.label(RichText::new(sub).size(11.5).color(pal.text2));
                });
            });
            ui.add_space(4.0);
        };
        egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            opt(ui, &mut cfg.game_auto, "Вмикати автоматично",
                "Коли запущено гру на весь екран (не браузер і не відео); вимикається, коли гру закрито");
            opt(ui, &mut cfg.game_boost, "Пріоритет гри «Високий»",
                "Процесор віддає грі перевагу над фоновими програмами");
            opt(ui, &mut cfg.game_win_mode, "Ігровий режим Windows, без фонового запису",
                "Вмикає Game Mode і вимикає Game DVR (запис останніх хвилин гри)");
            opt(ui, &mut cfg.game_quiet_hub, "Хаб — найнижчий пріоритет",
                "Хаб не забирає ресурси, поки ти граєш");
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Звільнити відеопам'ять і закрити програми").font(semibold(13.5)));
        ui.add_space(4.0);
        egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cmds = if cfg.game_on.is_empty() { "немає".to_string() } else { cfg.game_on.join("; ") };
            ui.label(RichText::new(format!("Команди при ввімкненні: {cmds}")).size(12.5).color(pal.text2));
            if !cfg.game_off.is_empty() {
                ui.label(RichText::new(format!("При вимкненні: {}", cfg.game_off.join("; "))).size(12.5).color(pal.text2));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Закрити програми:").size(12.5));
                let mut list = cfg.game_close.join(", ");
                if ui.add(egui::TextEdit::singleline(&mut list).desired_width(ui.available_width())
                    .hint_text("напр. steamwebhelper.exe, onedrive.exe")).changed() {
                    cfg.game_close = list.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    changed = true;
                }
            });
            ui.label(RichText::new("Закриваються м'яко, як кнопкою «Закрити». Команди змінюються в Налаштуваннях → Стан ПК.")
                .size(11.5).color(pal.text3));
        });
        if changed {
            let _ = config::set(cfg);
        }
    }

    /// Історія буфера обміну: пошук, Enter — вставити у попереднє вікно, Del — прибрати.
    fn clip_list(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pal = p();
        let cfg = config::get();
        let q = self.query.trim().to_lowercase();
        let list: Vec<cliphist::Entry> = cliphist::entries().into_iter().filter(|e| match &e.content {
            cliphist::Content::Text(t) => q.is_empty() || t.to_lowercase().contains(&q),
            cliphist::Content::Image(_) => q.is_empty(),
        }).collect();
        let n = list.len();
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) && n > 0 {
            self.selected = (self.selected + 1) % n;
            self.scroll_to_sel = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) && n > 0 {
            self.selected = (self.selected + n - 1) % n;
            self.scroll_to_sel = true;
        }
        self.selected = self.selected.min(n.saturating_sub(1));
        let r = self.search_bar(ui, "Пошук у скопійованому…");
        if self.focus_input {
            r.request_focus();
            self.focus_input = false;
        }
        if r.changed() {
            self.selected = 0;
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let del = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
        hsep(ui);
        let body_h = ui.available_height() - 38.0;
        let mut pick = None;
        egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_height(body_h - 16.0);
            ui.set_width(ui.available_width());
            if !cfg.clip_history {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("Історію буфера вимкнено в налаштуваннях").color(pal.text2)));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, e) in list.iter().enumerate() {
                    let sel = i == self.selected;
                    let w = ui.available_width();
                    let h = if matches!(e.content, cliphist::Content::Image(_)) { 64.0 } else { 40.0 };
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
                    if sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.accent);
                        if self.scroll_to_sel {
                            resp.scroll_to_me(None);
                        }
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), pal.hover);
                    }
                    let tc = if sel { Color32::WHITE } else { pal.text };
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(10.0, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)));
                    let label = match &e.content {
                        cliphist::Content::Text(t) => {
                            let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
                            row.add(egui::Label::new(RichText::new(&one).size(14.0).color(tc)).truncate());
                            one
                        }
                        cliphist::Content::Image(img) => {
                            let tex = self.clip_tex.entry(e.id).or_insert_with(|| ctx.load_texture(format!("clip-{}", e.id),
                                egui::ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.rgba), egui::TextureOptions::LINEAR)).clone();
                            let th = 52.0;
                            let tw = (img.w as f32 / img.h as f32 * th).min(220.0);
                            row.add(egui::Image::new(&tex).fit_to_exact_size(egui::vec2(tw, th)).corner_radius(4));
                            row.add_space(8.0);
                            row.label(RichText::new(format!("Картинка {}×{}", img.w, img.h)).size(13.0).color(tc));
                            "картинка".into()
                        }
                    };
                    let secs = e.at.elapsed().map(|d| d.as_secs()).unwrap_or(0);
                    let age = match secs {
                        0..=59 => "щойно".to_string(),
                        60..=3599 => format!("{} хв", secs / 60),
                        _ => format!("{} год", secs / 3600),
                    };
                    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(age).size(11.5).color(if sel { Color32::from_white_alpha(200) } else { pal.text3 }));
                    });
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, sel, &label));
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.selected = i;
                    }
                    if resp.clicked() {
                        pick = Some(i);
                    }
                }
                if list.is_empty() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new(if q.is_empty() {
                        "Поки нічого не скопійовано"
                    } else {
                        "Нічого не знайдено"
                    }).color(pal.text2)));
                }
            });
            self.scroll_to_sel = false;
        });
        if enter && n > 0 {
            pick = Some(self.selected);
        }
        if del {
            if let Some(e) = list.get(self.selected) {
                cliphist::remove(e.id);
            }
        }
        let alive: std::collections::HashSet<u64> = cliphist::entries().iter().map(|e| e.id).collect();
        self.clip_tex.retain(|id, _| alive.contains(id));
        if let Some(e) = pick.and_then(|i| list.get(i)) {
            cliphist::set(e);
            let target = self.prev_hwnd;
            self.hide(&ctx);
            if target != 0 {
                clip::paste_to(target);
            }
        }
        self.footer(ui, &[("⏎", "Вставити"), ("Del", "Прибрати"), ("Esc", "Закрити")]);
    }

    fn chat_send(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let dir = config::get().agent_dir.clone();
        if let Err(e) = chat::send(self.chat.clone(), &dir, text, wake) {
            self.chat.lock().unwrap().msgs.push((chat::Who::Info, e));
        } else if self.chat.lock().unwrap().queue_running == Some(false) {
            self.chat.lock().unwrap().msgs.push((chat::Who::Info,
                "Повідомлення чекає в черзі — агент отримає його, коли ти запустиш його кнопкою вище.".into()));
        }
        self.chat_scroll = true;
    }

    /// Розмова з AI-агентом через його чергу.
    fn chat_view(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let (msgs, waiting, running) = {
            let c = self.chat.lock().unwrap();
            (c.msgs.clone(), c.waiting.clone(), c.queue_running)
        };
        ui.horizontal(|ui| {
            ui.set_min_height(48.0);
            ui.add_space(18.0);
            ui.label(RichText::new("💬").size(18.0));
            ui.label(RichText::new("Чат з агентом").font(semibold(17.0)));
            ui.add_space(8.0);
            match running {
                Some(true) => chip(ui, pal.green, "черга агента працює"),
                Some(false) => chip(ui, pal.orange, "агент не слухає чергу"),
                None => chip(ui, pal.text3, "перевіряю агента…"),
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(14.0);
                if ui.button("Нова розмова").on_hover_text("Агент забуває попередні повідомлення").clicked() {
                    let dir = config::get().agent_dir.clone();
                    let mut c = self.chat.lock().unwrap();
                    c.msgs.clear();
                    c.waiting = None;
                    drop(c);
                    let _ = chat::send(self.chat.clone(), &dir, "/new", wake);
                }
            });
        });
        hsep(ui);
        let body_h = ui.available_height() - 38.0 - 52.0;
        egui::Frame::new().inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
            ui.set_height(body_h - 16.0);
            ui.set_width(ui.available_width());
            if running == Some(false) {
                egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Агент зараз не приймає повідомлення з хабу. Запустити його в режимі черги \
(agent.py --inbox)? Він працюватиме у фоні й використовуватиме модель у LM Studio.").size(12.5).color(pal.text2));
                    ui.add_space(6.0);
                    if ui.button("Запустити агента").clicked() {
                        match chat::start_queue(&config::get().agent_dir) {
                            Ok(()) => {
                                let mut c = self.chat.lock().unwrap();
                                c.queue_running = Some(true);
                                c.msgs.push((chat::Who::Info, "Агента запущено. Перша відповідь може йти довше — він завантажує модель.".into()));
                            }
                            Err(e) => self.chat.lock().unwrap().msgs.push((chat::Who::Info, e)),
                        }
                    }
                });
                ui.add_space(8.0);
            }
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if msgs.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new("Напиши агенту завдання або питання.\nВін має доступ до своїх інструментів (файли, браузер тощо) — як у Telegram-боті.")
                        .color(pal.text2)));
                }
                for (who, text) in &msgs {
                    let me = *who == chat::Who::Me;
                    let (fill, tc) = match who {
                        chat::Who::Me => (pal.accent, Color32::WHITE),
                        chat::Who::Agent => (pal.group, pal.text),
                        chat::Who::Info => (Color32::TRANSPARENT, pal.text3),
                    };
                    let layout = if me { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                    ui.with_layout(layout, |ui| {
                        let max = ui.available_width() * 0.82;
                        let r = egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                            ui.set_max_width(max);
                            ui.add(egui::Label::new(RichText::new(text).size(13.5).color(tc)).wrap());
                        }).response;
                        if *who == chat::Who::Agent {
                            r.interact(Sense::click()).context_menu(|ui| {
                                if ui.button("Копіювати").clicked() {
                                    clip::set_clipboard(text);
                                    ui.close();
                                }
                            });
                        }
                    });
                }
                if let Some((_, t)) = &waiting {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0));
                        ui.label(RichText::new(format!("Агент думає… {} с", t.elapsed().as_secs())).size(12.5).color(pal.text3));
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            });
        });
        hsep(ui);
        let mut send = false;
        ui.horizontal(|ui| {
            ui.set_min_height(50.0);
            ui.add_space(14.0);
            let r = ui.add(egui::TextEdit::singleline(&mut self.chat_input)
                .hint_text(RichText::new(if waiting.is_some() { "Чекаю відповідь…" } else { "Повідомлення агенту…" }).color(pal.text3))
                .font(FontId::proportional(15.0))
                .desired_width(ui.available_width() - 110.0));
            if self.focus_input {
                r.request_focus();
                self.focus_input = false;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                send = true;
                r.request_focus();
            }
            if ui.add_enabled(waiting.is_none(), egui::Button::new("Надіслати")).clicked() {
                send = true;
            }
        });
        if send && waiting.is_none() {
            let t = std::mem::take(&mut self.chat_input);
            self.chat_send(&t);
        }
        self.footer(ui, &[("⏎", "Надіслати"), ("Esc", "Закрити")]);
    }

    fn footer(&self, ui: &mut egui::Ui, hints: &[(&str, &str)]) {
        let pal = p();
        let rect = ui.available_rect_before_wrap();
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, pal.sep));
        egui::Frame::new().inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                ui.painter().image(self.set.logo(ui.ctx()).id(), r,
                                   egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                ui.label(RichText::new("Хаб").size(12.5).color(pal.text2));
                if !config::get().station_url.trim().is_empty() {
                    self.station_chip(ui);
                }
                if config::get().mouse_battery {
                    self.mouse_chip(ui);
                }
                if let Some((msg, t)) = &self.notice {
                    if t.elapsed() < Duration::from_secs(2) {
                        ui.label(RichText::new(format!("· {msg}")).size(12.5).color(pal.accent));
                        ui.ctx().request_repaint_after(Duration::from_millis(300));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if hints.is_empty() {
                        // головний екран: стан ШІ, агента й голосового вводу
                        let s = self.status.lock().unwrap().clone();
                        let mut parts: Vec<(String, Color32)> = vec![];
                        parts.push(match (&s.llm, s.llm_checked) {
                            (_, false) => ("ШІ: перевіряю…".into(), pal.text3),
                            (Some(m), true) => (format!("ШІ: {m}"), pal.green),
                            (None, true) => ("ШІ: не завантажено".into(), pal.text3),
                        });
                        if let Some(m) = &s.agent_mode {
                            parts.push((format!("Агент: {m}"), if m == "OFF" { pal.text3 } else { pal.green }));
                        }
                        if let Some(v) = s.voice_input {
                            parts.push((if v { "Голос: працює" } else { "Голос: вимк." }.into(), if v { pal.green } else { pal.text3 }));
                        }
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (i, (t, c)) in parts.iter().rev().enumerate() {
                            if i > 0 {
                                ui.label(RichText::new("·").size(12.0).color(pal.text3));
                            }
                            ui.label(RichText::new(t).size(12.0).color(*c));
                        }
                        return;
                    }
                    let rev: Vec<_> = hints.iter().rev().cloned().collect();
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for (k, what) in rev {
                        ui.label(RichText::new(what).size(12.0).color(pal.text2));
                        widgets::keycap(ui, k);
                        ui.add_space(8.0);
                    }
                });
            });
        });
    }

    /// Заряд зарядної станції (шлюз marstek-local). Клік відкриває її веб-панель.
    fn station_chip(&self, ui: &mut egui::Ui) {
        let pal = p();
        let b = battery::get();
        let age = b.station.as_ref().map(|(_, t)| t.elapsed());
        let st = b.station.clone().filter(|(_, t)| t.elapsed() < battery::KEEP).map(|(s, _)| s);
        let dur = |s: u64| if s >= 3600 { format!("{} год {:02} хв", s / 3600, s % 3600 / 60) } else { format!("{} хв", s / 60) };
        let (text, color, level, tip) = match &st {
            None => ("—".to_string(), pal.text3, None, b.station_note.clone().unwrap_or_else(||
                     format!("Шлюз станції ({}) не відповідає — мабуть, не запущений", config::get().station_url))),
            Some(s) if !s.online => ("—".to_string(), pal.text3, s.pct, "Станція не на зв'язку зі шлюзом".to_string()),
            Some(s) => {
                let pct = s.pct.unwrap_or(0.0);
                let (color, mark) = match s.code.as_str() {
                    "charging" => (pal.green, " ⚡"),
                    "full" => (pal.green, ""),
                    "discharging" => (if pct <= 20.0 { pal.red } else { pal.orange }, " ↓"),
                    _ => (if pct <= 20.0 { pal.red } else { pal.text2 }, ""),
                };
                let mut tip = format!("Станція: {}", if s.label.is_empty() { &s.code } else { &s.label });
                if s.code == "discharging" && s.ups {
                    tip += " — світла немає";
                } else if s.code == "bypass" {
                    tip += " — світло є, батарея в резерві";
                }
                tip += &format!("\nЗаряд: {:.0}% доступного", pct);
                if let Some(soc) = s.soc {
                    tip += &format!(" (SOC {:.0}%)", soc);
                }
                if let Some(t) = s.temp {
                    tip += &format!(" · {t:.0} °C");
                }
                tip += &format!("\nBackup-вихід: {:.0} W · мережа: {:.0} W", s.offgrid_w, s.ongrid_w);
                if s.code == "discharging" {
                    if let Some(l) = s.secs_left {
                        tip += &format!("\nВистачить ≈ {}", dur(l));
                    }
                }
                if let Some(f) = s.secs_full.filter(|_| s.code == "charging") {
                    tip += &format!("\nДо повного ≈ {}", dur(f));
                }
                (format!("{:.0}%{mark}", pct), color, s.pct, tip)
            }
        };
        let (color, tip) = stale(age, color, tip, &pal);
        ui.add_space(6.0);
        let resp = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 16.0), Sense::hover());
            paint_battery(ui.painter(), r.center(), color, level);
            ui.label(RichText::new(text).size(12.5).color(color));
        }).response.interact(Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Заряд станції"));
        if resp.on_hover_text(format!("{tip}\nКлік — відкрити панель станції")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            shell::open_url(&config::get().station_url);
        }
    }

    /// Заряд мишки з програми AJ159 — те саме значення, що в її треї. Клік відкриває програму.
    fn mouse_chip(&self, ui: &mut egui::Ui) {
        let pal = p();
        let b = battery::get();
        let age = b.mouse.as_ref().map(|(_, t)| t.elapsed());
        let m = b.mouse.clone().filter(|(_, t)| t.elapsed() < battery::KEEP).map(|(m, _)| m);
        let old_app = {
            let s = self.status.lock().unwrap();
            // стара .NET-версія AJ159Control заряд хабу не передає
            s.running.contains("aj159control.exe") && !s.running.contains("aj159-control.exe")
        };
        let (text, color, tip) = match &m {
            Some(m) if m.online => {
                let b = m.battery.unwrap_or(0);
                let c = if m.charging { pal.green } else if b <= 15 { pal.red } else if b <= 30 { pal.orange } else { pal.text2 };
                (format!("{}%{}", m.battery.map(|b| b.to_string()).unwrap_or("…".into()), if m.charging { " ⚡" } else { "" }), c,
                 format!("Заряд мишки: {}%{}", b, if m.charging { " — заряджається" } else { "" }))
            }
            Some(m) if m.connected => ("спить".into(), pal.text3, "Мишка спить — поворушіть нею".into()),
            Some(_) => ("—".into(), pal.text3, "Мишка не підключена".into()),
            None if old_app => ("—".into(), pal.text3,
                "Запущена стара версія AJ159Control — вона не передає заряд хабу.\nЗакрий її й запусти aj159-control.exe".into()),
            None => ("—".into(), pal.text3, b.mouse_note.clone()
                .unwrap_or_else(|| "Програма мишки (aj159-control) не запущена або давно не оновлювала заряд".into())),
        };
        let (color, tip) = stale(age, color, tip, &pal);
        ui.add_space(6.0);
        let resp = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), Sense::hover());
            paint_mouse(ui.painter(), r.center(), color, m.as_ref().and_then(|m| m.online.then_some(m.battery).flatten()));
            ui.label(RichText::new(text).size(12.5).color(color));
        }).response.interact(Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Заряд мишки"));
        if resp.on_hover_text(format!("{tip}\nКлік — відкрити програму мишки")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if let Some(exe) = shell::mouse_app() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
    }

    // ------------------------------------------------------------------ дії з текстом
    fn text_actions(&mut self, ui: &mut egui::Ui) {
        let pal = p();
        let cfg = config::get();
        egui::Frame::new().inner_margin(Margin { left: 18, right: 18, top: 16, bottom: 8 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(H - 16.0 - 8.0 - 38.0);
            ui.horizontal(|ui| {
                if self.files.is_empty() {
                    widgets::badge(ui, "✎", pal.orange, 26.0);
                    ui.label(RichText::new("Дії з текстом").font(semibold(17.0)));
                } else {
                    widgets::badge(ui, if self.agent_task { "✦" } else { "▤" }, if self.agent_task { pal.green } else { pal.accent }, 26.0);
                    ui.add(egui::Label::new(RichText::new(ctxmenu::title(&self.files)).font(semibold(17.0))).truncate())
                        .on_hover_text(self.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
                }
            });
            ui.add_space(8.0);
            let Some(src) = self.source.clone() else {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Нічого не виділено").font(semibold(18.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Виділи текст у будь-якій програмі й натисни {}.", shown_hotkey(&cfg.hotkey_text)))
                        .color(pal.text2));
                });
                return;
            };
            let preview: String = src.chars().take(400).collect();
            widgets::group(ui, |ui| {
                ui.add_space(8.0);
                egui::ScrollArea::vertical().id_salt("src").max_height(56.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(if src.chars().count() > 400 { format!("{preview}…") } else { preview })
                        .color(pal.text2).size(13.0));
                });
                ui.add_space(8.0);
            });
            ui.add_space(10.0);
            let typing = ui.memory(|m| m.focused().is_some());
            let mut run: Option<usize> = None;
            let files_mode = !self.files.is_empty();
            let mut to_agent = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                if files_mode {
                    let b = ui.add(egui::Button::new(RichText::new("✦  Доручити агенту").size(13.5).color(pal.green))
                        .corner_radius(CornerRadius::same(14)).min_size(egui::vec2(0.0, 28.0)));
                    if b.on_hover_text("Напиши завдання в полі нижче — AI-агент виконає його з цими файлами у вікні консолі").clicked() {
                        to_agent = true;
                    }
                }
                for (i, a) in cfg.actions.iter().enumerate() {
                    let label = if i < 9 { format!("{}  {}", i + 1, a.name) } else { a.name.clone() };
                    let resp = ui.add(egui::Button::new(RichText::new(label).size(13.5))
                        .corner_radius(CornerRadius::same(14)).min_size(egui::vec2(0.0, 28.0)));
                    if resp.on_hover_text(&a.prompt).clicked() {
                        run = Some(i);
                    }
                }
            });
            if !typing && self.job.is_none() {
                const KEYS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
                for (i, k) in KEYS.iter().enumerate().take(cfg.actions.len()) {
                    if ui.input(|inp| inp.key_pressed(*k)) {
                        run = Some(i);
                    }
                }
            }
            ui.add_space(8.0);
            let hint = if self.agent_task {
                "Що зробити агенту з цими файлами? — Enter"
            } else if files_mode {
                "Питання про ці файли, напр. «що тут можна покращити?» — Enter"
            } else {
                "Своя інструкція, напр. «зроби список» — Enter"
            };
            let r = ui.add(egui::TextEdit::singleline(&mut self.custom)
                .hint_text(RichText::new(hint).color(pal.text3))
                .margin(Margin::symmetric(10, 6))
                .desired_width(f32::INFINITY));
            if self.focus_input {
                r.request_focus();
                self.focus_input = false;
            }
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.custom.trim().is_empty();
            if to_agent || (entered && self.agent_task) {
                if self.custom.trim().is_empty() {
                    self.agent_task = true;
                    self.focus_input = true;
                    self.note("Напиши завдання для агента в полі нижче");
                } else {
                    match ctxmenu::run_agent(&cfg.agent_dir, &self.custom, &self.files) {
                        Ok(()) => {
                            self.custom.clear();
                            let ctx = ui.ctx().clone();
                            self.hide(&ctx);
                        }
                        Err(e) => self.note(e),
                    }
                }
            } else if entered && files_mode {
                self.start_job(self.custom.trim().to_string(), &cfg.ask_system.clone(),
                               format!("{}\n\n{}", self.custom.trim(), llm::wrap_text(&src)), false);
            } else if entered {
                let instr = format!("{}. Поверни лише результат, без пояснень.", self.custom.trim());
                self.start_job(self.custom.trim().to_string(), &instr, llm::wrap_text(&src), true);
            }
            if let Some(i) = run {
                let a = cfg.actions[i].clone();
                // для файлів нема куди вставляти — лише показати й скопіювати
                self.start_job(a.name, &a.prompt, llm::wrap_text(&src), a.paste && !files_mode);
            }
            ui.add_space(10.0);
            if self.job.is_some() {
                self.answer_view(ui);
            }
        });
        let pasteable = self.job.as_ref().is_some_and(|j| j.pasteable);
        self.footer(ui, if pasteable {
            &[("⏎", "Вставити"), ("Esc", "Закрити")]
        } else {
            &[("1–9", "Дія"), ("Esc", "Закрити")]
        });
    }

    fn answer_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pal = p();
        let Some(job) = &self.job else { return };
        let (text, done, error, model) = {
            let a = job.answer.lock().unwrap();
            (a.text.clone(), a.done, a.error.clone(), a.model.clone())
        };
        let pasteable = job.pasteable && self.mode == Mode::Text;
        let title = job.title.clone();
        let mut paste = false;
        let mut copy = false;
        widgets::group(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("✦").color(Color32::from_rgb(0xBF, 0x5A, 0xF2)));
                ui.add(egui::Label::new(RichText::new(&title).font(semibold(14.0))).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !done {
                        ui.add(egui::Spinner::new().size(12.0).color(pal.text2));
                    }
                    ui.label(RichText::new(model.clone()).size(12.0).color(pal.text3));
                });
            });
            ui.add_space(6.0);
            let max_h = (ui.available_height() - 50.0).max(60.0);
            egui::ScrollArea::vertical().id_salt("answer").max_height(max_h).stick_to_bottom(!done).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(e) = &error {
                    ui.label(RichText::new(e).color(pal.red));
                } else if text.is_empty() {
                    ui.label(RichText::new("Думаю…").color(pal.text3));
                } else {
                    ui.add(egui::Label::new(RichText::new(&text).size(14.5)).selectable(true));
                }
            });
            ui.add_space(8.0);
            if done && error.is_none() && !text.is_empty() {
                ui.horizontal(|ui| {
                    if pasteable && widgets::primary(ui, "Вставити замість виділеного").clicked() {
                        paste = true;
                    }
                    if ui.button("Копіювати").clicked() {
                        copy = true;
                    }
                });
                ui.add_space(8.0);
            }
        });
        if done && error.is_none() && !text.is_empty() {
            // Enter: у текстових діях — вставити (поле своєї інструкції тоді не в фокусі)
            if pasteable && ui.input(|i| i.key_pressed(Key::Enter)) && !ui.memory(|m| m.focused().is_some()) {
                paste = true;
            }
            if paste {
                let hwnd = self.source_hwnd;
                self.hide(&ctx);
                clip::paste_into(hwnd, text.trim());
            } else if copy {
                clip::set_clipboard(text.trim());
                self.note("Скопійовано");
            }
        }
    }
}

// ---------------------------------------------------------------------- дрібні елементи
/// Давнє значення заряду (понад хвилину без оновлень) — сірим і з часом останнього оновлення.
fn stale(age: Option<Duration>, color: Color32, tip: String, pal: &theme::Palette) -> (Color32, String) {
    match age {
        Some(a) if a >= battery::FRESH && a < battery::KEEP =>
            (pal.text3, format!("{tip}\nОстаннє оновлення {} хв тому — джерело зараз не відповідає", a.as_secs() / 60)),
        _ => (color, tip),
    }
}

fn hsep(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p().sep));
    ui.add_space(1.0);
}

fn magnifier(painter: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    painter.circle_stroke(c + egui::vec2(-2.0, -2.0), 6.5, s);
    painter.line_segment([c + egui::vec2(2.8, 2.8), c + egui::vec2(8.0, 8.0)], Stroke::new(2.4, color));
}

/// Стабільний колір плитки програми за її назвою.
fn name_color(name: &str) -> Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let pal = [0x0A84FF, 0x5E5CE6, 0xBF5AF2, 0xFF375F, 0xFF9F0A, 0x30D158, 0x64D2FF, 0xAC8E68];
    let c = pal[(h as usize) % pal.len()];
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Кільце-індикатор (як «Активність» в Apple Watch).
fn ring(painter: &egui::Painter, c: egui::Pos2, r: f32, frac: f32, color: Color32, width: f32) {
    let track = color.gamma_multiply(0.18);
    painter.circle_stroke(c, r, Stroke::new(width, track));
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.001 {
        return;
    }
    let n = (64.0 * frac).ceil().max(2.0) as usize;
    let a0 = -std::f32::consts::FRAC_PI_2;
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + std::f32::consts::TAU * frac * i as f32 / n as f32;
            c + egui::vec2(a.cos(), a.sin()) * r
        })
        .collect();
    let (first, last) = (pts[0], *pts.last().unwrap());
    painter.add(egui::Shape::line(pts, Stroke::new(width, color)));
    painter.circle_filled(first, width / 2.0, color);
    painter.circle_filled(last, width / 2.0, color);
}

fn ring_tile(ui: &mut egui::Ui, w: f32, title: &str, frac: f32, value: String, sub: String, color: Color32) {
    let pal = p();
    let color = if frac > 0.9 { pal.red } else { color };
    egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(8, 7)).show(ui, |ui| {
        ui.set_width(w - 16.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), Sense::hover());
            ring(ui.painter(), rect.center(), 16.5, frac, color, 4.5);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, value, semibold(11.5), pal.text);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(3.0);
                ui.add(egui::Label::new(RichText::new(title).font(semibold(12.5))).truncate());
                ui.add(egui::Label::new(RichText::new(if sub.is_empty() { " ".into() } else { sub }).size(11.0).color(pal.text2)).truncate());
            });
        });
    });
}

fn chip(ui: &mut egui::Ui, dot: Color32, text: &str) {
    let pal = p();
    egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, dot);
            ui.label(RichText::new(text).size(12.5).color(pal.text));
        });
    });
}




fn paint_wifi(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let base = c + egui::vec2(0.0, 6.0);
    for r in [5.0f32, 9.5, 14.0] {
        let pts: Vec<egui::Pos2> = (0..=12).map(|i| {
            let a = std::f32::consts::PI * (1.25 + 0.5 * i as f32 / 12.0);
            base + egui::vec2(a.cos() * r, a.sin() * r)
        }).collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.8, col)));
    }
    p.circle_filled(base, 1.8, col);
}

fn paint_bt(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let v = |x: f32, y: f32| c + egui::vec2(x, y);
    p.add(egui::Shape::line(vec![v(-4.5, -4.0), v(4.0, 3.5), v(0.0, 7.5), v(0.0, -7.5), v(4.0, -3.5), v(-4.5, 4.0)], Stroke::new(1.7, col)));
}

/// Батарея (горизонтальна) із заповненням за рівнем заряду.
fn paint_battery(p: &egui::Painter, c: egui::Pos2, col: Color32, level: Option<f32>) {
    let body = egui::Rect::from_center_size(c - egui::vec2(1.0, 0.0), egui::vec2(15.0, 9.0));
    p.rect_stroke(body, CornerRadius::same(2), Stroke::new(1.3, col), egui::StrokeKind::Inside);
    let cap = egui::Rect::from_min_max(egui::pos2(body.right(), c.y - 2.0), egui::pos2(body.right() + 2.0, c.y + 2.0));
    p.rect_filled(cap, CornerRadius::same(1), col);
    if let Some(l) = level {
        let inner = body.shrink(2.5);
        let w = inner.width() * (l / 100.0).clamp(0.0, 1.0);
        if w > 0.5 {
            p.rect_filled(egui::Rect::from_min_size(inner.min, egui::vec2(w, inner.height())), CornerRadius::same(1), col);
        }
    }
}

fn paint_mouse(p: &egui::Painter, c: egui::Pos2, col: Color32, level: Option<u8>) {
    let body = egui::Rect::from_center_size(c, egui::vec2(10.0, 15.0));
    if let Some(l) = level {
        // заповнення знизу — рівень заряду
        let h = body.height() * l.min(100) as f32 / 100.0;
        let fill = egui::Rect::from_min_max(egui::pos2(body.left(), body.bottom() - h), body.max);
        p.rect_filled(fill.intersect(body), CornerRadius::same(5), col.gamma_multiply(0.45));
    }
    p.rect_stroke(body, CornerRadius::same(5), Stroke::new(1.3, col), egui::StrokeKind::Inside);
    p.line_segment([egui::pos2(c.x, body.top() + 2.5), egui::pos2(c.x, body.top() + 6.0)], Stroke::new(1.3, col));
}

enum TileIcon {
    Paint(fn(&egui::Painter, egui::Pos2, Color32)),
    Glyph(&'static str),
}

/// Квадратна кнопка: значок зверху, підпис знизу (головний екран).
fn square_tile(ui: &mut egui::Ui, w: f32, icon: TileIcon, label: &str, active: bool) -> egui::Response {
    let pal = p();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 62.0), Sense::click());
    let tc = if active { Color32::WHITE } else { pal.text };
    ui.painter().rect_filled(rect, CornerRadius::same(12), if active { pal.accent } else { pal.group });
    if resp.hovered() && !active {
        ui.painter().rect_filled(rect, CornerRadius::same(12), pal.hover);
    }
    let ic = egui::pos2(rect.center().x, rect.top() + 22.0);
    match icon {
        TileIcon::Paint(f) => f(ui.painter(), ic, tc),
        TileIcon::Glyph(g) => {
            ui.painter().text(ic, egui::Align2::CENTER_CENTER, g, FontId::proportional(18.0), tc);
        }
    }
    let galley = ui.painter().layout(label.to_string(), FontId::proportional(12.0), tc, w - 8.0);
    ui.painter().galley(egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 40.0), galley, tc);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}


impl eframe::App for Hub {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_external(ctx);
        if START_CHAT.swap(false, Ordering::Relaxed) {
            self.show(ctx, Mode::Chat); // hub.exe --chat
        }
        if let Some(t) = self.pending_taskbar.take() {
            effects::set_taskbar(t);
        }
        if self.visible && self.mode == Mode::Settings {
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
                self.set.size = r.size();
            }
        }
        if self.visible && self.mode != Mode::Settings && self.dragging {
            if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
                self.dragged_to = Some(r.min);
            }
        }
        if self.visible {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose); // Alt+F4 лише ховає
                self.hide(ctx);
            }
            let focused = ctx.input(|i| i.viewport().focused);
            if focused == Some(false) && self.mode != Mode::Settings && config::get().hide_on_blur
                && self.shown_at.elapsed() > Duration::from_millis(400) {
                self.hide(ctx); // клік повз вікно
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // у налаштуваннях Esc не закриває вікно (як у macOS) — є кнопка-«світлофор»
        if self.mode != Mode::Settings && ui.input(|i| i.key_pressed(Key::Escape)) {
            if self.job.is_some() && self.mode == Mode::Launcher {
                self.stop_job();
                self.focus_input = true;
            } else {
                self.hide(&ctx);
            }
        }
        let pal = p();
        let cfg = config::get();
        let radius = if cfg.vibrancy { 8 } else { 14 };
        // лаунчер рухається, якщо тягнути за будь-яке вільне місце (фон, підписи, нижня панель);
        // кнопки, поля й рядки результатів зверху — їх це не зачіпає. Подвійний клік — назад у центр.
        if self.mode != Mode::Settings {
            let bg = ui.interact(ui.max_rect(), ui.make_persistent_id("launcher-move"), Sense::click_and_drag());
            if bg.drag_started() {
                self.dragging = true;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            if bg.double_clicked() {
                self.dragging = false;
                self.dragged_to = None;
                let mut c = (*config::get()).clone();
                c.launcher_pos = None;
                let _ = config::set(c);
                let m = self.mode;
                let q = std::mem::take(&mut self.query);
                self.pending_query = Some(q);
                self.show(&ctx, m);
            }
            // ручка-підказка зверху по центру (на передньому шарі, поверх фону вікна)
            let r = ui.max_rect();
            let grip = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 6.0), egui::vec2(36.0, 4.0));
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::NULL.with("grip")))
                .rect_filled(grip, CornerRadius::same(2), pal.text3.gamma_multiply(if bg.hovered() { 0.9 } else { 0.5 }));
            if bg.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        egui::Frame::new()
            .fill(pal.window)
            .stroke(if cfg.vibrancy { Stroke::NONE } else { Stroke::new(1.0, pal.border) })
            .corner_radius(CornerRadius::same(radius))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.spacing_mut().item_spacing.y = 0.0;
                match self.mode {
                    Mode::Launcher => self.launcher(ui),
                    Mode::Text => self.text_actions(ui),
                    Mode::Settings => settings::view(self, ui),
                    Mode::Chat => self.chat_view(ui),
                }
            });
        if let Some((_, t)) = &self.notice {
            if t.elapsed() >= Duration::from_secs(2) {
                self.notice = None;
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // прозорі кути навколо заокругленої рамки
    }
}

fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    // портативна копія (hub.json поруч з exe) — окремий екземпляр, щоб не заважати встановленому хабу
    let dir = config::data_dir().to_string_lossy().to_lowercase();
    let portable = std::env::var_os("APPDATA").is_none_or(|a| !dir.starts_with(&a.to_string_lossy().to_lowercase()));
    let id = if portable {
        format!("Local\\Hub-rs-{:x}\0", dir.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64)))
    } else {
        "Local\\Hub-rs\0".to_string()
    };
    let name: Vec<u16> = id.encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn main() -> eframe::Result {
    // службовий режим для збірки: hub.exe --export-icon assets\hub.ico
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--export-png") {
        // логотипи пакета MSIX: hub.exe --export-png <файл.png> <розмір>
        if let (Some(p), Some(n)) = (args.get(i + 1), args.get(i + 2).and_then(|n| n.parse::<u32>().ok())) {
            let _ = std::fs::write(p, icon::png(n, icon::BLUE));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--export-icon") {
        if let Some(p) = args.get(i + 1) {
            let _ = std::fs::write(p, icon::ico(&[16, 20, 24, 32, 40, 48, 64, 128, 256], icon::BLUE));
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--register-shell") {
        let _ = ctxmenu::register();
        return Ok(());
    }
    if args.iter().any(|a| a == "--unregister-shell") {
        ctxmenu::unregister();
        return Ok(());
    }
    let from_menu = ctxmenu::enqueue_from_args();
    if !single_instance() {
        if from_menu {
            ctxmenu::signal(); // хаб уже працює — він сам забере запит
        }
        return Ok(());
    }
    // вікна консолі немає — паніки пишемо в hub.log
    std::panic::set_hook(Box::new(|info| {
        let line = format!("{:?} PANIC {info}\n", std::time::SystemTime::now());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(config::data_dir().join("hub.log"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
    }));
    let cfg = config::get();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Хаб")
            .with_inner_size([W, H])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_visible(false)
            .with_icon(egui::IconData { rgba: icon::draw(64, icon::BLUE), width: 64, height: 64 }),
        ..Default::default()
    };
    eframe::run_native("Хаб", options, Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let _ = CTX.set(ctx.clone());
        ctxmenu::watch(|verb, paths| post(Request::Context { verb, paths }));
        theme::setup_fonts(&ctx);
        theme::apply(&ctx, &cfg);
        let _ = gamma::init(cfg.display_custom, cfg.gamma_params());
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    effects::HWND.store(w.hwnd.get(), Ordering::Relaxed);
                }
            }
        }

        // гарячі клавіші: неправильна чи зайнята комбінація не зупиняє програму — береться типова
        use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
        let manager = GlobalHotKeyManager::new()?;
        let defaults = config::Config::default();
        let mut hk_error = None;
        let rc = cfg.right_ctrl;
        let mut names = cfg.hotkeys();
        let global = match bind(&manager, &names, rc) {
            Ok(k) => k,
            Err(e) => {
                hk_error = Some(format!("{e} — використано типові комбінації"));
                names = defaults.hotkeys();
                bind(&manager, &names, rc).unwrap_or([None; rctrl::N])
            }
        };
        rctrl::spawn(fire);
        cliphist::spawn();
        let hk_keys: [(Option<HotKey>, String); rctrl::N] = std::array::from_fn(|i| (global[i], names[i].clone()));
        let launch = hk_keys[0].clone();
        let text = hk_keys[1].clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Pressed {
                return;
            }
            if let Some(i) = IDS.iter().position(|x| x.load(Ordering::Relaxed) == e.id && e.id != 0) {
                fire(i);
            }
        }));

        // трей
        let open = MenuItem::new(format!("Відкрити ({})", shown_hotkey(&launch.1)), true, None);
        let game = CheckMenuItem::new("Ігровий режим", true, false, None);
        let settings_item = MenuItem::new("Налаштування…", true, None);
        let left_item = CheckMenuItem::new("Лівий Ctrl теж (до перезапуску)", config::get().right_ctrl, false, None);
        let quit = MenuItem::new("Вийти", true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &game, &left_item, &PredefinedMenuItem::separator(), &settings_item,
                            &PredefinedMenuItem::separator(), &quit])?;
        let tray = TrayIconBuilder::new()
            .with_tooltip(format!("Хаб — {} / {}", shown_hotkey(&launch.1), shown_hotkey(&text.1)))
            .with_icon(tray_icon::Icon::from_rgba(icon::draw(32, icon::BLUE), 32, 32)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: tray_icon::MouseButton::Left,
                                          button_state: tray_icon::MouseButtonState::Up, .. } = e {
                post(Request::Launcher);
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| {
            MENU.lock().unwrap().push(e.id);
            wake();
        })));

        let index = Arc::new(Mutex::new(apps::Index::default()));
        apps::spawn_index(index.clone());
        let status = Arc::new(Mutex::new(sysmon::Status::default()));
        let monitor_on = Arc::new(AtomicBool::new(false));
        sysmon::spawn(status.clone(), monitor_on.clone(), wake);
        remote::spawn();
        audio::spawn_router();
        battery::spawn(wake);
        game::spawn_watcher(|on| set_game_ex(on, true));

        // для перевірки без гарячих клавіш: hub.exe --show [запит] | --text "текст" | --settings [сторінка]
        let args: Vec<String> = std::env::args().collect();
        let mut prefill = String::new();
        let mut set = settings::State::new(hk_error);
        match args.get(1).map(String::as_str) {
            Some("--clip") => post(Request::Clip),
            Some("--tab") => {
                START_TAB.store(args.get(2).and_then(|t| t.parse().ok()).unwrap_or(0), Ordering::Relaxed);
                post(Request::Launcher);
            }
            Some("--chat") => {
                set_chat_on_start();
            }
            Some("--show") => {
                prefill = args[2..].join(" ");
                post(Request::Launcher);
            }
            Some("--settings") => {
                if let Some(pg) = args.get(2) {
                    set.goto(pg);
                }
                post(Request::Settings);
            }
            Some("--text") => post(Request::Text { text: Some(args[2..].join(" ")), hwnd: 0 }),
            _ => {}
        }

        Ok(Box::new(Hub {
            ids: [open.id().clone(), game.id().clone(), settings_item.id().clone(), quit.id().clone(), left_item.id().clone()],
            menu_left: left_item,
            menu_open: open,
            menu_game: game,
            tray,
            hk: Hotkeys { manager, keys: hk_keys, rctrl: rc },
            index,
            status,
            monitor_on,
            visible: false,
            shown_at: Instant::now(),
            mode: Mode::Launcher,
            query: String::new(),
            pending_query: (!prefill.is_empty()).then_some(prefill),
            selected: 0,
            scroll_to_sel: false,
            focus_input: false,
            source: None,
            source_hwnd: 0,
            custom: String::new(),
            job: None,
            notice: None,
            pending_taskbar: None,
            tray_tex: Default::default(),
            files: vec![],
            agent_task: false,
            clip_view: false,
            prev_hwnd: 0,
            chat: Default::default(),
            chat_input: String::new(),
            chat_scroll: false,
            tab: START_TAB.load(Ordering::Relaxed),
            clip_tex: Default::default(),
            dragged_to: None,
            dragging: false,
            set,
        }))
    }))
}
