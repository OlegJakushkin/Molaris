//! Single dark viewing palette, adapted from TextureCraft 0.7.4 crates/ui-egui/src/theme.rs.
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

pub const BG: Color32 = hex(0x0b0f14);
pub const PANEL: Color32 = hex(0x161c24);
pub const BAR: Color32 = hex(0x131921);
pub const WELL: Color32 = hex(0x0d1219);
pub const HOVER: Color32 = hex(0x283340);
pub const LINE: Color32 = hex(0x2d3743);
pub const TEXT: Color32 = hex(0xe3eaf3);
pub const DIM: Color32 = hex(0x9eafc1);
pub const ACCENT: Color32 = hex(0x66e2c2);
pub const ACTIVE: Color32 = hex(0x1b3e3c);
pub const AXIAL: Color32 = hex(0x58dfc3);
pub const CORONAL: Color32 = hex(0xffba75);
pub const SAGITTAL: Color32 = hex(0x8fadff);
pub const MODEL: Color32 = hex(0xc2a1fc);
pub const ALERT: Color32 = hex(0xff8899);
pub const MEASURE: Color32 = hex(0xffda71);
pub const SEMIBOLD: &str = "ui-semibold";
const CARD_RADIUS: u8 = 9;

pub const fn hex(s: u32) -> Color32 {
    Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn glyph(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn plane_color(p: crate::volume::Plane) -> Color32 {
    [AXIAL, CORONAL, SAGITTAL][p.index()]
}

struct Tokens {
    panel: Color32,
    field: Color32,
    row: Color32,
    separator: Color32,
    accent_dim: Color32,
    text_strong: Color32,
    accent: Color32,
    button: Color32,
    row_hover: Color32,
    tool_active: Color32,
    text: Color32,
    field_border: Color32,
}
impl Tokens {
    fn cr(&self) -> CornerRadius {
        CornerRadius::same(6)
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut fonts = egui::FontDefinitions::default();
    // Load the user's installed Segoe faces for Cyrillic file names. No system fonts are redistributed.
    let path = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_default().join("Fonts");
    if let Ok(bytes) = std::fs::read(path.join("segoeui.ttf")) {
        fonts.font_data.insert("ui".into(), egui::FontData::from_owned(bytes).into());
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    egui_phosphor::add_font_bytes_to_fonts(&mut fonts, "icons", egui_phosphor::bytes::regular::FONT);
    let mut list = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(bytes) = std::fs::read(path.join("seguisb.ttf")) {
        fonts.font_data.insert("ui-sb".into(), egui::FontData::from_owned(bytes).into());
        list.insert(0, "ui-sb".into());
    }
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), list);
    ctx.set_fonts(fonts);
    let t = Tokens {
        panel: PANEL,
        field: WELL,
        row: BAR,
        separator: LINE,
        accent_dim: ACTIVE,
        text_strong: Color32::WHITE,
        accent: ACCENT,
        button: hex(0x232d38),
        row_hover: HOVER,
        tool_active: ACTIVE,
        text: TEXT,
        field_border: hex(0x405264),
    };
    ctx.all_styles_mut(|s| {
        // Desktop text styles
        s.text_styles = [
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Heading, semibold(16.0)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();

        // Compact desktop controls
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.spacing.button_padding = egui::vec2(9.0, 4.0);
        s.spacing.interact_size = egui::vec2(28.0, 28.0);
        s.spacing.slider_width = 120.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(12);
        s.animation_time = 0.08;
        let mut v = Visuals::dark();
        v.panel_fill = t.panel;
        v.window_fill = t.panel;
        v.extreme_bg_color = t.field;
        v.text_edit_bg_color = Some(t.field);
        v.faint_bg_color = t.row;
        v.code_bg_color = t.field;
        v.window_stroke = Stroke::new(1.0, t.separator);
        v.window_corner_radius = CornerRadius::same(CARD_RADIUS);
        v.menu_corner_radius = CornerRadius::same(CARD_RADIUS);
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(120) };
        v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(140) };
        v.selection.bg_fill = t.accent_dim;

        // Strong text stays legible on the tinted selection background
        v.selection.stroke = Stroke::new(1.0, t.text_strong);
        v.hyperlink_color = t.accent;
        let w = &mut v.widgets;
        for (widget, fill) in [
            (&mut w.noninteractive, t.panel),
            (&mut w.inactive, t.button),
            (&mut w.hovered, t.row_hover),
            (&mut w.active, t.tool_active),
            (&mut w.open, t.row_hover),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.corner_radius = t.cr();
            widget.fg_stroke = Stroke::new(1.0, t.text);
        }

        // Hovered and pressed lettering, and `RichText::strong` (captions), in the strong colour
        w.hovered.fg_stroke.color = t.text_strong;
        w.active.fg_stroke.color = t.text_strong;
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);

        // Flat buttons: the outline is the face's own colour, so only text fields show it
        w.inactive.bg_stroke = Stroke::new(1.0, t.button);
        w.hovered.bg_stroke = Stroke::new(1.0, t.field_border);
        w.active.bg_stroke = Stroke::new(1.0, t.accent);
        v.slider_trailing_fill = true;
        v.striped = false;
        s.visuals = v;
    });
}
