//! Власні віджети в стилі macOS: перемикач, сегментований контрол, згруповані рядки налаштувань,
//! кольорові «плитки» бічної панелі, клавіші-підказки, запис гарячої клавіші, кнопки-світлофор.
use crate::theme::{p, semibold};
use eframe::egui::{Role, WidgetInfo};

fn row_title_id() -> egui::Id {
    egui::Id::NULL.with("row-title")
}

/// Назва поточного рядка налаштувань — підпис для доступності перемикачів (екранні читачі, автотести).
fn row_title(ui: &Ui) -> String {
    ui.ctx().data(|d| d.get_temp::<String>(row_title_id())).unwrap_or_default()
}
use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Layout, Margin, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

/// Перемикач-«пігулка» (як у Системних параметрах macOS).
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = egui::vec2(38.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let label = row_title(ui);
    let state = *on;
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, state, &label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.15);
        let pal = p();
        let off = if pal.dark { Color32::from_rgba_unmultiplied(255, 255, 255, 75) } else { Color32::from_rgba_unmultiplied(0, 0, 0, 40) };
        let bg = lerp_color(off, pal.accent, t);
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(11), bg);
        let r = rect.height() / 2.0 - 2.0;
        let x = egui::lerp(rect.left() + r + 2.0..=rect.right() - r - 2.0, t);
        let c = egui::pos2(x, rect.center().y);
        painter.circle_filled(c + egui::vec2(0.0, 0.8), r, Color32::from_black_alpha(45));
        painter.circle_filled(c, r, Color32::WHITE);
    }
    resp
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Сегментований контрол; повертає true, якщо вибір змінено.
pub fn segmented(ui: &mut Ui, value: &mut String, options: &[(&str, &str)]) -> bool {
    let pal = p();
    let mut changed = false;
    egui::Frame::new().fill(pal.control).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            let mut opts: Vec<&(&str, &str)> = options.iter().collect();
            if ui.layout().prefer_right_to_left() {
                opts.reverse();
            }
            for (key, label) in opts {
                let sel = value == key;
                let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), pal.text);
                let size = egui::vec2(galley.size().x + 24.0, 22.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, sel, *label));
                if sel {
                    let fill = if pal.dark { Color32::from_rgb(0x63, 0x63, 0x66) } else { Color32::WHITE };
                    ui.painter().rect_filled(rect.translate(egui::vec2(0.0, 0.6)), CornerRadius::same(6), Color32::from_black_alpha(30));
                    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), pal.hover);
                }
                ui.painter().galley(rect.center() - galley.size() / 2.0, galley, pal.text);
                if resp.clicked() && !sel {
                    *value = key.to_string();
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Заголовок над групою.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).font(semibold(13.0)).color(p().text2));
    ui.add_space(4.0);
}

/// Згрупований блок із рядками (картка з заокругленими кутами).
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let pal = p();
    egui::Frame::new()
        .fill(pal.group)
        .stroke(if pal.dark { Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10)) } else { Stroke::new(1.0, pal.sep) })
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// Тонкий роздільник між рядками групи.
pub fn divider(ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.left()..=r.right() + 14.0, r.top(), Stroke::new(1.0, p().sep));
    ui.add_space(1.0);
}

/// Рядок налаштування: назва (+ пояснення) ліворуч, елемент керування праворуч.
pub fn row(ui: &mut Ui, title: &str, sub: &str, right: impl FnOnce(&mut Ui)) {
    let pal = p();
    let w = ui.available_width();
    ui.add_space(7.0);
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        ui.vertical(|ui| {
            ui.set_max_width(w * 0.55);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).size(14.0));
            if !sub.is_empty() {
                ui.label(RichText::new(sub).size(12.0).color(pal.text2));
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(row_title_id(), title.to_string()));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    ui.add_space(7.0);
}

/// Пояснення під групою.
pub fn footnote(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(12.0).color(p().text2));
}

/// Кнопка з акцентним фоном.
pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let pal = p();
    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(pal.accent).corner_radius(CornerRadius::same(7)))
}

/// Кольорова плитка з символом (бічна панель, «Про програму»).
pub fn badge(ui: &mut Ui, glyph: &str, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let top = lerp_color(color, Color32::WHITE, 0.18);
    // легкий вертикальний градієнт: дві половини
    painter.rect_filled(rect, CornerRadius::same((size * 0.24) as u8), color);
    let upper = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.center().y));
    painter.rect_filled(upper, CornerRadius { nw: (size * 0.24) as u8, ne: (size * 0.24) as u8, sw: 0, se: 0 },
                        top.gamma_multiply(0.5));
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(size * 0.58), Color32::WHITE);
    resp
}

/// Пункт бічної панелі.
pub fn sidebar_item(ui: &mut Ui, glyph: &str, color: Color32, label: &str, selected: bool) -> Response {
    let pal = p();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, label));
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(6), pal.accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), pal.hover);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(6.0, 4.0)))
        .layout(Layout::left_to_right(Align::Center)));
    badge(&mut child, glyph, color, 22.0);
    child.add_space(4.0);
    child.label(RichText::new(label).size(13.5).color(if selected { Color32::WHITE } else { pal.text }));
    resp
}

/// Кружечок акцентного кольору.
pub fn swatch(ui: &mut Ui, color: Color32, selected: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, tip));
    let c = rect.center();
    ui.painter().circle_filled(c, 8.0, color);
    if selected {
        ui.painter().circle_filled(c, 3.0, Color32::WHITE);
        ui.painter().circle_stroke(c, 10.5, Stroke::new(2.0, color.gamma_multiply(0.6)));
    } else if resp.hovered() {
        ui.painter().circle_stroke(c, 10.5, Stroke::new(1.5, p().sep));
    }
    resp.on_hover_text(tip)
}

/// Клавіша-підказка (⏎, Esc, Alt…).
pub fn keycap(ui: &mut Ui, text: &str) {
    let pal = p();
    egui::Frame::new().fill(pal.control).corner_radius(CornerRadius::same(5)).inner_margin(Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).size(11.5).color(pal.text2));
    });
}

/// Кнопки-«світлофор» у кутку вікна. Повертає Some(0) — закрити, Some(1) — згорнути.
pub fn traffic_lights(ui: &mut Ui) -> Option<u8> {
    let mut out = None;
    let colors = [Color32::from_rgb(0xFF, 0x5F, 0x57), Color32::from_rgb(0xFE, 0xBC, 0x2E), Color32::from_rgb(0x28, 0xC8, 0x40)];
    let group_rect = Rect::from_min_size(ui.cursor().min, egui::vec2(3.0 * 20.0, 14.0));
    let hovering = ui.rect_contains_pointer(group_rect.expand(4.0));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (i, c) in colors.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(12.0), if i < 2 { Sense::click() } else { Sense::hover() });
            if i < 2 {
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, if i == 0 { "Закрити" } else { "Згорнути" }));
            }
            let col = if i == 2 { c.gamma_multiply(0.45) } else { *c };
            ui.painter().circle_filled(rect.center(), 6.0, col);
            ui.painter().circle_stroke(rect.center(), 6.0, Stroke::new(0.5, Color32::from_black_alpha(40)));
            if hovering && i < 2 {
                let g = Color32::from_black_alpha(140);
                let ctr = rect.center();
                if i == 0 {
                    ui.painter().line_segment([ctr + egui::vec2(-2.5, -2.5), ctr + egui::vec2(2.5, 2.5)], Stroke::new(1.2, g));
                    ui.painter().line_segment([ctr + egui::vec2(-2.5, 2.5), ctr + egui::vec2(2.5, -2.5)], Stroke::new(1.2, g));
                } else {
                    ui.painter().line_segment([ctr + egui::vec2(-3.0, 0.0), ctr + egui::vec2(3.0, 0.0)], Stroke::new(1.2, g));
                }
            }
            if resp.clicked() {
                out = Some(i as u8);
            }
        }
    });
    out
}

/// Назва клавіші у форматі, який розуміє global-hotkey.
pub fn hotkey_name(key: egui::Key) -> String {
    use egui::Key::*;
    match key {
        Backtick => "Backquote".into(),
        OpenBracket => "BracketLeft".into(),
        CloseBracket => "BracketRight".into(),
        Plus | Equals => "Equal".into(),
        Num0 => "0".into(), Num1 => "1".into(), Num2 => "2".into(), Num3 => "3".into(), Num4 => "4".into(),
        Num5 => "5".into(), Num6 => "6".into(), Num7 => "7".into(), Num8 => "8".into(), Num9 => "9".into(),
        k => k.name().to_string(),
    }
}

/// Поле запису гарячої клавіші. Клік → натисни комбінацію → значення оновлюється. Esc — скасувати.
pub fn hotkey_field(ui: &mut Ui, id: &str, value: &mut String) -> bool {
    let pal = p();
    let id = ui.make_persistent_id(id);
    let mut recording = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let mut changed = false;
    if recording {
        let got = ui.input_mut(|i| {
            let mut out = None;
            for e in &i.events {
                if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                    out = Some((*key, *modifiers));
                }
            }
            if out.is_some() {
                i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
            }
            out
        });
        if let Some((key, m)) = got {
            if key == egui::Key::Escape {
                recording = false;
            } else {
                let fkey = key.name().starts_with('F') && key.name().len() > 1;
                if m.ctrl || m.alt || m.shift || m.command || fkey {
                    let mut parts = vec![];
                    if m.ctrl || m.command { parts.push("Ctrl".to_string()) }
                    if m.alt { parts.push("Alt".into()) }
                    if m.shift { parts.push("Shift".into()) }
                    parts.push(hotkey_name(key));
                    let combo = parts.join("+");
                    // клавіші, яких не підтримує система гарячих клавіш (напр. «?» з Shift), не приймаємо
                    if combo.parse::<global_hotkey::hotkey::HotKey>().is_ok() {
                        *value = combo;
                        changed = true;
                        recording = false;
                    }
                }
            }
        }
    }
    let resp = egui::Frame::new()
        .fill(if recording { pal.accent.gamma_multiply(0.18) } else { pal.control })
        .stroke(if recording { Stroke::new(1.0, pal.accent) } else { Stroke::NONE })
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if recording {
                    ui.label(RichText::new("Натисни комбінацію…").size(13.0).color(pal.accent));
                } else {
                    let rtl = ui.layout().prefer_right_to_left();
                    let mut keys: Vec<&str> = value.split('+').collect();
                    if rtl {
                        keys.reverse();
                    }
                    for k in keys {
                        keycap(ui, k.trim());
                    }
                }
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_text("Клікни й натисни нову комбінацію (Esc — скасувати)");
    let label = format!("{}: {}", row_title(ui), value);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    if resp.clicked() {
        recording = !recording;
    }
    if recording && resp.clicked_elsewhere() {
        recording = false;
    }
    ui.data_mut(|d| d.insert_temp(id, recording));
    if recording {
        ui.ctx().request_repaint();
    }
    changed
}

#[cfg(test)]
mod tests {
    #[test]
    fn egui_key_names_parse() {
        let mut bad = vec![];
        for k in eframe::egui::Key::ALL {
            let s = format!("Ctrl+Alt+{}", super::hotkey_name(*k));
            if s.parse::<global_hotkey::hotkey::HotKey>().is_err() {
                bad.push(k.name());
            }
        }
        println!("UNPARSEABLE: {bad:?}");
    }
}
