//! Sistema visual "Bancada" do Flask (ADR-0012): tokens e componentes pequenos usados por todos
//! os painéis. Grafite em três degraus, linhas finas, âmbar para ação, seleção e foco, azul frio
//! para o que o instrumento mediu.
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};

// Ground, deepest to highest: chrome and wells, workspace, panels, controls.
pub const WELL: Color32 = Color32::from_rgb(0x0a, 0x0d, 0x10);
pub const BG: Color32 = Color32::from_rgb(0x10, 0x13, 0x17);
pub const SURFACE: Color32 = Color32::from_rgb(0x18, 0x1c, 0x20);
pub const RAISED: Color32 = Color32::from_rgb(0x21, 0x26, 0x2a);
pub const HOVER: Color32 = Color32::from_rgb(0x29, 0x2e, 0x34);
// Hairlines; CONTROL_STROKE keeps 3:1 on every ground, for edges that identify a field.
pub const ROW_LINE: Color32 = Color32::from_rgb(0x1f, 0x23, 0x28);
pub const BORDER: Color32 = Color32::from_rgb(0x2f, 0x33, 0x38);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x4b, 0x50, 0x57);
pub const CONTROL_STROKE: Color32 = Color32::from_rgb(0x6c, 0x72, 0x7a);
// Ink.
pub const HEADING: Color32 = Color32::from_rgb(0xf3, 0xf5, 0xf8);
pub const TEXT: Color32 = Color32::from_rgb(0xde, 0xe2, 0xe5);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0xc3, 0xc8, 0xcc);
pub const TAG_TEXT: Color32 = TEXT_SOFT;
pub const MUTED: Color32 = Color32::from_rgb(0xa0, 0xa5, 0xab);
// Amber: the one primary action, the current choice, keyboard focus.
pub const ACCENT: Color32 = Color32::from_rgb(0xf7, 0xb8, 0x3d);
pub const ACCENT_INK: Color32 = Color32::from_rgb(0x20, 0x13, 0x01);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x3c, 0x2a, 0x07);
pub const FOCUS: Color32 = ACCENT;
// Cool: readings, traces, links, the selected row.
pub const BLUE: Color32 = Color32::from_rgb(0x71, 0xbf, 0xff);
pub const SELECTED: Color32 = Color32::from_rgb(0x19, 0x33, 0x48);
pub const CHART_BLUE: Color32 = Color32::from_rgb(0x53, 0xa3, 0xf2);
/// Raster series of the frame chart: ice, lighter than the UI series so the pair reads without hue.
pub const CHART_RASTER: Color32 = Color32::from_rgb(0xa3, 0xdc, 0xe7);
// Status.
pub const GREEN: Color32 = Color32::from_rgb(0x64, 0xcf, 0x80);
pub const GREEN_BG: Color32 = Color32::from_rgb(0x1a, 0x2b, 0x1d);
pub const RED: Color32 = Color32::from_rgb(0xf6, 0x6d, 0x67);
pub const ERR_BG: Color32 = Color32::from_rgb(0x3a, 0x1d, 0x1b);
pub const WARN: Color32 = Color32::from_rgb(0xf5, 0xae, 0x39);
pub const WARN_BG: Color32 = Color32::from_rgb(0x34, 0x24, 0x0c);

pub const TOP_BAR_HEIGHT: f32 = 48.0;
pub const STATUS_BAR_HEIGHT: f32 = 26.0;
pub const SIDEBAR_WIDTH: f32 = 224.0;
/// Icons only: a nav icon sits 28 pt from the left edge in both widths, so it stays put (SPEC-0039).
pub const SIDEBAR_COLLAPSED_WIDTH: f32 = 56.0;
pub const CONTROL_HEIGHT: f32 = 28.0;
pub const ROW_HEIGHT: f32 = 28.0;
/// One radius per nesting level: panel, control, chip.
pub const RADIUS_PANEL: u8 = 6;
pub const RADIUS_CONTROL: u8 = 4;
pub const RADIUS_CHIP: u8 = 3;
/// State changes (hover, switch, tab ink): short, strong ease-out, interruptible.
pub const DUR_MICRO: f32 = 0.12;
pub const DUR_SHORT: f32 = 0.16;
/// A panel changing width (the sidebar collapsing).
pub const DUR_PANEL: f32 = 0.2;
pub const EASE_OUT: fn(f32) -> f32 = egui::emath::easing::exponential_out;

const READING: &str = "reading";

/// Inter (OFL, assets/fonts/LICENSE-inter.txt) for what a person reads; SF Mono, read from the
/// system like Menlo before it, for what the instrument measured. egui's own fonts stay as fallback.
fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontFamily};
    const SF_MONO: &str = "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts";
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Inter.ttf"))),
    );
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    let mut mono = vec![];
    for (name, path) in
        [("sf-mono", format!("{SF_MONO}/SF-Mono-Regular.otf")), ("menlo", "/System/Library/Fonts/Menlo.ttc".to_owned())]
    {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
            mono.push(name.to_owned());
        }
    }
    let fallback = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let mut reading = vec![];
    if let Ok(bytes) = std::fs::read(format!("{SF_MONO}/SF-Mono-Medium.otf")) {
        fonts.font_data.insert("sf-mono-medium".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        reading.push("sf-mono-medium".to_owned());
    }
    reading.extend(mono.iter().chain(&fallback).cloned());
    fonts.families.insert(FontFamily::Name(READING.into()), reading);
    mono.extend(fallback);
    fonts.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = WELL; // text inputs
    v.code_bg_color = WELL;
    v.faint_bg_color = ROW_LINE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = SELECTED;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT); // focused text field edge and the chosen item's text
    v.text_cursor.stroke = Stroke::new(1.5_f32, ACCENT);
    v.hyperlink_color = BLUE;
    v.warn_fg_color = WARN;
    v.error_fg_color = RED;
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(RADIUS_PANEL);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(120) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(100) };
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    let radius = CornerRadius::same(RADIUS_CONTROL);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, SURFACE, BORDER),
        (&mut v.widgets.inactive, RAISED, BORDER_STRONG),
        (&mut v.widgets.hovered, HOVER, CONTROL_STROKE),
        // egui draws keyboard focus with the active style: an amber edge keeps focus visible.
        (&mut v.widgets.active, RAISED, FOCUS),
        (&mut v.widgets.open, HOVER, CONTROL_STROKE),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.corner_radius = radius;
        w.expansion = 0.0;
    }
    v.widgets.active.expansion = -0.5; // press feedback: the control sinks half a pixel
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, HEADING);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, HEADING);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, HEADING);
    ctx.set_visuals(v);
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = CONTROL_HEIGHT;
        s.spacing.combo_width = 120.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.animation_time = DUR_SHORT; // collapses and scroll-to
        use egui::{
            FontFamily::{Monospace, Proportional},
            FontId, TextStyle,
        };
        // 11 · 12 · 13 · 15 · 18: a 1.15 step, body at 13 as macOS sets it.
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

/// Block on the workspace: one step up, a hairline edge, the base of every content block.
pub fn panel() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(Margin::same(16))
}

/// Widest a page of text and controls gets, however wide the window is.
const READING_COLUMN: f32 = 680.0;

/// A scrolling page in one centred column of reading width ("Sobre", "Configurações").
pub fn reading_column(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { left: 24, right: 24, top: 32, bottom: 24 }).show(ui, |ui| {
            let width = ui.available_width().min(READING_COLUMN);
            let gap = ui.spacing().item_spacing.x;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space((ui.available_width() - width) / 2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.set_width(width);
                    add(ui);
                });
            });
        });
    });
}

/// Hairline across a panel, between two of its blocks.
pub fn seam(ui: &egui::Ui) {
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, BORDER));
}

/// One panel cut into cells by hairline seams, never cards side by side; `weights` sets each
/// cell's share of the width. With `fill`, the cells take the height left in the parent.
pub fn seamed(ui: &mut egui::Ui, weights: &[f32], fill: bool, mut cell: impl FnMut(&mut egui::Ui, usize)) {
    panel().inner_margin(Margin::ZERO).show(ui, |ui| {
        let total: f32 = weights.iter().sum();
        let (w, h) = (ui.available_width(), if fill { ui.available_height() } else { 0.0 });
        let mut seams = vec![];
        let gap = ui.spacing().item_spacing.x;
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, weight) in weights.iter().enumerate() {
                seams.push(ui.cursor().left());
                ui.allocate_ui_with_layout(
                    egui::vec2(w * weight / total, h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        Frame::new().inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = gap; // cells lay out with the normal gap
                            ui.set_width(ui.available_width());
                            if fill {
                                ui.set_min_height(ui.available_height());
                            }
                            cell(ui, i);
                        });
                    },
                );
            }
        });
        for x in seams.into_iter().skip(1) {
            ui.painter().vline(x, row.response.rect.y_range(), Stroke::new(1.0_f32, BORDER));
        }
    });
}

/// Sunk block for what was read off the app (a body, a layout box): the deepest step.
pub fn well() -> Frame {
    Frame::new()
        .fill(WELL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(12, 10))
}

/// Flat bar (top bar, filter bar, status bar); the 1px separator comes from the panel it fills.
pub fn bar(fill: Color32, margin: Margin) -> Frame {
    Frame::new().fill(fill).inner_margin(margin)
}

/// Filter or tool bar above a list: the control strip, one step up from the workspace.
pub fn tool_bar(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::TopBottomPanel::top(id.to_owned())
        .frame(bar(SURFACE, Margin::symmetric(16, 10)))
        .show_separator_line(true)
        .show_inside(ui, |ui| {
            // A control that does not fit moves to the next row whole; its text never wraps.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.horizontal_wrapped(add)
        });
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

/// A measured value set large in the instrument face: the figure a screen is read for.
pub fn reading(text: impl Into<String>) -> RichText {
    RichText::new(text).family(egui::FontFamily::Name(READING.into())).size(22.0).color(HEADING)
}

/// Block title (egui has one weight per face, so emphasis is size and colour).
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).strong().color(HEADING)
}

/// Toggle chip used for filters; returns true when clicked.
pub fn chip(ui: &mut egui::Ui, label: impl Into<String>, on: bool) -> bool {
    chip_tinted(ui, label, on, TAG_TEXT)
}

/// [`chip`] whose label takes `color` while off (warning and error filters).
/// On: the selection tint, like a chosen row. Off: a hairline that brightens on hover.
pub fn chip_tinted(ui: &mut egui::Ui, label: impl Into<String>, on: bool, color: Color32) -> bool {
    let b = if on {
        egui::Button::new(RichText::new(label).size(11.0).color(HEADING))
            .fill(SELECTED)
            .stroke(Stroke::new(1.0_f32, BLUE.gamma_multiply(0.4)))
    } else {
        egui::Button::new(RichText::new(label).size(11.0).color(color)).fill(Color32::TRANSPARENT)
    };
    compact(ui, |ui| ui.add(b.corner_radius(CornerRadius::same(RADIUS_CHIP)))).clicked()
}

/// Static pill (read-only tag) on an optional tinted background.
pub fn tag_on(ui: &mut egui::Ui, label: impl Into<String>, color: Color32, fill: Color32) {
    pill(ui, label, color, fill, Stroke::NONE);
}

fn pill(ui: &mut egui::Ui, label: impl Into<String>, color: Color32, fill: Color32, stroke: Stroke) {
    let b = egui::Button::new(RichText::new(label).size(11.0).color(color))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(RADIUS_CHIP))
        .sense(egui::Sense::hover());
    compact(ui, |ui| ui.add(b));
}

/// Tag-sized widgets: 2/8 padding and no 28px minimum, as the artifact's `.tag`.
fn compact<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // Style swapped in place, not via `ui.scope`: a scope is sized after placement, so a wrapping row never wraps it.
    let saved = ui.style().clone();
    let style = ui.style_mut();
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.interact_size.y = 20.0;
    // A tag is one line: in a wrapping row it moves down whole instead of breaking per letter.
    style.wrap_mode = Some(egui::TextWrapMode::Extend);
    let r = add(ui);
    ui.set_style(saved);
    r
}

/// Read-only tag: a hairline outline, the label in `color`.
pub fn tag(ui: &mut egui::Ui, label: impl Into<String>, color: Color32) {
    pill(ui, label, color, Color32::TRANSPARENT, Stroke::new(1.0_f32, BORDER_STRONG));
}

/// The one primary action of a screen: amber fill, dark ink.
pub fn primary_button(label: &str, icon: Icon) -> egui::Button<'_> {
    egui::Button::image_and_text(icon.image(14.0, ACCENT_INK), RichText::new(label).size(12.0).color(ACCENT_INK))
        .fill(ACCENT)
        .stroke(Stroke::new(1.0_f32, ACCENT))
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, color);
}

/// Small filled square, the legend key of a chart series.
pub fn swatch(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().rect_filled(r.shrink(1.0), 2.0, color);
}

/// Centered icon, title and explanation, for states without data.
pub fn empty_state(ui: &mut egui::Ui, title: &str, body: &str) {
    empty_state_with(ui, None, title, body);
}

/// The icon sits in a sunk socket, the same well the data will fill.
pub fn empty_state_with(ui: &mut egui::Ui, icon: Option<Icon>, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 64.0).max(12.0));
        if let Some(icon) = icon {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(10),
                WELL,
                Stroke::new(1.0_f32, BORDER),
                egui::StrokeKind::Inside,
            );
            icon.image(22.0, MUTED).paint_at(ui, egui::Rect::from_center_size(rect.center(), egui::vec2(22.0, 22.0)));
            ui.add_space(12.0);
        }
        ui.label(RichText::new(title).size(15.0).strong().color(HEADING));
        if !body.is_empty() {
            ui.add_space(4.0);
            ui.allocate_ui(egui::vec2(380.0_f32.min(ui.available_width()), 0.0), |ui| {
                ui.vertical_centered(|ui| ui.label(muted(body)));
            });
        }
    });
}

/// Tab strip with an amber ink line that slides to the chosen tab; returns the clicked index.
pub fn tabs(ui: &mut egui::Ui, labels: &[&str], selected: usize) -> Option<usize> {
    tabs_beside(ui, labels, selected, 0.0)
}

/// [`tabs`] leaving the last `reserve` points of the first row free for controls the caller draws there.
pub fn tabs_beside(ui: &mut egui::Ui, labels: &[&str], selected: usize, reserve: f32) -> Option<usize> {
    let mut clicked = None;
    let mut target = None;
    // Wraps onto more rows when the labels do not fit; the ink sits under the selected tab's own row.
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(20.0, 0.0);
        let first_row_end = ui.max_rect().right() - reserve;
        let mut first_row = reserve > 0.0;
        for (i, label) in labels.iter().enumerate() {
            let on = i == selected;
            let text = RichText::new(*label).size(12.0).color(if on { HEADING } else { MUTED });
            if first_row && i > 0 {
                let galley = egui::WidgetText::from(text.clone()).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Button,
                );
                if ui.cursor().min.x + galley.size().x > first_row_end {
                    ui.end_row();
                    first_row = false;
                }
            }
            let r = ui.add(egui::Button::new(text).frame(false).min_size(egui::vec2(0.0, 36.0)));
            if on {
                target = Some(r.rect);
            }
            if r.clicked() {
                clicked = Some(i);
            }
        }
    });
    if let Some(to) = target {
        let x = slide(ui, row.response.id.with(labels), to.x_range());
        ui.painter().hline(x, to.bottom() - 1.0, Stroke::new(2.0_f32, ACCENT));
    }
    clicked
}

/// Eases a horizontal span toward `to` over [`DUR_SHORT`]; a retarget starts from where it is.
fn slide(ui: &egui::Ui, id: egui::Id, to: egui::Rangef) -> egui::Rangef {
    type Slide = (egui::Rangef, egui::Rangef, f64); // from, to, start time
    let now = ui.input(|i| i.time);
    let at = |(from, to, start): Slide| {
        let k = EASE_OUT(((now - start) as f32 / DUR_SHORT).clamp(0.0, 1.0));
        (egui::Rangef::new(egui::lerp(from.min..=to.min, k), egui::lerp(from.max..=to.max, k)), k)
    };
    let mut state: Slide = ui.data(|d| d.get_temp(id)).unwrap_or((to, to, 0.0));
    if state.1 != to {
        state = (at(state).0, to, now);
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    let (x, k) = at(state);
    if k < 1.0 {
        ui.ctx().request_repaint();
    }
    x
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

/// Fixed-size table cell. Text sits left and truncates (full text on hover); numbers sit right so their
/// digits line up down the column. A 12px gutter keeps a cut-off name clear of the next column.
pub fn cell(
    ui: &mut egui::Ui,
    size: impl Into<egui::Vec2>,
    text: impl Into<egui::WidgetText>,
    numeric: bool,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(size.into(), egui::Sense::hover());
    let (inner, layout) = if numeric {
        (rect.with_min_x(rect.left() + 12.0), egui::Layout::right_to_left(egui::Align::Center))
    } else {
        (rect.with_max_x(rect.right() - 12.0), egui::Layout::left_to_right(egui::Align::Center))
    };
    ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout)).add(egui::Label::new(text).truncate());
    r
}

/// Clickable table row: selection and hover paint behind the cells, the hairline under them, and the
/// focus ring around the row when reached by keyboard.
pub fn table_row(ui: &mut egui::Ui, id: egui::Id, selected: bool, cells: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let bg = ui.painter().add(egui::Shape::Noop);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        cells(ui);
    });
    let rect = row.response.rect.with_max_x(ui.max_rect().right());
    let r = ui.interact(rect, id, egui::Sense::click());
    let fill = if selected {
        SELECTED
    } else if r.hovered() {
        RAISED
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().set(bg, egui::Shape::rect_filled(rect, 0.0, fill));
    row_line(ui, rect);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.5_f32, FOCUS), egui::StrokeKind::Inside);
    }
    r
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
    LayoutBottom,
    LayoutRight,
    Info,
    /// Three stacked servers (Hugeicons "server-stack-03"): a base URL group (SPEC-0038).
    ServerStack,
    /// Panel with an arrow pointing left (Hugeicons names it "open").
    PanelLeftOpen,
    /// Panel with an arrow pointing right (Hugeicons names it "close").
    PanelLeftClose,
    /// Chevrons up and down: a control that opens a list to choose from (SPEC-0040).
    UnfoldMore,
    /// Gear (Hugeicons "settings-01"): the "Configurações" tab (SPEC-0041).
    Settings,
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
            Self::LayoutBottom => egui::include_image!("../../assets/icons/layout-bottom.svg"),
            Self::LayoutRight => egui::include_image!("../../assets/icons/layout-right.svg"),
            Self::Info => egui::include_image!("../../assets/icons/information-circle.svg"),
            Self::ServerStack => egui::include_image!("../../assets/icons/server-stack-03.svg"),
            Self::PanelLeftOpen => egui::include_image!("../../assets/icons/panel-left-open.svg"),
            Self::PanelLeftClose => egui::include_image!("../../assets/icons/panel-left-close.svg"),
            Self::UnfoldMore => egui::include_image!("../../assets/icons/unfold-more.svg"),
            Self::Settings => egui::include_image!("../../assets/icons/settings-01.svg"),
        }
    }

    pub fn image(self, size: f32, color: Color32) -> egui::Image<'static> {
        egui::Image::new(self.source()).fit_to_exact_size(egui::vec2(size, size)).tint(color)
    }
}

pub const APP_ICON: &[u8] = include_bytes!("../../assets/app-icon.png");

/// The app icon, mipmapped so it stays crisp below its pixel size.
pub fn app_icon(size: f32) -> egui::Image<'static> {
    let source = egui::ImageSource::Bytes { uri: "bytes://app-icon.png".into(), bytes: APP_ICON.into() };
    let mipmapped =
        egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    egui::Image::new(source).fit_to_exact_size(egui::vec2(size, size)).texture_options(mipmapped)
}

/// Button with a leading icon, the same size and tone as a plain button.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    ui.add(egui::Button::image_and_text(icon.image(14.0, TEXT_SOFT), RichText::new(label).size(12.0)))
}

/// Icon-only button for one option of a small set; the current option is marked like a selected chip.
/// The hint is its tooltip and its name for screen readers.
pub fn icon_toggle(ui: &mut egui::Ui, icon: Icon, hint: &str, on: bool) -> egui::Response {
    let image = icon.image(14.0, if on { HEADING } else { TEXT_SOFT });
    let button = egui::Button::image(image)
        .min_size(egui::vec2(28.0, 28.0))
        .fill(if on { SELECTED } else { Color32::TRANSPARENT })
        .stroke(if on { Stroke::new(1.0_f32, BLUE.gamma_multiply(0.4)) } else { Stroke::NONE });
    let r = ui.add(button).on_hover_text(hint);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), on, hint));
    r
}

/// Search field with a leading magnifier, sunk into the well; its edge turns amber while typing.
pub fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let inner = Frame::new()
        .fill(WELL)
        .stroke(Stroke::new(1.0_f32, CONTROL_STROKE))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(Icon::Search.image(14.0, MUTED));
            ui.add(egui::TextEdit::singleline(text).hint_text(hint).frame(false).desired_width(width - 36.0))
        });
    if inner.inner.has_focus() {
        let r = CornerRadius::same(RADIUS_CONTROL);
        ui.painter().rect_stroke(inner.response.rect, r, Stroke::new(1.0_f32, FOCUS), egui::StrokeKind::Inside);
    }
    inner.inner
}

/// What a nav row is called for screen readers and, with the sidebar collapsed, on hover:
/// the label, then the badge's text when there is one (SPEC-0039 CA-09).
pub fn nav_hint(label: &str, badge: Option<&str>) -> String {
    badge.map_or_else(|| label.to_string(), |b| format!("{label}, {b}"))
}

/// Sidebar navigation row: icon, label, full width. The current row is lifted, its icon amber and
/// marked by an amber bar on the left edge. `badge` puts an amber dot at the right end, its text
/// spoken with the label and shown on hover. `collapse` is the sidebar's collapse progress
/// (SPEC-0039): the label fades as the edge covers it, and at 1 the row is its icon alone, the
/// label on hover and the dot on the icon's corner. Returns true when clicked.
pub fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, on: bool, badge: Option<&str>, collapse: f32) -> bool {
    let compact = collapse >= 1.0;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time_and_easing(r.id, r.hovered() && !on, DUR_MICRO, EASE_OUT);
    let radius = CornerRadius::same(RADIUS_CONTROL);
    let fill = if on { SURFACE } else { RAISED.gamma_multiply(t) };
    ui.painter().rect_filled(rect, radius, fill);
    if on {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + 7.0),
            egui::pos2(rect.left() + 2.0, rect.bottom() - 7.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(1), ACCENT);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5_f32, FOCUS), egui::StrokeKind::Inside);
    }
    let (icon_color, color) =
        if on { (ACCENT, HEADING) } else { (MUTED.lerp_to_gamma(TEXT, t), TEXT_SOFT.lerp_to_gamma(TEXT, t)) };
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
    icon.image(16.0, icon_color).paint_at(ui, icon_rect);
    if !compact {
        // Clipped to the row, so a label the moving edge covers never spills past the row's fill.
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).text(
            egui::pos2(rect.left() + 38.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.0),
            color.gamma_multiply(1.0 - collapse),
        );
    }
    // State indication, rare: a short fade in, interrupted cleanly if the state flips back.
    let shown = ui.ctx().animate_bool_with_time_and_easing(r.id.with("badge"), badge.is_some(), DUR_SHORT, EASE_OUT);
    if shown > 0.0 {
        let dot = if compact {
            icon_rect.right_top() + egui::vec2(-1.0, 2.0)
        } else {
            // While the edge closes in, the dot is covered by it rather than sliding over the icon.
            egui::pos2((rect.right() - 14.0).max(icon_rect.right() + 8.0), rect.center().y)
        };
        ui.painter().circle_filled(dot, 3.5, ACCENT.gamma_multiply(shown));
    }
    let spoken = nav_hint(label, badge);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &spoken));
    let r = match badge {
        _ if compact => r.on_hover_text(spoken),
        Some(b) => r.on_hover_text(b),
        None => r,
    };
    r.clicked()
}

/// One option of an exclusive set, the current one with an amber dot; the description under it is
/// part of the target but not a second stop for Tab. Returns true when pressed.
pub fn radio(ui: &mut egui::Ui, on: bool, label: &str, description: &str) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().icon_spacing = 8.0;
        ui.spacing_mut().interact_size.y = 20.0; // the description sits right under its label
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke.color = CONTROL_STROKE; // the ring alone identifies the control
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke.color = ACCENT; // the dot; the label has its own ink
        }
        let text = RichText::new(label).size(13.0).color(if on { HEADING } else { TEXT });
        let mut pressed = ui.radio(on, text).clicked();
        ui.horizontal_top(|ui| {
            ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
            let text = RichText::new(description).size(12.0).line_height(Some(18.0)).color(MUTED);
            let line = egui::Label::new(text).wrap().selectable(false).sense(egui::Sense::CLICK);
            pressed |= ui.add(line).clicked();
        });
        pressed
    })
    .inner
}

const SEGMENT_PAD: f32 = 12.0;
const SEGMENT_GAP: f32 = 2.0;
const SEGMENT_HEIGHT: f32 = 26.0;
/// Hairline plus the well around the segments, on each side.
const SEGMENTED_EDGE: f32 = 3.0;

fn segment_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter().layout_no_wrap(label.to_owned(), font, TEXT).size().x.ceil() + 2.0 * SEGMENT_PAD
}

/// Width [`segmented`] takes, for a row that places it against the right edge.
pub fn segmented_width<T>(ui: &egui::Ui, options: &[(T, &str)]) -> f32 {
    let gaps = SEGMENT_GAP * options.len().saturating_sub(1) as f32;
    options.iter().map(|(_, label)| segment_width(ui, label)).sum::<f32>() + gaps + 2.0 * SEGMENTED_EDGE
}

/// Short exclusive options side by side in a well, the current one raised with the selection tint and
/// an outline. Returns the option pressed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut egui::Ui, options: &[(T, &str)], current: T) -> Option<T> {
    let mut pressed = None;
    let frame = Frame::new()
        .fill(WELL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(Margin::same(2));
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SEGMENT_GAP;
            ui.spacing_mut().interact_size.y = SEGMENT_HEIGHT; // the row is no taller than its segments
            for &(value, label) in options {
                let on = value == current;
                let width = segment_width(ui, label);
                let r = ui
                    .scope(|ui| {
                        // Not `Button::fill`/`stroke`: those would also hide the amber focus edge.
                        let w = &mut ui.visuals_mut().widgets;
                        let edge = if on { Stroke::new(1.0_f32, BLUE.gamma_multiply(0.4)) } else { Stroke::NONE };
                        w.inactive.bg_stroke = edge;
                        w.hovered.bg_stroke = edge;
                        w.inactive.weak_bg_fill = if on { SELECTED } else { Color32::TRANSPARENT };
                        if on {
                            w.hovered.weak_bg_fill = SELECTED;
                            w.active.weak_bg_fill = SELECTED;
                        }
                        let text = RichText::new(label).color(if on { HEADING } else { TEXT_SOFT });
                        ui.add_sized([width, SEGMENT_HEIGHT], egui::Button::new(text))
                    })
                    .inner;
                r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, label));
                if r.clicked() {
                    pressed = Some(value);
                }
            }
        });
    });
    pressed
}

/// Settings row: label on the left, an on/off switch on the right. Clicking anywhere on the row toggles.
/// Returns true when clicked; a disabled `ui` draws it dimmed and ignores clicks.
pub fn switch(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::click());
    let enabled = ui.is_enabled();
    // State indication: short, eased and interruptible.
    let t = ui.ctx().animate_bool_with_time_and_easing(r.id, on, DUR_SHORT, EASE_OUT);
    let dim = if enabled { 1.0 } else { 0.4 };
    let track =
        egui::Rect::from_min_size(egui::pos2(rect.right() - 30.0, rect.center().y - 8.0), egui::vec2(30.0, 16.0));
    ui.painter().rect_filled(track, CornerRadius::same(8), BORDER_STRONG.lerp_to_gamma(ACCENT, t).gamma_multiply(dim));
    let knob_x = egui::lerp((track.left() + 8.0)..=(track.right() - 8.0), t);
    ui.painter().circle_filled(
        egui::pos2(knob_x, track.center().y),
        6.0,
        TEXT.lerp_to_gamma(ACCENT_INK, t).gamma_multiply(dim),
    );
    if r.has_focus() {
        ui.painter().rect_stroke(
            track.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(1.5_f32, FOCUS),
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

/// Bordered panel filling the area, with a centered icon, title and explanation.
pub fn empty_card(ui: &mut egui::Ui, icon: Icon, title: &str, body: &str) {
    Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
        panel().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            empty_state_with(ui, Some(icon), title, body);
        });
    });
}
