//! Identidade visual do Flask, tirada do artefato de referência (ADR-0010): tokens e componentes
//! pequenos usados por todos os painéis.
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x1e, 0x1f, 0x22);
pub const SURFACE: Color32 = Color32::from_rgb(0x26, 0x28, 0x2c);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x17, 0x18, 0x1b);
pub const BORDER: Color32 = Color32::from_rgb(0x34, 0x36, 0x3b);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x43, 0x47, 0x50);
pub const ROW_LINE: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x31);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0xb4, 0xb8, 0xbf);
pub const TAG_TEXT: Color32 = Color32::from_rgb(0xc9, 0xcc, 0xd2);
pub const MUTED: Color32 = Color32::from_rgb(0x8b, 0x8f, 0x98);
pub const SELECTED: Color32 = Color32::from_rgb(0x2c, 0x3e, 0x5c);
pub const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x6f, 0xd6);
pub const GREEN: Color32 = Color32::from_rgb(0x3f, 0xb9, 0x50);
pub const GREEN_BG: Color32 = Color32::from_rgb(0x1f, 0x3a, 0x24);
pub const BLUE: Color32 = Color32::from_rgb(0x54, 0xc5, 0xf8);
pub const CHART_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);
/// Raster series of the frame chart (artifact: `#bc8cff`).
pub const PURPLE: Color32 = Color32::from_rgb(0xbc, 0x8c, 0xff);
pub const RED: Color32 = Color32::from_rgb(0xf8, 0x51, 0x49);
pub const WARN: Color32 = Color32::from_rgb(0xd2, 0x99, 0x22);
pub const WARN_BG: Color32 = Color32::from_rgb(0x2a, 0x24, 0x14);
pub const ERR_BG: Color32 = Color32::from_rgb(0x2d, 0x1b, 0x1d);

pub const TOP_BAR_HEIGHT: f32 = 52.0;
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const SIDEBAR_WIDTH: f32 = 220.0;
pub const CONTROL_HEIGHT: f32 = 28.0;
pub const ROW_HEIGHT: f32 = 28.0;

/// Inter (OFL, assets/fonts/LICENSE-inter.txt) for the UI; mono is Menlo where the OS has it,
/// since JetBrains Mono is not bundled. egui's own fonts stay as fallback.
fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontFamily};
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Inter.ttf"))),
    );
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Menlo.ttc") {
        fonts.font_data.insert("menlo".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "menlo".into());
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
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    let radius = CornerRadius::same(6);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, SURFACE, BORDER),
        (&mut v.widgets.inactive, BORDER, BORDER_STRONG),
        (&mut v.widgets.hovered, BORDER_STRONG, BORDER_STRONG),
        // egui draws keyboard focus with the active style: a blue ring keeps focus visible.
        (&mut v.widgets.active, BORDER_STRONG, BLUE),
        (&mut v.widgets.open, BORDER, BORDER_STRONG),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.corner_radius = radius;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    ctx.set_visuals(v);
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 6.0);
        s.spacing.interact_size.y = CONTROL_HEIGHT;
        s.spacing.combo_width = 120.0;
        s.animation_time = 0.14; // hover and press fades, short enough to feel instant
        use egui::{
            FontFamily::{Monospace, Proportional},
            FontId, TextStyle,
        };
        s.text_styles = [
            (TextStyle::Heading, FontId::new(15.0, Proportional)),
            (TextStyle::Body, FontId::new(13.0, Proportional)),
            (TextStyle::Button, FontId::new(12.0, Proportional)),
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

/// Flat bar (top bar, filter bar, status bar); the 1px separator comes from the panel it fills.
pub fn bar(fill: Color32, margin: Margin) -> Frame {
    Frame::new().fill(fill).inner_margin(margin)
}

/// Filter or tool bar above a list: page background, 10/16 padding, separator below.
pub fn tool_bar(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::TopBottomPanel::top(id.to_owned())
        .frame(bar(BG, Margin::symmetric(16, 10)))
        .show_separator_line(true)
        .show_inside(ui, |ui| ui.horizontal_wrapped(add));
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(12.0)
}

pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(11.0)
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().size(12.0)
}

/// Bold-looking block title (egui has one weight per face, so emphasis is size and colour).
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).strong().color(Color32::WHITE)
}

/// Toggle tag used for filters; returns true when clicked.
pub fn chip(ui: &mut egui::Ui, label: impl Into<String>, on: bool) -> bool {
    chip_tinted(ui, label, on, TAG_TEXT)
}

/// [`chip`] whose label takes `color` while off (warning and error filters).
pub fn chip_tinted(ui: &mut egui::Ui, label: impl Into<String>, on: bool, color: Color32) -> bool {
    let (fill, color) = if on { (ACCENT, Color32::WHITE) } else { (BORDER, color) };
    let b = egui::Button::new(RichText::new(label).size(11.0).color(color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4));
    compact(ui, |ui| ui.add(b)).clicked()
}

/// Static pill (read-only tag) on an optional tinted background.
pub fn tag_on(ui: &mut egui::Ui, label: impl Into<String>, color: Color32, fill: Color32) {
    let b = egui::Button::new(RichText::new(label).size(11.0).color(color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4))
        .sense(egui::Sense::hover());
    compact(ui, |ui| ui.add(b));
}

/// Tag-sized widgets: 2/8 padding and no 28px minimum, as the artifact's `.tag`.
fn compact<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
        ui.spacing_mut().interact_size.y = 20.0;
        add(ui)
    })
    .inner
}

pub fn tag(ui: &mut egui::Ui, label: impl Into<String>, color: Color32) {
    tag_on(ui, label, color, BORDER);
}

pub fn primary_button(label: &str, icon: Icon) -> egui::Button<'_> {
    egui::Button::image_and_text(
        icon.image(14.0, Color32::WHITE),
        RichText::new(label).size(12.0).color(Color32::WHITE),
    )
    .fill(ACCENT)
    .stroke(Stroke::new(1.0_f32, ACCENT))
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

/// Small filled square, the legend key of a chart series.
pub fn swatch(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 2.0, color);
}

/// Centered icon, title and explanation, for states without data.
pub fn empty_state(ui: &mut egui::Ui, title: &str, body: &str) {
    empty_state_with(ui, None, title, body);
}

pub fn empty_state_with(ui: &mut egui::Ui, icon: Option<Icon>, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 56.0).max(12.0));
        if let Some(icon) = icon {
            ui.add(icon.image(32.0, MUTED));
            ui.add_space(6.0);
        }
        ui.label(RichText::new(title).size(15.0).strong().color(Color32::WHITE));
        if !body.is_empty() {
            ui.add_space(4.0);
            ui.allocate_ui(egui::vec2(380.0_f32.min(ui.available_width()), 0.0), |ui| {
                ui.vertical_centered(|ui| ui.label(muted(body)));
            });
        }
    });
}

/// Underlined tab strip (detail panels); returns the clicked index.
pub fn tabs(ui: &mut egui::Ui, labels: &[&str], selected: usize) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (i, label) in labels.iter().enumerate() {
            let on = i == selected;
            let text = RichText::new(*label).size(12.0).color(if on { Color32::WHITE } else { MUTED });
            let r = ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(0.0, 36.0)));
            if on {
                let y = r.rect.bottom() - 1.0;
                ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0_f32, BLUE));
            }
            if r.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Muted column header row of a list, with the separator below it.
pub fn header_line(ui: &mut egui::Ui) {
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, BORDER));
}

/// Row separator drawn under the last widget of a list row.
pub fn row_line(ui: &mut egui::Ui, rect: egui::Rect) {
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, ROW_LINE));
}

/// Hugeicons (MIT, assets/icons/LICENSE-hugeicons.md), stroke baked white and tinted at draw time.
#[derive(Clone, Copy)]
pub enum Icon {
    Terminal,
    Network,
    Cpu,
    Memory,
    Performance,
    Smartphone,
    Unlink,
    Search,
    ChevronRight,
    ChevronDown,
    OpenExternal,
    Trash,
    Pause,
    Play,
    Close,
    Alert,
    Accessibility,
    Package,
    FolderOpen,
    Link,
    Check,
    Layers,
}

impl Icon {
    fn source(self) -> egui::ImageSource<'static> {
        match self {
            Self::Terminal => egui::include_image!("../../assets/icons/terminal.svg"),
            Self::Network => egui::include_image!("../../assets/icons/network.svg"),
            Self::Cpu => egui::include_image!("../../assets/icons/cpu.svg"),
            Self::Memory => egui::include_image!("../../assets/icons/memory.svg"),
            Self::Performance => egui::include_image!("../../assets/icons/performance.svg"),
            Self::Smartphone => egui::include_image!("../../assets/icons/smartphone.svg"),
            Self::Unlink => egui::include_image!("../../assets/icons/unlink.svg"),
            Self::Search => egui::include_image!("../../assets/icons/search.svg"),
            Self::ChevronRight => egui::include_image!("../../assets/icons/chevron-right.svg"),
            Self::ChevronDown => egui::include_image!("../../assets/icons/chevron-down.svg"),
            Self::OpenExternal => egui::include_image!("../../assets/icons/open-external.svg"),
            Self::Trash => egui::include_image!("../../assets/icons/trash.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Close => egui::include_image!("../../assets/icons/close.svg"),
            Self::Alert => egui::include_image!("../../assets/icons/alert.svg"),
            Self::Accessibility => egui::include_image!("../../assets/icons/accessibility.svg"),
            Self::Package => egui::include_image!("../../assets/icons/package.svg"),
            Self::FolderOpen => egui::include_image!("../../assets/icons/folder-open.svg"),
            Self::Link => egui::include_image!("../../assets/icons/link.svg"),
            Self::Check => egui::include_image!("../../assets/icons/check.svg"),
            Self::Layers => egui::include_image!("../../assets/icons/layers.svg"),
        }
    }

    pub fn image(self, size: f32, color: Color32) -> egui::Image<'static> {
        egui::Image::new(self.source()).fit_to_exact_size(egui::vec2(size, size)).tint(color)
    }
}

/// Button with a leading icon, the same size and tone as a plain button.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    ui.add(egui::Button::image_and_text(icon.image(14.0, TEXT_SOFT), RichText::new(label).size(12.0)))
}

/// Search field with a leading magnifier, as in the artifact's top bar.
pub fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    Frame::new()
        .fill(BG)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(Icon::Search.image(14.0, MUTED));
            ui.add(egui::TextEdit::singleline(text).hint_text(hint).frame(false).desired_width(width - 36.0))
        })
        .inner
}

/// Sidebar navigation row: icon, label, full width. Returns true when clicked.
pub fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time(r.id, r.hovered() && !on, 0.14);
    let fill = if on { SELECTED } else { SURFACE.gamma_multiply(t * 0.7) };
    let color = if on { Color32::WHITE } else { TEXT_SOFT.gamma_multiply(0.85 + 0.15 * t) };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5_f32, BLUE), egui::StrokeKind::Inside);
    }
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
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, label));
    r.clicked()
}

/// Settings row: label on the left, an on/off switch on the right. Clicking anywhere on the row toggles.
/// Returns true when clicked; a disabled `ui` draws it dimmed and ignores clicks.
pub fn switch(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::click());
    let enabled = ui.is_enabled();
    let t = ui.ctx().animate_bool_with_time(r.id, on, 0.12); // state indication, short and interruptible
    let dim = if enabled { 1.0 } else { 0.4 };
    let track =
        egui::Rect::from_min_size(egui::pos2(rect.right() - 32.0, rect.center().y - 9.0), egui::vec2(32.0, 18.0));
    ui.painter().rect_filled(track, CornerRadius::same(9), BORDER_STRONG.lerp_to_gamma(ACCENT, t).gamma_multiply(dim));
    let knob_x = egui::lerp((track.left() + 9.0)..=(track.right() - 9.0), t);
    ui.painter().circle_filled(egui::pos2(knob_x, track.center().y), 7.0, Color32::WHITE.gamma_multiply(dim));
    if r.has_focus() {
        ui.painter().rect_stroke(
            track.expand(2.0),
            CornerRadius::same(11),
            Stroke::new(1.5_f32, BLUE),
            egui::StrokeKind::Outside,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        TEXT.gamma_multiply(dim),
    );
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, label));
    r.clicked()
}

/// Gradient from the panel colour at the plot border to transparent inwards.
/// Every live chart fades both sides with it (ADR-0011).
pub fn edge_fade(rect: egui::Rect, solid_left: bool) -> egui::Mesh {
    let (l, r) = if solid_left { (SURFACE, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, SURFACE) };
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [(rect.left_top(), l), (rect.right_top(), r), (rect.right_bottom(), r), (rect.left_bottom(), l)]
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// Bordered card filling the area, with a centered icon, title and explanation.
pub fn empty_card(ui: &mut egui::Ui, icon: Icon, title: &str, body: &str) {
    Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
        panel().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            empty_state_with(ui, Some(icon), title, body);
        });
    });
}
