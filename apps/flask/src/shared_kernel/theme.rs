//! Identidade visual do Flask: paleta escura e componentes pequenos usados por todos os painéis.
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x1e, 0x1f, 0x22);
pub const SURFACE: Color32 = Color32::from_rgb(0x26, 0x28, 0x2c);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x17, 0x18, 0x1b);
pub const BORDER: Color32 = Color32::from_rgb(0x34, 0x36, 0x3b);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x43, 0x47, 0x50);
pub const ROW_LINE: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x31);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0xb4, 0xb8, 0xbf);
pub const MUTED: Color32 = Color32::from_rgb(0x8b, 0x8f, 0x98);
pub const SELECTED: Color32 = Color32::from_rgb(0x2c, 0x3e, 0x5c);
pub const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x6f, 0xd6);
pub const GREEN: Color32 = Color32::from_rgb(0x3f, 0xb9, 0x50);
pub const BLUE: Color32 = Color32::from_rgb(0x54, 0xc5, 0xf8);
pub const RED: Color32 = Color32::from_rgb(0xf8, 0x51, 0x49);
pub const WARN: Color32 = Color32::from_rgb(0xd2, 0x99, 0x22);
pub const WARN_BG: Color32 = Color32::from_rgb(0x2a, 0x24, 0x14);
pub const ERR_BG: Color32 = Color32::from_rgb(0x2d, 0x1b, 0x1d);

pub const TOP_BAR_HEIGHT: f32 = 44.0;
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const CONTROL_HEIGHT: f32 = 28.0;

/// System UI and mono faces when the OS has them (macOS); egui's bundled fonts stay as fallback.
fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontFamily};
    let mut fonts = egui::FontDefinitions::default();
    for (name, path, family) in [
        ("sf", "/System/Library/Fonts/SFNS.ttf", FontFamily::Proportional),
        ("menlo", "/System/Library/Fonts/Menlo.ttc", FontFamily::Monospace),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = BG; // text inputs
    v.faint_bg_color = ROW_LINE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = SELECTED;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = BLUE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    let radius = CornerRadius::same(6);
    for (w, fill) in [
        (&mut v.widgets.noninteractive, SURFACE),
        (&mut v.widgets.inactive, BORDER),
        (&mut v.widgets.hovered, BORDER_STRONG),
        (&mut v.widgets.active, BORDER_STRONG),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    ctx.set_visuals(v);
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = CONTROL_HEIGHT;
        s.animation_time = 0.14; // hover and press fades, short enough to feel instant
        use egui::{
            FontFamily::{Monospace, Proportional},
            FontId, TextStyle,
        };
        s.text_styles = [
            (TextStyle::Heading, FontId::new(15.0, Proportional)),
            (TextStyle::Body, FontId::new(13.0, Proportional)),
            (TextStyle::Button, FontId::new(12.5, Proportional)),
            (TextStyle::Small, FontId::new(11.0, Proportional)),
            (TextStyle::Monospace, FontId::new(12.0, Monospace)),
        ]
        .into();
    });
}

/// Card with a 1px border, the base of every content block.
pub fn panel() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
}

/// Flat bar (top bar, filter bar, status bar) with a 1px separator drawn by the caller's panel.
pub fn bar(fill: Color32, margin: Margin) -> Frame {
    Frame::new().fill(fill).inner_margin(margin)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(12.0)
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().size(12.0)
}

/// Toggle pill used for filters; returns true when clicked.
pub fn chip(ui: &mut egui::Ui, label: impl Into<String>, on: bool) -> bool {
    let (fill, color) = if on { (ACCENT, Color32::WHITE) } else { (BORDER, TEXT_SOFT) };
    let b = egui::Button::new(RichText::new(label).size(11.0).color(color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4))
        .min_size(egui::vec2(0.0, 24.0));
    ui.add(b).clicked()
}

/// Static pill (read-only tag).
pub fn tag(ui: &mut egui::Ui, label: impl Into<String>, color: Color32) {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).color(color))
            .fill(BORDER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .sense(egui::Sense::hover()),
    );
}

pub fn primary_button(label: &str, icon: Icon) -> egui::Button<'_> {
    egui::Button::image_and_text(
        icon.image(14.0, Color32::WHITE),
        RichText::new(label).size(12.0).color(Color32::WHITE),
    )
    .fill(ACCENT)
    .stroke(Stroke::NONE)
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

/// Centered title + explanation inside a panel, for states without data.
pub fn empty_state(ui: &mut egui::Ui, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 40.0).max(12.0));
        ui.label(RichText::new(title).size(15.0).strong());
        ui.add_space(4.0);
        ui.label(muted(body));
    });
}

/// Hugeicons (MIT, assets/icons/LICENSE-hugeicons.md), stroke baked white and tinted at draw time.
#[derive(Clone, Copy)]
pub enum Icon {
    Terminal,
    Network,
    Trash,
    Pause,
    Play,
    Close,
    Alert,
}

impl Icon {
    fn source(self) -> egui::ImageSource<'static> {
        match self {
            Self::Terminal => egui::include_image!("../../assets/icons/terminal.svg"),
            Self::Network => egui::include_image!("../../assets/icons/network.svg"),
            Self::Trash => egui::include_image!("../../assets/icons/trash.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Close => egui::include_image!("../../assets/icons/close.svg"),
            Self::Alert => egui::include_image!("../../assets/icons/alert.svg"),
        }
    }

    pub fn image(self, size: f32, color: Color32) -> egui::Image<'static> {
        egui::Image::new(self.source()).fit_to_exact_size(egui::vec2(size, size)).tint(color)
    }
}

/// Button with a leading icon, the same size and tone as a plain button.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    ui.add(egui::Button::image_and_text(icon.image(14.0, TEXT_SOFT), label))
}

/// Sidebar navigation row: icon, label, full width. Returns true when clicked.
pub fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time(r.id, r.hovered() && !on, 0.14);
    let fill = if on { SELECTED } else { SURFACE.gamma_multiply(t * 0.6) };
    let color = if on { Color32::WHITE } else { TEXT_SOFT.gamma_multiply(0.85 + 0.15 * t) };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), egui::vec2(16.0, 16.0));
    icon.image(16.0, color).paint_at(ui, icon_rect);
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        color,
    );
    r.clicked()
}

/// Bordered card filling the area, with a centered title and explanation.
pub fn empty_card(ui: &mut egui::Ui, title: &str, body: &str) {
    egui::Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
        panel().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            empty_state(ui, title, body);
        });
    });
}
