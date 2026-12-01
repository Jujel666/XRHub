//! Візуальний стиль у дусі macOS: системні кольори Apple (світла й темна теми), акцентні кольори,
//! згруповані списки, перемикачі-«пігулки». Палітра — глобальна, оновлюється з налаштувань.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke};
use std::sync::RwLock;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,   // фон вікна
    pub sidebar: Color32,  // бічна панель налаштувань
    pub group: Color32,    // згрупований блок (картка)
    pub control: Color32,  // поле вводу / неактивна кнопка
    pub hover: Color32,    // підсвітка рядка
    pub text: Color32,
    pub text2: Color32,    // вторинний текст
    pub text3: Color32,    // підказки
    pub sep: Color32,      // роздільники
    pub border: Color32,   // рамка вікна
    pub accent: Color32,
    pub red: Color32,
    pub green: Color32,
    pub orange: Color32,
}

pub const ACCENTS: &[(&str, &str, Color32, Color32)] = &[
    // назва, підпис, темна тема, світла тема
    ("blue", "Синій", Color32::from_rgb(0x0A, 0x84, 0xFF), Color32::from_rgb(0x00, 0x7A, 0xFF)),
    ("purple", "Фіолетовий", Color32::from_rgb(0xBF, 0x5A, 0xF2), Color32::from_rgb(0xAF, 0x52, 0xDE)),
    ("pink", "Рожевий", Color32::from_rgb(0xFF, 0x37, 0x5F), Color32::from_rgb(0xFF, 0x2D, 0x55)),
    ("red", "Червоний", Color32::from_rgb(0xFF, 0x45, 0x3A), Color32::from_rgb(0xFF, 0x3B, 0x30)),
    ("orange", "Помаранчевий", Color32::from_rgb(0xFF, 0x9F, 0x0A), Color32::from_rgb(0xFF, 0x95, 0x00)),
    ("yellow", "Жовтий", Color32::from_rgb(0xFF, 0xD6, 0x0A), Color32::from_rgb(0xFF, 0xCC, 0x00)),
    ("green", "Зелений", Color32::from_rgb(0x30, 0xD1, 0x58), Color32::from_rgb(0x28, 0xCD, 0x41)),
    ("graphite", "Графіт", Color32::from_rgb(0x98, 0x98, 0x9D), Color32::from_rgb(0x8E, 0x8E, 0x93)),
];

static PAL: RwLock<Option<Palette>> = RwLock::new(None);

pub fn p() -> Palette {
    PAL.read().unwrap().unwrap_or_else(|| make(true, "blue", false))
}

fn make(dark: bool, accent: &str, vibrancy: bool) -> Palette {
    let acc = ACCENTS.iter().find(|a| a.0 == accent).unwrap_or(&ACCENTS[0]);
    // з ефектом прозорості фон напівпрозорий — крізь нього видно розмиття робочого столу
    let a = |c: Color32, alpha: u8| if vibrancy { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha) } else { c };
    if dark {
        Palette {
            dark,
            window: a(Color32::from_rgb(0x1E, 0x1E, 0x20), 200),
            sidebar: a(Color32::from_rgb(0x26, 0x26, 0x29), 170),
            group: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0D),
            control: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x17),
            hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x12),
            text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
            text2: Color32::from_rgb(0xA1, 0xA1, 0xA6),
            text3: Color32::from_rgb(0x6E, 0x6E, 0x73),
            sep: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x1A),
            border: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x26),
            accent: acc.2,
            red: Color32::from_rgb(0xFF, 0x45, 0x3A),
            green: Color32::from_rgb(0x30, 0xD1, 0x58),
            orange: Color32::from_rgb(0xFF, 0x9F, 0x0A),
        }
    } else {
        Palette {
            dark,
            window: a(Color32::from_rgb(0xF5, 0xF5, 0xF7), 215),
            sidebar: a(Color32::from_rgb(0xE8, 0xE8, 0xEC), 190),
            group: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xE6),
            control: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x0F),
            hover: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x0B),
            text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
            text2: Color32::from_rgb(0x6E, 0x6E, 0x73),
            text3: Color32::from_rgb(0xA1, 0xA1, 0xA6),
            sep: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x17),
            border: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x24),
            accent: acc.3,
            red: Color32::from_rgb(0xFF, 0x3B, 0x30),
            green: Color32::from_rgb(0x28, 0xCD, 0x41),
            orange: Color32::from_rgb(0xFF, 0x95, 0x00),
        }
    }
}

/// Напівжирний шрифт (Segoe UI Semibold) для заголовків.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            Ok(b) => {
                fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
                true
            }
            Err(_) => false,
        }
    };
    let has_regular = load("segoe", "segoeui.ttf");
    let has_semi = load("segoe-sb", "seguisb.ttf");
    let has_emoji = load("emoji", "seguiemj.ttf");
    let has_sym = load("symbol", "seguisym.ttf");
    let fallbacks: Vec<String> = [(has_emoji, "emoji"), (has_sym, "symbol")].iter()
        .filter(|x| x.0).map(|x| x.1.to_string()).collect();
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_regular {
        prop.insert(0, "segoe".into());
    }
    prop.extend(fallbacks.iter().cloned());
    let mut semi: Vec<String> = vec![];
    if has_semi {
        semi.push("segoe-sb".into());
    }
    semi.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(fonts);
}

/// Застосувати тему з налаштувань (викликається на старті та після змін).
pub fn apply(ctx: &egui::Context, cfg: &crate::config::Config) {
    let dark = match cfg.theme.as_str() {
        "light" => false,
        "dark" => true,
        _ => !crate::config::windows_light_theme(),
    };
    let pal = make(dark, &cfg.accent, cfg.vibrancy);
    *PAL.write().unwrap() = Some(pal);

    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.override_text_color = Some(pal.text);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = pal.window;
    v.extreme_bg_color = pal.control; // фон полів вводу
    v.faint_bg_color = pal.group;
    v.selection.bg_fill = pal.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, pal.accent);
    v.hyperlink_color = pal.accent;
    v.text_cursor.stroke = Stroke::new(1.5, pal.accent);
    let r = CornerRadius::same(7);
    for (w, fill) in [
        (&mut v.widgets.inactive, pal.control),
        (&mut v.widgets.hovered, pal.hover.gamma_multiply(2.0)),
        (&mut v.widgets.active, pal.hover.gamma_multiply(3.0)),
        (&mut v.widgets.open, pal.control),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = r;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, pal.text);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.sep);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, pal.border);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(70) };
    v.window_shadow = v.popup_shadow;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        // підписи не виділяються мишею — інакше текст перехоплює кліки по рядках і пунктах меню
        s.interaction.selectable_labels = false;
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.combo_width = 200.0;
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, semibold(20.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
    ctx.set_zoom_factor(cfg.ui_scale);
}
