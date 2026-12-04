//! Вікно «Налаштування» у стилі Системних параметрів macOS: бічна панель із кольоровими плитками,
//! згруповані рядки праворуч. Зміни застосовуються й зберігаються одразу (без кнопки «Зберегти»).
use crate::config::{self, Action, Config};
use crate::theme::{self, p, semibold, ACCENTS};
use crate::widgets::{self as w, divider, footnote, group, row, section};
use crate::{effects, Hub};
use eframe::egui::{self, Color32, CornerRadius, Margin, Rect, RichText, Sense, Stroke, TextEdit, Ui};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Appearance,
    Launcher,
    Ai,
    Actions,
    Modules,
    Display,
    Status,
    Game,
    Advanced,
    About,
}

const PAGES: &[(Page, &str, &str, u32, &str)] = &[
    (Page::General, "general", "⚙", 0x8E8E93, "Загальні"),
    (Page::Appearance, "look", "◐", 0x5E5CE6, "Вигляд"),
    (Page::Launcher, "launcher", "⌕", 0x0A84FF, "Лаунчер"),
    (Page::Ai, "ai", "✦", 0xBF5AF2, "Штучний інтелект"),
    (Page::Actions, "actions", "✎", 0xFF9F0A, "Дії з текстом"),
    (Page::Modules, "modules", "▦", 0x64D2FF, "Програми"),
    (Page::Display, "display", "☀", 0xFFD60A, "Дисплей"),
    (Page::Status, "status", "◔", 0x30D158, "Стан ПК"),
    (Page::Game, "game", "🎮", 0xFF375F, "Ігровий режим"),
    (Page::Advanced, "advanced", "{}", 0x636366, "Розширені"),
    (Page::About, "about", "i", 0x0A84FF, "Про програму"),
];

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Default)]
struct Models {
    loading: bool,
    result: Option<Result<Vec<(String, bool)>, String>>,
}

pub struct State {
    page: Page,
    draft: Config,
    dirty_at: Option<Instant>,
    autostart: bool,
    models: Arc<Mutex<Models>>,
    json: String,
    json_edited: bool,
    hk_error: Option<String>,
    confirm_reset: bool,
    shell_menu: bool,
    shell_win11: bool,
    game_on: String,
    game_off: String,
    look: String,
    /// розмір вікна налаштувань (точки) — запам'ятовується, поки хаб працює
    pub size: egui::Vec2,
    mod_search: String,
    expanded: std::collections::HashSet<usize>,
    picked: Arc<Mutex<Option<String>>>,
}

fn look_sig(c: &Config) -> String {
    format!("{}|{}|{}|{}", c.theme, c.accent, c.vibrancy, c.ui_scale)
}

impl State {
    pub fn new(hk_error: Option<String>) -> Self {
        let draft = (*config::get()).clone();
        State {
            page: Page::General,
            look: look_sig(&draft),
            draft,
            dirty_at: None,
            autostart: false,
            models: Arc::default(),
            json: String::new(),
            json_edited: false,
            hk_error,
            confirm_reset: false,
            shell_menu: false,
            shell_win11: false,
            game_on: String::new(),
            game_off: String::new(),
            size: egui::vec2(crate::SW, crate::SH),
            mod_search: String::new(),
            expanded: Default::default(),
            picked: Arc::default(),
        }
    }

    pub fn goto(&mut self, key: &str) {
        if let Some(pg) = PAGES.iter().find(|x| x.1 == key) {
            self.page = pg.0;
        }
    }

    /// Вікно відкривається: свіжа копія налаштувань.
    pub fn open(&mut self) {
        self.draft = (*config::get()).clone();
        self.look = look_sig(&self.draft);
        self.dirty_at = None;
        self.autostart = config::autostart();
        self.game_on = self.draft.game_on.join("\n");
        self.game_off = self.draft.game_off.join("\n");
        self.confirm_reset = false;
        self.shell_menu = crate::ctxmenu::is_registered();
        self.shell_win11 = crate::ctxmenu::installer_mode() == "win11";
        self.reload_json();
        self.refresh_models();
    }

    fn reload_json(&mut self) {
        self.json = std::fs::read_to_string(config::path()).unwrap_or_default().trim_start_matches('\u{feff}').to_string();
        self.json_edited = false;
    }

    /// Налаштування змінили поза вікном (напр. позиція лаунчера) — оновити чернетку, не гублячи правок.
    /// Дисплей змінено ззовні (Telegram) — підтягнути в чернетку, щоб вона не затерла зміну.
    pub fn refresh_display(&mut self) {
        let c = config::get();
        self.draft.display_custom = c.display_custom;
        self.draft.gamma = c.gamma;
        self.draft.contrast = c.contrast;
        self.draft.brightness = c.brightness;
    }

    pub fn open_draft_refresh(&mut self) {
        self.draft.launcher_pos = config::get().launcher_pos;
    }

    /// Зберегти незбережене (при закритті вікна чи виході).
    pub fn flush(&mut self) {
        if self.draft != *config::get() {
            let _ = config::set(self.draft.clone());
            if !self.json_edited {
                self.reload_json();
            }
        }
        self.dirty_at = None;
    }

    fn refresh_models(&self) {
        let m = self.models.clone();
        {
            let mut g = m.lock().unwrap();
            if g.loading {
                return;
            }
            g.loading = true;
        }
        let cfg = self.draft.clone();
        std::thread::spawn(move || {
            let r = crate::llm::list_models(&cfg);
            let mut g = m.lock().unwrap();
            g.result = Some(r);
            g.loading = false;
            crate::wake();
        });
    }

    /// Піктограма програми як текстура (для «Про програму» та нижньої панелі лаунчера).
    pub fn logo(&self, ctx: &egui::Context) -> egui::TextureHandle {
        static LOGO: OnceLock<egui::TextureHandle> = OnceLock::new();
        LOGO.get_or_init(|| {
            let n = 128;
            let img = egui::ColorImage::from_rgba_unmultiplied([n, n], &crate::icon::draw(n as u32, crate::icon::BLUE));
            ctx.load_texture("logo", img, egui::TextureOptions::LINEAR)
        }).clone()
    }
}

/// Усе вікно налаштувань.
pub fn view(hub: &mut Hub, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let pal = p();
    let full = ui.max_rect();
    let radius = if config::get().vibrancy { 8 } else { 14 };
    let side_w = 230.0;
    let side = Rect::from_min_size(full.min, egui::vec2(side_w, full.height()));
    ui.painter().rect_filled(side, CornerRadius { nw: radius, sw: radius, ne: 0, se: 0 }, pal.sidebar);
    ui.painter().vline(side.right(), full.y_range(), Stroke::new(1.0, pal.sep));

    // перетягування вікна за верхню смугу (рамки вікна немає)
    let drag = ui.interact(Rect::from_min_size(full.min, egui::vec2(full.width(), 46.0)), ui.make_persistent_id("settings-drag"), Sense::drag());
    if drag.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    // ---- бічна панель
    let mut sb = ui.new_child(egui::UiBuilder::new().max_rect(side.shrink2(egui::vec2(12.0, 16.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    sb.horizontal(|ui| {
        ui.add_space(4.0);
        if w::traffic_lights(ui).is_some() {
            hub.hide(&ctx);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let back = ui.add(egui::Button::new(RichText::new("‹  Назад").size(13.0).color(pal.accent)).frame(false))
                .on_hover_text("Повернутися до хабу (Esc)")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if back.clicked() {
                hub.set.flush();
                hub.show(&ctx, crate::Mode::Launcher);
            }
        });
    });
    // Esc — назад до хабу (а не закрити, щоб не губити місце)
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
        hub.set.flush();
        hub.show(&ctx, crate::Mode::Launcher);
    }
    sb.add_space(22.0);
    sb.spacing_mut().item_spacing.y = 2.0;
    for (pg, _, glyph, color, label) in PAGES {
        if *pg == Page::Advanced {
            sb.add_space(10.0);
        }
        if w::sidebar_item(&mut sb, glyph, rgb(*color), label, hub.set.page == *pg).clicked() {
            hub.set.page = *pg;
            hub.set.confirm_reset = false;
            if *pg == Page::Ai {
                hub.set.refresh_models();
            }
        }
    }

    // ---- вміст
    let content = Rect::from_min_max(egui::pos2(side.right() + 1.0, full.top()), full.max);
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(egui::Align::Min)));
    let title = PAGES.iter().find(|x| x.0 == hub.set.page).map(|x| x.4).unwrap_or("");
    egui::Frame::new().inner_margin(Margin { left: 28, right: 28, top: 14, bottom: 8 }).show(&mut cu, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).font(semibold(19.0)));
    });
    egui::ScrollArea::vertical().auto_shrink(false).id_salt(("page", hub.set.page as u8)).show(&mut cu, |ui| {
        egui::Frame::new().inner_margin(Margin { left: 28, right: 28, top: 0, bottom: 24 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match hub.set.page {
                Page::General => general(hub, ui),
                Page::Appearance => appearance(hub, ui),
                Page::Launcher => launcher(hub, ui),
                Page::Ai => ai(hub, ui),
                Page::Actions => actions(hub, ui),
                Page::Modules => modules_page(hub, ui),
                Page::Display => display_page(hub, ui),
                Page::Status => status(hub, ui),
                Page::Game => game(hub, ui),
                Page::Advanced => advanced(hub, ui),
                Page::About => about(hub, ui),
            }
        });
    });

    resize_handles(ui, full);
    persist(hub, &ctx);
}

/// Зони зміни розміру по краях і кутах (рамки у вікна немає). Реєструються останніми — поверх вмісту.
fn resize_handles(ui: &mut Ui, r: Rect) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let (e, c) = (5.0, 14.0);
    let zones = [
        (D::NorthWest, Rect::from_min_size(r.left_top(), egui::vec2(c, c)), C::ResizeNorthWest),
        (D::NorthEast, Rect::from_min_size(egui::pos2(r.right() - c, r.top()), egui::vec2(c, c)), C::ResizeNorthEast),
        (D::SouthWest, Rect::from_min_size(egui::pos2(r.left(), r.bottom() - c), egui::vec2(c, c)), C::ResizeSouthWest),
        (D::SouthEast, Rect::from_min_size(egui::pos2(r.right() - c, r.bottom() - c), egui::vec2(c, c)), C::ResizeSouthEast),
        (D::North, Rect::from_min_max(egui::pos2(r.left() + c, r.top()), egui::pos2(r.right() - c, r.top() + e)), C::ResizeVertical),
        (D::South, Rect::from_min_max(egui::pos2(r.left() + c, r.bottom() - e), egui::pos2(r.right() - c, r.bottom())), C::ResizeVertical),
        (D::West, Rect::from_min_max(egui::pos2(r.left(), r.top() + c), egui::pos2(r.left() + e, r.bottom() - c)), C::ResizeHorizontal),
        (D::East, Rect::from_min_max(egui::pos2(r.right() - e, r.top() + c), egui::pos2(r.right(), r.bottom() - c)), C::ResizeHorizontal),
    ];
    for (i, (dir, rect, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(rect, ui.make_persistent_id(("resize", i)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

/// Застосування змін: вигляд і гарячі клавіші — одразу, запис у файл — з невеликою затримкою.
fn persist(hub: &mut Hub, ctx: &egui::Context) {
    let keys = hub.set.draft.hotkeys();
    // тимчасовий «лівий Ctrl теж» з трею не скасовуємо, поки хаб не перезапущено
    let rc = hub.set.draft.right_ctrl && !crate::LEFT_CTRL_TMP.load(std::sync::atomic::Ordering::Relaxed);
    if (0..keys.len()).any(|i| keys[i] != hub.hk.keys[i].1) || rc != hub.hk.rctrl {
        match hub.apply_hotkeys(&keys, rc) {
            Ok(()) => hub.set.hk_error = None,
            Err(e) => {
                hub.set.hk_error = Some(e);
                let d = &mut hub.set.draft;
                d.hotkey_launcher = hub.hk.keys[0].1.clone();
                d.hotkey_text = hub.hk.keys[1].1.clone();
                d.hotkey_clip = hub.hk.keys[2].1.clone();
                d.hotkey_shot = hub.hk.keys[3].1.clone();
                d.right_ctrl = hub.hk.rctrl;
            }
        }
    }
    let s = &mut hub.set;
    // гама — одразу на екран
    if let Err(e) = crate::gamma::apply(s.draft.display_custom, s.draft.gamma_params()) {
        hub.note(e);
    }
    let s = &mut hub.set;
    let look = look_sig(&s.draft);
    if look != s.look {
        let size = s.size;
        theme::apply(ctx, &s.draft);
        // інший масштаб — вікно зберігає розмір у точках, щоб вміст не обрізався
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        effects::set_vibrancy(s.draft.vibrancy, p().dark);
        s.look = look;
        s.flush();
        return;
    }
    if s.draft != *config::get() {
        let since = *s.dirty_at.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_millis(500) {
            s.flush();
        } else {
            ctx.request_repaint_after(Duration::from_millis(520));
        }
    } else {
        s.dirty_at = None;
    }
}

fn text_field(ui: &mut Ui, value: &mut String, width: f32, hint: &str) -> egui::Response {
    ui.add(TextEdit::singleline(value).desired_width(width).margin(Margin::symmetric(8, 4))
        .hint_text(RichText::new(hint).color(p().text3)))
}

// ---------------------------------------------------------------- сторінки
fn general(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    section(ui, "Запуск");
    group(ui, |ui| {
        row(ui, "Запускати разом з Windows", "Хаб чекатиме в треї з моменту входу в систему", |ui| {
            if w::toggle(ui, &mut s.autostart).changed() {
                config::set_autostart(s.autostart);
                s.autostart = config::autostart();
            }
        });
    });
    section(ui, "Гарячі клавіші");
    group(ui, |ui| {
        row(ui, "Відкрити хаб", "Пошук програм, калькулятор, питання до ШІ", |ui| {
            w::hotkey_field(ui, "hk_launch", &mut s.draft.hotkey_launcher);
        });
        divider(ui);
        row(ui, "Дії з виділеним текстом", "Виправити, перекласти, скоротити…", |ui| {
            w::hotkey_field(ui, "hk_text", &mut s.draft.hotkey_text);
        });
        divider(ui);
        row(ui, "Історія буфера обміну", "Скопійовані тексти й картинки; Enter вставляє у попереднє вікно", |ui| {
            w::hotkey_field(ui, "hk_clip", &mut s.draft.hotkey_clip);
        });
        divider(ui);
        row(ui, "Скріншот → ШІ", "Виділи область екрана — хаб розпізнає текст і запропонує дії", |ui| {
            w::hotkey_field(ui, "hk_shot", &mut s.draft.hotkey_shot);
        });
        divider(ui);
        row(ui, "Лише правий Ctrl", "Комбінації з Ctrl спрацьовують тільки від правого Ctrl — лівий лишається програмам", |ui| {
            w::toggle(ui, &mut s.draft.right_ctrl);
        });
    });
    match &s.hk_error {
        Some(e) => {
            ui.add_space(4.0);
            ui.label(RichText::new(e).size(12.0).color(p().red));
        }
        None => footnote(ui, "Клікни на комбінацію й натисни нову. Зміни діють одразу."),
    }
    section(ui, "Поведінка");
    group(ui, |ui| {
        row(ui, "Ховати, коли вікно втрачає фокус", "Клік повз вікно закриває лаунчер", |ui| {
            w::toggle(ui, &mut s.draft.hide_on_blur);
        });
    });
}

fn theme_card(ui: &mut Ui, kind: &str, label: &str, selected: bool) -> bool {
    let pal = p();
    let mut clicked = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(84.0, 56.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, format!("Тема: {label}")));
        let light = Color32::from_rgb(0xF5, 0xF5, 0xF7);
        let dark = Color32::from_rgb(0x2A, 0x2A, 0x2E);
        let painter = ui.painter();
        let r = CornerRadius::same(7);
        match kind {
            "light" => { painter.rect_filled(rect, r, light); }
            "dark" => { painter.rect_filled(rect, r, dark); }
            _ => {
                let (a, b) = rect.split_left_right_at_fraction(0.5);
                painter.rect_filled(a, CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 }, light);
                painter.rect_filled(b, CornerRadius { nw: 0, sw: 0, ne: 7, se: 7 }, dark);
            }
        }
        // мініатюра вікна: смужка-бокова панель і рядки
        let inner = rect.shrink(9.0);
        let win = Rect::from_min_size(inner.min, egui::vec2(inner.width(), inner.height()));
        let line = |painter: &egui::Painter, y: f32, wfrac: f32, c: Color32| {
            painter.rect_filled(Rect::from_min_size(egui::pos2(win.left() + 18.0, y), egui::vec2((win.width() - 20.0) * wfrac, 4.0)),
                                CornerRadius::same(2), c);
        };
        let grey = Color32::from_gray(150).gamma_multiply(0.6);
        painter.rect_filled(Rect::from_min_size(win.min, egui::vec2(13.0, win.height())), CornerRadius::same(3), grey.gamma_multiply(0.6));
        line(painter, win.top() + 2.0, 0.8, pal.accent);
        line(painter, win.top() + 12.0, 0.6, grey);
        line(painter, win.top() + 22.0, 0.7, grey);
        if selected {
            painter.rect_stroke(rect.expand(3.0), CornerRadius::same(9), Stroke::new(2.5, pal.accent), egui::StrokeKind::Middle);
        } else {
            painter.rect_stroke(rect, r, Stroke::new(1.0, pal.sep), egui::StrokeKind::Inside);
        }
        clicked = resp.clicked();
        ui.label(RichText::new(label).size(12.5).color(if selected { pal.text } else { pal.text2 }));
    });
    clicked
}

fn appearance(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    let pal = p();
    section(ui, "Тема");
    group(ui, |ui| {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            for (k, label) in [("system", "Як у Windows"), ("light", "Світла"), ("dark", "Темна")] {
                if theme_card(ui, k, label, s.draft.theme == k) {
                    s.draft.theme = k.into();
                }
            }
        });
        ui.add_space(10.0);
        divider(ui);
        row(ui, "Акцентний колір", "Кнопки, виділення, перемикачі", |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (key, label, d, l) in ACCENTS.iter().rev() {
                let c = if pal.dark { *d } else { *l };
                if w::swatch(ui, c, s.draft.accent == *key, label).clicked() {
                    s.draft.accent = key.to_string();
                }
            }
        });
    });
    section(ui, "Вікно");
    group(ui, |ui| {
        row(ui, "Ефект прозорості", "Розмиття фону за вікном (акрил). Вимкни, якщо гальмує", |ui| {
            w::toggle(ui, &mut s.draft.vibrancy);
        });
        divider(ui);
        row(ui, "Розмір інтерфейсу", "", |ui| {
            let mut v = format!("{:.2}", s.draft.ui_scale);
            if w::segmented(ui, &mut v, &[("0.90", "Менший"), ("1.00", "Типовий"), ("1.15", "Більший"), ("1.30", "Великий")]) {
                s.draft.ui_scale = v.parse().unwrap_or(1.0);
            }
        });
    });
}

fn launcher(hub: &mut Hub, ui: &mut Ui) {
    let (n_apps, ready) = {
        let i = hub.index.lock().unwrap();
        (i.apps.len(), i.ready)
    };
    let s = &mut hub.set;
    section(ui, "Результати");
    group(ui, |ui| {
        row(ui, "Кількість програм у результатах", "", |ui| {
            ui.add(egui::Slider::new(&mut s.draft.max_results, 3..=15).step_by(1.0));
        });
        divider(ui);
        row(ui, "Калькулятор", "Вирази на кшталт 2+2*3 або (15%)*240", |ui| {
            w::toggle(ui, &mut s.draft.calculator);
        });
        divider(ui);
        row(ui, "Пропонувати «Запитати ШІ»", "Останній рядок результатів — питання до моделі", |ui| {
            w::toggle(ui, &mut s.draft.ask_fallback);
        });
        divider(ui);
        row(ui, "Показувати стан ПК", "Кільця CPU / RAM / GPU, коли поле пошуку порожнє", |ui| {
            w::toggle(ui, &mut s.draft.show_status);
        });
    });
    section(ui, "Швидкий доступ");
    group(ui, |ui| {
        row(ui, "Іконки трею", "Програми з області сповіщень: клік — відкрити, правий клік — їхнє меню", |ui| {
            w::segmented(ui, &mut s.draft.tray_style, &[("row", "Рядок"), ("button", "Кнопка"), ("off", "Вимк.")]);
        });
        divider(ui);
        row(ui, "Wi-Fi і Bluetooth", "Клік — увімкнути/вимкнути, правий клік — параметри Windows", |ui| {
            w::toggle(ui, &mut s.draft.quick_radios);
        });
        divider(ui);
        row(ui, "Звук і медіа", "Гучність, вибір навушників/колонок, пауза й перемикання треків", |ui| {
            w::toggle(ui, &mut s.draft.quick_audio);
        });
        divider(ui);
        row(ui, "Історія буфера обміну", "Лише в пам'яті хабу, зникає після виходу. Паролі з менеджерів паролів не зберігаються", |ui| {
            if w::toggle(ui, &mut s.draft.clip_history).changed() && !s.draft.clip_history {
                crate::cliphist::clear();
            }
        });
        divider(ui);
        row(ui, "Заряд мишки", "З програми AJ159 — внизу ліворуч, клік відкриває програму", |ui| {
            w::toggle(ui, &mut s.draft.mouse_battery);
        });
        divider(ui);
        row(ui, "Зарядна станція", "Адреса шлюзу Marstek (marstek-local), напр. http://127.0.0.1:8080; порожньо — не показувати", |ui| {
            text_field(ui, &mut s.draft.station_url, 220.0, "http://127.0.0.1:8080");
        });
        divider(ui);
        row(ui, "Меню «Хаб» у Провіднику", "Правий клік по файлу, папці чи робочому столу: запитати ШІ, доручити агенту… \
(у Windows 11 — у «Показати більше параметрів»)", |ui| {
            if s.shell_win11 {
                ui.label(RichText::new("Windows 11 — встановлено установщиком").size(12.5).color(p().green));
                return;
            }
            let mut on = s.shell_menu;
            if w::toggle(ui, &mut on).clicked() {
                if on {
                    if let Err(e) = crate::ctxmenu::register() {
                        s.hk_error = Some(e);
                    }
                } else {
                    crate::ctxmenu::unregister();
                }
                s.shell_menu = crate::ctxmenu::is_registered();
            }
        });
    });
    section(ui, "Програми");
    let mut reindex = false;
    let mut clear = false;
    group(ui, |ui| {
        let sub = if ready { format!("Знайдено програм у меню «Пуск»: {n_apps}") } else { "Індексую…".into() };
        row(ui, "Індекс програм", &sub, |ui| {
            reindex = ui.button("Оновити").clicked();
        });
        divider(ui);
        row(ui, "Історія запусків", "Часто запускані програми показуються вище", |ui| {
            clear = ui.button("Очистити").clicked();
        });
    });
    if reindex {
        hub.index.lock().unwrap().ready = false;
        crate::apps::spawn_index(hub.index.clone());
    }
    if clear {
        crate::apps::clear_usage(&hub.index);
        hub.note("Історію очищено");
    }
}

fn ai(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    let pal = p();
    let (loading, result) = {
        let m = s.models.lock().unwrap();
        (m.loading, m.result.clone())
    };
    let mut refresh = false;
    section(ui, "Сервер");
    group(ui, |ui| {
        row(ui, "Адреса", "OpenAI-сумісний сервер (LM Studio)", |ui| {
            text_field(ui, &mut s.draft.lm_base_url, 240.0, "http://127.0.0.1:1234");
        });
        divider(ui);
        row(ui, "З'єднання", "", |ui| {
            refresh = ui.button("Перевірити").clicked();
            ui.add_space(6.0);
            let (dot, text) = match (&result, loading) {
                (_, true) => (pal.text3, "перевіряю…".to_string()),
                (Some(Ok(v)), _) => (pal.green, match v.iter().filter(|x| x.1).count() {
                    0 => format!("підключено · моделей: {}", v.len()),
                    k => format!("підключено · завантажено: {k}"),
                }),
                (Some(Err(e)), _) => (pal.red, e.clone()),
                (None, _) => (pal.text3, "—".into()),
            };
            ui.label(RichText::new(text).size(13.0).color(pal.text2));
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, dot);
        });
        divider(ui);
        row(ui, "Токен доступу", "Назва змінної середовища з токеном (якщо сервер його вимагає)", |ui| {
            text_field(ui, &mut s.draft.lm_token_env, 180.0, "LM_API_TOKEN");
        });
    });
    {
        let u = s.draft.lm_base_url.to_lowercase();
        let local = ["://127.", "://localhost", "://[::1]", "://192.168.", "://10."].iter().any(|h| u.contains(h));
        if !local && !u.trim().is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("⚠ Сервер не на цьому ПК: виділений текст і файли, які ти передаєш хабу, \
надсилатимуться на нього й оброблятимуться за його правилами.").size(12.0).color(pal.orange));
        }
    }
    let models: Vec<(String, bool)> = result.and_then(|r| r.ok()).unwrap_or_default();
    section(ui, "Модель");
    group(ui, |ui| {
        row(ui, "Основна", "«Автоматично» — та, що вже завантажена в LM Studio", |ui| {
            let cur = if s.draft.lm_model == "auto" || s.draft.lm_model.is_empty() { "Автоматично".to_string() } else { s.draft.lm_model.clone() };
            egui::ComboBox::from_id_salt("lm_model").selected_text(cur).width(240.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.draft.lm_model, "auto".into(), "Автоматично");
                for (m, loaded) in &models {
                    ui.selectable_value(&mut s.draft.lm_model, m.clone(), if *loaded { format!("● {m}") } else { m.clone() });
                }
            });
        });
        divider(ui);
        row(ui, "Резервна", "Якщо жодна не завантажена — LM Studio завантажить цю", |ui| {
            let cur = if s.draft.lm_fallback_model.is_empty() { "Немає".to_string() } else { s.draft.lm_fallback_model.clone() };
            egui::ComboBox::from_id_salt("lm_fb").selected_text(cur).width(240.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.draft.lm_fallback_model, String::new(), "Немає");
                for (m, _) in &models {
                    ui.selectable_value(&mut s.draft.lm_fallback_model, m.clone(), m);
                }
            });
        });
    });
    section(ui, "Відповіді");
    group(ui, |ui| {
        row(ui, "Температура", "Менше — точніше, більше — креативніше", |ui| {
            ui.add(egui::Slider::new(&mut s.draft.temperature, 0.0..=1.5).step_by(0.05).fixed_decimals(2));
        });
        divider(ui);
        ui.add_space(10.0);
        ui.label(RichText::new("Інструкція для питань у лаунчері").size(14.0));
        ui.add_space(6.0);
        ui.add(TextEdit::multiline(&mut s.draft.ask_system).desired_rows(3).desired_width(f32::INFINITY).margin(Margin::same(8)));
        ui.add_space(12.0);
    });
    if refresh {
        s.flush(); // перевіряємо з поточною адресою
        s.refresh_models();
    }
}

fn actions(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    let pal = p();
    footnote(ui, "Кнопки, що з'являються після гарячої клавіші для виділеного тексту. Цифри 1–9 — швидкий вибір.");
    let n = s.draft.actions.len();
    let mut op: Option<(usize, i8)> = None; // (індекс, -1 вгору / 1 вниз / 0 видалити)
    for (i, a) in s.draft.actions.iter_mut().enumerate() {
        ui.add_space(12.0);
        group(ui, |ui| {
            row(ui, &format!("{}.", i + 1), "", |ui| {
                if ui.add(egui::Button::new(RichText::new("Видалити").color(pal.red)).frame(false)).clicked() {
                    op = Some((i, 0));
                }
                if ui.add_enabled(i + 1 < n, egui::Button::new("↓").frame(false)).on_hover_text("Нижче").clicked() {
                    op = Some((i, 1));
                }
                if ui.add_enabled(i > 0, egui::Button::new("↑").frame(false)).on_hover_text("Вище").clicked() {
                    op = Some((i, -1));
                }
                text_field(ui, &mut a.name, 220.0, "Назва");
            });
            divider(ui);
            row(ui, "Вставляти результат замість виділеного", "Інакше — лише показати (напр. для пояснень)", |ui| {
                w::toggle(ui, &mut a.paste);
            });
            divider(ui);
            ui.add_space(8.0);
            ui.label(RichText::new("Інструкція для моделі").size(12.5).color(pal.text2));
            ui.add_space(4.0);
            ui.add(TextEdit::multiline(&mut a.prompt).desired_rows(2).desired_width(f32::INFINITY).margin(Margin::same(8)));
            ui.add_space(10.0);
        });
    }
    match op {
        Some((i, 0)) => { s.draft.actions.remove(i); }
        Some((i, -1)) => s.draft.actions.swap(i, i - 1),
        Some((i, _)) => s.draft.actions.swap(i, i + 1),
        None => {}
    }
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if w::primary(ui, "+ Додати дію").clicked() {
            s.draft.actions.push(Action::default());
        }
        if ui.button("Відновити типові").clicked() {
            s.draft.actions = Config::default().actions;
        }
    });
}

fn modules_page(hub: &mut Hub, ui: &mut Ui) {
    use crate::modules::{self, ModAction};
    let pal = p();
    // файл, вибраний у Провіднику (діалог працює в окремому потоці)
    if let Some(path) = hub.set.picked.lock().unwrap().take() {
        hub.set.draft.modules.push(modules::from_path(&path));
    }
    footnote(ui, "Програми, якими можна керувати з хабу: плитки на головному екрані лаунчера з меню дій \
(запустити, закрити, перезапустити, власні команди). Також знаходяться пошуком за назвою.");

    section(ui, "Додати програму");
    let found: Vec<crate::apps::App> = if hub.set.mod_search.trim().is_empty() {
        vec![]
    } else {
        crate::apps::search(&hub.index.lock().unwrap(), hub.set.mod_search.trim(), 6)
    };
    let s = &mut hub.set;
    let templates: Vec<modules::Module> = modules::templates(&s.draft.agent_dir).into_iter()
        .filter(|t| !s.draft.modules.iter().any(|m| m.name == t.name)).collect();
    let mut add: Option<modules::Module> = None;
    let mut browse = false;
    group(ui, |ui| {
        row(ui, "Серед встановлених", "Програми з меню «Пуск»", |ui| {
            text_field(ui, &mut s.mod_search, 240.0, "Назва програми…");
        });
        for a in &found {
            divider(ui);
            row(ui, &a.name, "", |ui| {
                if ui.button("Додати").clicked() {
                    add = Some(modules::from_app(a));
                }
            });
        }
        divider(ui);
        row(ui, "З Провідника", "Будь-який .exe, ярлик або скрипт", |ui| {
            browse = ui.button("Огляд…").clicked();
        });
        for t in &templates {
            divider(ui);
            row(ui, &t.name, "Шаблон: знайдено на цьому ПК, з готовими діями", |ui| {
                if w::primary(ui, "Додати").clicked() {
                    add = Some(t.clone());
                }
            });
        }
    });
    if let Some(m) = add {
        s.draft.modules.push(m);
        s.mod_search.clear();
    }
    if browse {
        let out = s.picked.clone();
        std::thread::spawn(move || {
            if let Some(p) = modules::pick_file() {
                *out.lock().unwrap() = Some(p);
                crate::wake();
            }
        });
    }

    if !s.draft.modules.is_empty() {
        section(ui, "Мої програми");
    }
    let running = hub.status.lock().unwrap().running.clone();
    let s = &mut hub.set;
    let n = s.draft.modules.len();
    let mut op: Option<(usize, i8)> = None; // -1 вгору, 1 вниз, 0 видалити
    let mut ctl: Option<(usize, crate::ModOp)> = None;
    for (i, m) in s.draft.modules.iter_mut().enumerate() {
        if i > 0 {
            ui.add_space(8.0);
        }
        let open = s.expanded.contains(&i);
        let known = !m.process.is_empty();
        let on = known && running.contains(&m.process.to_lowercase());
        group(ui, |ui| {
            // ---- компактний рядок: плитка, назва, стан, меню керування, розгорнути
            let mut left_rect = Rect::NOTHING;
            ui.horizontal(|ui| {
                ui.set_min_height(46.0);
                let left = ui.horizontal(|ui| {
                let (chev, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                let c = chev.center();
                let pts = if open {
                    vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(0.0, 2.0), c + egui::vec2(4.0, -2.0)]
                } else {
                    vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(2.0, 0.0), c + egui::vec2(-2.0, 4.0)]
                };
                ui.painter().add(egui::Shape::line(pts, Stroke::new(1.6, pal.text2)));
                let g = m.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                w::badge(ui, &g, crate::name_color(&m.name), 26.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(if m.name.is_empty() { "Без назви" } else { &m.name }).size(14.0));
                    let folder = std::path::Path::new(&m.target).is_dir();
                    let acts = format!("папка · дій: {}", m.actions.len());
                    let (txt, col) = if folder && !known {
                        (acts.as_str(), pal.text3)
                    } else if !known {
                        ("стан невідомий — вкажи процес", pal.text3)
                    } else if on {
                        ("запущено", pal.green)
                    } else {
                        ("не запущено", pal.text3)
                    };
                    ui.label(RichText::new(txt).size(11.5).color(col));
                });
                ui.add_space(ui.available_width() - 190.0);
                }).response;
                left_rect = left.rect;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // меню керування програмою
                    let menu = ui.add(egui::Button::new(RichText::new("•••").color(pal.text2)).frame(false))
                        .on_hover_text("Керування");
                    egui::Popup::menu(&menu).show(|ui| {
                        ui.set_min_width(210.0);
                        if (!on || !known) && ui.button("▶  Запустити").clicked() {
                            ctl = Some((i, crate::ModOp::Launch));
                        }
                        if on {
                            if ui.button("↻  Перезапустити").clicked() {
                                ctl = Some((i, crate::ModOp::Restart));
                            }
                            if ui.button("✕  Закрити").clicked() {
                                ctl = Some((i, crate::ModOp::Close));
                            }
                            if ui.button(RichText::new("⏻  Завершити примусово").color(pal.red)).clicked() {
                                ctl = Some((i, crate::ModOp::Kill));
                            }
                        }
                        for (k, a) in m.actions.iter().enumerate() {
                            if k == 0 {
                                ui.separator();
                            }
                            if ui.button(format!("✦  {}", a.name)).clicked() {
                                ctl = Some((i, crate::ModOp::Action(k)));
                            }
                        }
                        ui.separator();
                        if m.folder().is_some() && ui.button("📁  Відкрити папку").clicked() {
                            ctl = Some((i, crate::ModOp::Folder));
                        }
                        if ui.add_enabled(i > 0, egui::Button::new("↑  Вище")).clicked() {
                            op = Some((i, -1));
                        }
                        if ui.add_enabled(i + 1 < n, egui::Button::new("↓  Нижче")).clicked() {
                            op = Some((i, 1));
                        }
                        ui.separator();
                        if ui.button(RichText::new("🗑  Видалити з хабу").color(pal.red)).clicked() {
                            op = Some((i, 0));
                        }
                    });
                    let folder = std::path::Path::new(&m.target).is_dir();
                    if folder && !known {
                        // папка (напр. AI-агент): керування — лише через меню дій
                    } else if !on || !known {
                        if ui.button("Запустити").clicked() {
                            ctl = Some((i, crate::ModOp::Launch));
                        }
                    } else if ui.button("Закрити").clicked() {
                        ctl = Some((i, crate::ModOp::Close));
                    }
                });
            });
            // клік по лівій частині рядка (не по кнопках) — розгорнути / згорнути
            let hit = ui.interact(left_rect, ui.make_persistent_id(("mod-head", i)), Sense::click());
            hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("{} — подробиці", m.name)));
            let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                if open {
                    s.expanded.remove(&i);
                } else {
                    s.expanded.insert(i);
                }
            }
            if !open {
                return;
            }
            // ---- подробиці
            divider(ui);
            row(ui, "Назва", "", |ui| {
                text_field(ui, &mut m.name, 260.0, "Назва");
            });
            divider(ui);
            row(ui, "Що запускати", "Шлях до файлу або shell:AppsFolder\\…", |ui| {
                text_field(ui, &mut m.target, 300.0, "C:\\…\\program.exe");
            });
            divider(ui);
            row(ui, "Аргументи", "Необов'язково", |ui| {
                text_field(ui, &mut m.args, 300.0, "");
            });
            divider(ui);
            row(ui, "Процес", "Для стану (зелена крапка) і закриття, напр. app.exe", |ui| {
                text_field(ui, &mut m.process, 200.0, "program.exe");
            });
            divider(ui);
            row(ui, "Лівий клік — увімкнути/вимкнути", "На головній: клік запускає або закриває програму, меню — правим кліком. Потрібен процес", |ui| {
                w::toggle(ui, &mut m.click_toggle);
            });
            divider(ui);
            ui.add_space(8.0);
            ui.label(RichText::new("Власні дії в меню (команди cmd)").size(12.5).color(pal.text2));
            ui.add_space(4.0);
            let mut del = None;
            for (k, a) in m.actions.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    text_field(ui, &mut a.name, 150.0, "Назва дії");
                    let wdt = ui.available_width() - 40.0;
                    ui.add(TextEdit::singleline(&mut a.command).font(egui::TextStyle::Monospace).desired_width(wdt)
                        .margin(Margin::symmetric(8, 4)).hint_text(RichText::new("команда").color(pal.text3)));
                    if ui.add(egui::Button::new(RichText::new("✕").color(pal.text2)).frame(false)).on_hover_text("Видалити дію").clicked() {
                        del = Some(k);
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(k) = del {
                m.actions.remove(k);
            }
            if ui.add(egui::Button::new(RichText::new("+ Дія").color(pal.accent)).frame(false)).clicked() {
                m.actions.push(ModAction { name: "Нова дія".into(), command: String::new() });
            }
            ui.add_space(8.0);
        });
    }
    match op {
        Some((i, 0)) => {
            s.draft.modules.remove(i);
            s.expanded.clear();
        }
        Some((i, d)) => {
            let j = if d < 0 { i - 1 } else { i + 1 };
            s.draft.modules.swap(i, j);
            let (a, b) = (s.expanded.contains(&i), s.expanded.contains(&j));
            s.expanded.remove(&i);
            s.expanded.remove(&j);
            if a { s.expanded.insert(j); }
            if b { s.expanded.insert(i); }
        }
        None => {}
    }
    if let Some((i, o)) = ctl {
        hub.set.flush(); // керування бере програму зі збережених налаштувань
        let ctx = ui.ctx().clone();
        hub.module_op(&ctx, i, o);
    }
}

fn display_page(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    section(ui, "Пресет");
    group(ui, |ui| {
        row(ui, "Режим", "«Звичайний» — калібрування Windows, «Свій» — значення нижче", |ui| {
            let mut v = if s.draft.display_custom { "custom".to_string() } else { "normal".to_string() };
            if w::segmented(ui, &mut v, &[("normal", "Звичайний"), ("custom", "Свій")]) {
                s.draft.display_custom = v == "custom";
            }
        });
    });
    section(ui, "Свій пресет");
    let mut touched = false;
    group(ui, |ui| {
        row(ui, "Гама", "Більше — світліші тіні й півтони", |ui| {
            touched |= ui.add(egui::Slider::new(&mut s.draft.gamma, 0.5..=2.0).step_by(0.01).fixed_decimals(2)).changed();
        });
        divider(ui);
        row(ui, "Контрастність", "", |ui| {
            touched |= ui.add(egui::Slider::new(&mut s.draft.contrast, 0.5..=1.5).step_by(0.01).fixed_decimals(2)).changed();
        });
        divider(ui);
        row(ui, "Яскравість", "Зсув рівня чорного й білого", |ui| {
            touched |= ui.add(egui::Slider::new(&mut s.draft.brightness, -0.25..=0.25).step_by(0.01).fixed_decimals(2)).changed();
        });
        divider(ui);
        row(ui, "Значення за замовчуванням", "Гама 1.00, контраст 1.00, яскравість 0.00", |ui| {
            if ui.button("Скинути").clicked() {
                s.draft.gamma = 1.0;
                s.draft.contrast = 1.0;
                s.draft.brightness = 0.0;
            }
        });
    });
    if touched {
        s.draft.display_custom = true; // рухаєш повзунок — вмикається «Свій»
    }
    footnote(ui, "Швидкий повзунок гами є й на головному екрані лаунчера. «Свій» пресет відновлюється після \
запуску хабу. Деякі ігри в повноекранному режимі можуть ставити власну гаму.");
}

fn status(hub: &mut Hub, ui: &mut Ui) {
    let s = &mut hub.set;
    section(ui, "Локальний AI-агент");
    group(ui, |ui| {
        row(ui, "Папка агента", "Режим береться з state\\mode.json; порожньо — не показувати", |ui| {
            let exists = !s.draft.agent_dir.is_empty() && std::path::Path::new(&s.draft.agent_dir).is_dir();
            if ui.add_enabled(exists, egui::Button::new("Відкрити")).clicked() {
                let _ = std::process::Command::new("explorer.exe").arg(&s.draft.agent_dir).spawn();
            }
            text_field(ui, &mut s.draft.agent_dir, 220.0, "C:\\шлях\\до\\агента");
        });
    });
    footnote(ui, "Стан ПК (процесор, пам'ять, відеокарта NVIDIA, модель у LM Studio, голосовий ввід) \
опитується лише поки вікно хабу відкрите — у фоні хаб нічого не навантажує.");
}

fn game(hub: &mut Hub, ui: &mut Ui) {
    let pal = p();
    let mut toggle = false;
    section(ui, "Стан");
    group(ui, |ui| {
        let mut on = crate::game_on();
        row(ui, "Ігровий режим", "Вмикається також із трея та з лаунчера", |ui| {
            toggle = w::toggle(ui, &mut on).changed();
        });
    });
    if toggle {
        hub.set.flush(); // команди беруться зі збережених налаштувань
        hub.toggle_game();
    }
    let s = &mut hub.set;
    section(ui, "Команди");
    group(ui, |ui| {
        ui.add_space(10.0);
        ui.label(RichText::new("Під час увімкнення").size(14.0));
        ui.label(RichText::new("Одна команда cmd на рядок").size(12.0).color(pal.text2));
        ui.add_space(4.0);
        if ui.add(TextEdit::multiline(&mut s.game_on).code_editor().desired_rows(3).desired_width(f32::INFINITY).margin(Margin::same(8))).changed() {
            s.draft.game_on = lines(&s.game_on);
        }
        ui.add_space(10.0);
        divider(ui);
        ui.add_space(10.0);
        ui.label(RichText::new("Під час вимкнення").size(14.0));
        ui.add_space(4.0);
        if ui.add(TextEdit::multiline(&mut s.game_off).code_editor().desired_rows(3).desired_width(f32::INFINITY).margin(Margin::same(8))).changed() {
            s.draft.game_off = lines(&s.game_off);
        }
        ui.add_space(12.0);
    });
    ui.add_space(12.0);
    egui::Frame::new().fill(pal.orange.gamma_multiply(0.14)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("⚠").color(pal.orange).size(15.0));
            ui.label(RichText::new("Не додавай сюди перемикання плану живлення (powercfg): на системах із твікнутими \
планами це може спричинити синій екран.").size(12.5));
        });
    });
}

fn lines(t: &str) -> Vec<String> {
    t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

fn advanced(hub: &mut Hub, ui: &mut Ui) {
    let pal = p();
    let s = &mut hub.set;
    footnote(ui, "Усі налаштування одним файлом. Ctrl+S — зберегти й застосувати.");
    ui.add_space(8.0);
    let parsed = serde_json::from_str::<serde_json::Value>(&s.json);
    let error = match &parsed {
        Ok(v) if v.is_object() => None,
        Ok(_) => Some("Налаштування мають бути об'єктом { … }".to_string()),
        Err(e) => Some(format!("Помилка в рядку {}, позиція {}: {e}", e.line(), e.column())),
    };
    let mut save = ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
    egui::Frame::new().fill(pal.group).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10))
        .stroke(Stroke::new(1.0, if error.is_some() { pal.red } else { pal.sep })).show(ui, |ui| {
        if ui.add(TextEdit::multiline(&mut s.json).code_editor().frame(egui::Frame::NONE).desired_width(f32::INFINITY).desired_rows(18)).changed() {
            s.json_edited = true;
        }
    });
    ui.add_space(6.0);
    match &error {
        Some(e) => { ui.label(RichText::new(e).size(12.0).color(pal.red)); }
        None => { ui.label(RichText::new(if s.json_edited { "Є незбережені зміни" } else { "Збережено" }).size(12.0).color(pal.text2)); }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(error.is_none() && s.json_edited, egui::Button::new(RichText::new("Зберегти").color(Color32::WHITE)).fill(pal.accent)).clicked() {
            save = true;
        }
        if ui.add_enabled(s.json_edited, egui::Button::new("Скасувати зміни")).clicked() {
            s.reload_json();
        }
        if ui.button("Показати файл").clicked() {
            let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", config::path().display())).spawn();
        }
    });
    if save && error.is_none() && s.json_edited {
        match std::fs::write(config::path(), &s.json) {
            Ok(()) => {
                config::reload();
                s.draft = (*config::get()).clone();
                s.game_on = s.draft.game_on.join("\n");
                s.game_off = s.draft.game_off.join("\n");
                s.json_edited = false;
                hub.note("Збережено");
            }
            Err(e) => hub.note(format!("Не вдалося зберегти: {e}")),
        }
    }
    let s = &mut hub.set;
    section(ui, "Скидання");
    group(ui, |ui| {
        row(ui, "Повернути всі налаштування до типових", "Гарячі клавіші, вигляд, ШІ, дії, команди", |ui| {
            let label = if s.confirm_reset { "Натисни ще раз для підтвердження" } else { "Скинути…" };
            if ui.add(egui::Button::new(RichText::new(label).color(pal.red))).clicked() {
                if s.confirm_reset {
                    s.draft = Config::default();
                    s.game_on.clear();
                    s.game_off.clear();
                    s.confirm_reset = false;
                    s.flush();
                    s.reload_json();
                } else {
                    s.confirm_reset = true;
                }
            }
        });
    });
}

fn about(hub: &mut Hub, ui: &mut Ui) {
    let pal = p();
    let logo = hub.set.logo(ui.ctx());
    ui.add_space(18.0);
    ui.vertical_centered(|ui| {
        ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(84.0, 84.0)));
        ui.add_space(8.0);
        ui.label(RichText::new("Хаб").font(semibold(24.0)));
        ui.label(RichText::new(format!("Версія {}", env!("CARGO_PKG_VERSION"))).size(13.0).color(pal.text2));
        ui.add_space(6.0);
        ui.label(RichText::new("Лаунчер, дії з текстом через локальну модель і стан ПК — в одному вікні.").size(13.0).color(pal.text2));
    });
    section(ui, "Гарячі клавіші");
    let cfg = config::get();
    group(ui, |ui| {
        for (k, what) in [(crate::shown_hotkey(&cfg.hotkey_launcher), "Відкрити хаб"), (crate::shown_hotkey(&cfg.hotkey_text), "Дії з виділеним текстом"),
                          (crate::shown_hotkey(&cfg.hotkey_clip), "Історія буфера обміну"), (crate::shown_hotkey(&cfg.hotkey_shot), "Скріншот → ШІ")] {
            row(ui, what, "", |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for part in k.split('+').rev() {
                    w::keycap(ui, part);
                }
            });
            if what == "Відкрити хаб" {
                divider(ui);
            }
        }
    });
    section(ui, "Дані");
    group(ui, |ui| {
        row(ui, "Папка налаштувань", &config::data_dir().display().to_string(), |ui| {
            if ui.button("Відкрити").clicked() {
                let _ = std::process::Command::new("explorer.exe").arg(config::data_dir()).spawn();
            }
        });
    });
    section(ui, "Правова інформація");
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    group(ui, |ui| {
        let docs = [
            ("Ліцензія", "MIT OR Apache-2.0 — на твій вибір", "LICENSE-MIT"),
            ("Сторонні компоненти", "Бібліотеки з відкритим кодом і їхні ліцензії", "THIRD-PARTY-NOTICES.txt"),
            ("Конфіденційність", "Без телеметрії; які дані й куди йдуть", "PRIVACY.md"),
        ];
        for (i, (title, sub, file)) in docs.iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let path = dir.join(file);
            row(ui, title, sub, |ui| {
                if ui.add_enabled(path.exists(), egui::Button::new("Відкрити")).clicked() {
                    let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
                }
            });
        }
    });
    footnote(ui, "Програма надається «як є», без гарантій. Copyright © 2026 Jujel666. \
Усе працює локально: тексти надсилаються лише на вказаний сервер моделі.");
}
