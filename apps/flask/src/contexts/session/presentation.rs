//! Barra lateral de sessões (SPEC-0002 seção 8) e o recolhimento do menu lateral (SPEC-0039).
use super::application::{SessionStatus, SessionView, SessionsSnapshot};
use super::domain::{BuildMode, SessionTarget};
use crate::shared_kernel::{Preferences, SessionId, theme};
use eframe::egui;

/// Whether the sidebar shows labels and app cards or icons only (SPEC-0039): an interface choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMode {
    #[default]
    Expanded,
    Collapsed,
}

impl SidebarMode {
    const SECTION: &str = "sidebar";
    const KEY: &str = "mode";

    fn as_str(self) -> &'static str {
        match self {
            Self::Expanded => "expanded",
            Self::Collapsed => "collapsed",
        }
    }

    /// Anything but "collapsed" (missing, unknown, unreadable) is the default, expanded.
    fn parse(value: Option<&str>) -> Self {
        if value == Some("collapsed") { Self::Collapsed } else { Self::Expanded }
    }

    /// The collapse progress this mode settles at.
    fn end(self) -> f32 {
        match self {
            Self::Expanded => 0.0,
            Self::Collapsed => 1.0,
        }
    }

    /// The toggle's tooltip and its name for screen readers.
    pub fn toggle_hint(self) -> &'static str {
        match self {
            Self::Expanded => "Recolher menu",
            Self::Collapsed => "Expandir menu",
        }
    }
}

/// Sidebar width for a collapse progress, 0 expanded to 1 collapsed.
pub fn sidebar_width(progress: f32) -> f32 {
    egui::lerp(theme::SIDEBAR_WIDTH..=theme::SIDEBAR_COLLAPSED_WIDTH, progress)
}

/// The sidebar's mode, kept between launches, and its width animation.
pub struct Sidebar {
    mode: SidebarMode,
    /// Where the choice is kept between launches; `None` keeps it for this run only.
    prefs: Option<Preferences>,
    /// Progress at the last toggle and when it happened (s): the width eases from there to the
    /// mode's end, so a click mid-way turns back from the current width.
    from: f32,
    since: f64,
}

impl Sidebar {
    pub fn new(prefs: Option<Preferences>) -> Self {
        let mode =
            SidebarMode::parse(prefs.as_ref().and_then(|p| p.get(SidebarMode::SECTION, SidebarMode::KEY)).as_deref());
        Self { mode, prefs, from: mode.end(), since: 0.0 } // opens at its width, without animating
    }

    pub fn mode(&self) -> SidebarMode {
        self.mode
    }

    /// Collapse progress at `now` (s): 0 expanded, 1 collapsed, exactly the end once settled.
    pub fn progress(&self, now: f64) -> f32 {
        let t = ((now - self.since) / f64::from(theme::DUR_PANEL)).clamp(0.0, 1.0) as f32;
        if t >= 1.0 { self.mode.end() } else { egui::lerp(self.from..=self.mode.end(), theme::EASE_OUT(t)) }
    }

    /// True while the width is still moving, so the caller keeps frames coming.
    pub fn is_animating(&self, now: f64) -> bool {
        now - self.since < f64::from(theme::DUR_PANEL)
    }

    /// Flips the mode at once; a failed write only means the choice is not kept (SPEC-0039 CA-05).
    pub fn toggle(&mut self, now: f64) {
        self.from = self.progress(now);
        self.since = now;
        self.mode = match self.mode {
            SidebarMode::Expanded => SidebarMode::Collapsed,
            SidebarMode::Collapsed => SidebarMode::Expanded,
        };
        if let Some(prefs) = &self.prefs {
            let _ = prefs.set(SidebarMode::SECTION, SidebarMode::KEY, self.mode.as_str());
        }
    }
}

/// The collapse toggle, an icon whose arrow points where the sidebar goes. True when pressed.
pub fn sidebar_toggle(ui: &mut egui::Ui, mode: SidebarMode) -> bool {
    let icon = match mode {
        SidebarMode::Expanded => theme::Icon::PanelLeftOpen,
        SidebarMode::Collapsed => theme::Icon::PanelLeftClose,
    };
    let hint = mode.toggle_hint();
    ui.scope(|ui| {
        // 28 pt square, its icon on the nav icons' column at either width.
        ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
        let button = egui::Button::image(icon.image(16.0, theme::TEXT_SOFT)).frame_when_inactive(false);
        let r = ui.add(button).on_hover_text(hint);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), hint));
        r.clicked()
    })
    .inner
}

pub const EMPTY_STATE: &str = "Nenhum app em execução. Rode seu app Flutter pelo VS Code (F5).";

pub fn status_label(s: SessionStatus) -> &'static str {
    match s {
        SessionStatus::Connecting => "Conectando",
        SessionStatus::Connected => "Conectada",
        SessionStatus::Failed => "Falhou",
        SessionStatus::Disconnected => "Encerrada",
    }
}

/// Pill text colour and background.
fn status_colors(s: SessionStatus) -> (egui::Color32, egui::Color32) {
    match s {
        SessionStatus::Connecting => (theme::BLUE, theme::BORDER),
        SessionStatus::Connected => (theme::GREEN, theme::GREEN_BG),
        SessionStatus::Failed => (theme::RED, theme::ERR_BG),
        SessionStatus::Disconnected => (theme::MUTED, theme::BORDER),
    }
}

pub fn build_mode_label(m: Option<BuildMode>) -> &'static str {
    match m {
        Some(BuildMode::Debug) => "debug",
        Some(BuildMode::Profile) => "profile",
        None => "—",
    }
}

/// "Pixel 8 · android · debug" with a device; "app_pedidos · debug" without (SPEC-0026).
pub fn subtitle_text(s: &SessionView) -> String {
    let mode = build_mode_label(s.build_mode);
    match &s.target.device_name {
        Some(device) => match &s.target.operating_system {
            Some(os) => format!("{device} · {os} · {mode}"),
            None => format!("{device} · {mode}"),
        },
        None => format!("{} · {mode}", s.workspace_folder.as_deref().map_or("—", folder_name)),
    }
}

/// Status bar text: "Flask X · Dart Y · Flutter Z"; only "Flask X" without an active session.
pub fn versions_line(flask: &str, target: Option<&SessionTarget>) -> String {
    let Some(t) = target else { return format!("Flask {flask}") };
    let v = |o: &Option<String>| o.clone().unwrap_or_else(|| "—".into());
    format!("Flask {flask} · Dart {} · Flutter {}", v(&t.dart_version), v(&t.flutter_version))
}

/// What the user did in the sidebar this frame.
pub enum SidebarAction {
    Select(SessionId),
    Remove(SessionId),
}

pub fn show(ui: &mut egui::Ui, snap: &SessionsSnapshot) -> Option<SidebarAction> {
    let mut action = None;
    if snap.sessions.is_empty() {
        ui.label(theme::muted("Nenhum app conectado"));
        return None;
    }
    for s in &snap.sessions {
        let active = snap.active_id.as_ref() == Some(&s.id);
        // The active app is lifted onto the panel step with a hairline; the others sit flat in the dock.
        let (fill, stroke) = if active {
            (theme::SURFACE, egui::Stroke::new(1.0_f32, theme::BORDER))
        } else {
            (egui::Color32::TRANSPARENT, egui::Stroke::NONE)
        };
        // The card's click sense must be registered before its children, or it sits on top and eats the Remove click.
        let card = egui::UiBuilder::new().sense(egui::Sense::click());
        let r = ui.scope_builder(card, |ui| {
            egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_PANEL))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                    header(ui, s, active, &mut action);
                    subtitle(ui, s);
                    if let Some(reason) = &s.failure_reason {
                        ui.add(egui::Label::new(theme::small(reason).color(theme::RED)).wrap());
                    }
                    if active {
                        details(ui, s);
                    }
                });
        });
        if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && action.is_none() {
            action = Some(SidebarAction::Select(s.id.clone()));
        }
        ui.add_space(2.0);
    }
    action
}

/// A collapsed app's tooltip and name for screen readers: "name · status", and why it failed (SPEC-0039 CA-08).
pub fn compact_hint(s: &SessionView) -> String {
    let head = format!("{} · {}", s.name, status_label(s.status));
    match &s.failure_reason {
        Some(reason) => format!("{head}\n{reason}"),
        None => head,
    }
}

/// The app list with the sidebar collapsed (SPEC-0039): one phone icon per app, a dot in its
/// status colour on the corner, the active app lifted. Clicking selects; removing needs the cards.
pub fn show_compact(ui: &mut egui::Ui, snap: &SessionsSnapshot) -> Option<SidebarAction> {
    let mut action = None;
    for s in &snap.sessions {
        let active = snap.active_id.as_ref() == Some(&s.id);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
        let t =
            ui.ctx().animate_bool_with_time_and_easing(r.id, r.hovered() && !active, theme::DUR_MICRO, theme::EASE_OUT);
        let radius = egui::CornerRadius::same(theme::RADIUS_CONTROL);
        let fill = if active { theme::SURFACE } else { theme::RAISED.gamma_multiply(t) };
        ui.painter().rect_filled(rect, radius, fill);
        if active {
            ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0_f32, theme::BORDER), egui::StrokeKind::Inside);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
        }
        // Same x as the nav icons above, so the column of icons reads as one.
        let icon_rect =
            egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
        let tint = if active { theme::HEADING } else { theme::MUTED.lerp_to_gamma(theme::TEXT, t) };
        theme::Icon::Smartphone.image(16.0, tint).paint_at(ui, icon_rect);
        // A ring of the row's own fill separates the dot from the icon's stroke.
        let dot = icon_rect.right_bottom() + egui::vec2(-1.0, -2.0);
        let ring = if active { theme::SURFACE } else { theme::WELL.lerp_to_gamma(theme::RAISED, t) };
        ui.painter().circle_filled(dot, 4.5, ring);
        ui.painter().circle_filled(dot, 3.0, status_colors(s.status).0);
        let hint = compact_hint(s);
        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, &hint));
        if r.on_hover_text(hint).clicked() {
            action = Some(SidebarAction::Select(s.id.clone()));
        }
        ui.add_space(2.0);
    }
    action
}

/// A fixed-height row; unbounded, a right-to-left layout takes all the height left.
fn row<R>(ui: &mut egui::Ui, layout: egui::Layout, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 20.0), layout, add).inner
}

/// Name on its own line, so it gets the card's width; only the remove action shares it.
fn header(ui: &mut egui::Ui, s: &SessionView, active: bool, action: &mut Option<SidebarAction>) {
    row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if s.status == SessionStatus::Disconnected {
            let remove = egui::Button::image(theme::Icon::Trash.image(14.0, theme::MUTED)).frame(false);
            if ui.add(remove).on_hover_text("Remover da lista").clicked() {
                *action = Some(SidebarAction::Remove(s.id.clone()));
            }
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let color = if active { theme::HEADING } else { theme::TEXT };
            let name = egui::RichText::new(&s.name).size(13.0).strong().color(color);
            ui.add(egui::Label::new(name).truncate().selectable(false)).on_hover_text(&s.name);
        });
    });
}

/// Project and build mode on the left, status pill on the right.
fn subtitle(ui: &mut egui::Ui, s: &SessionView) {
    row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let (color, bg) = status_colors(s.status);
        theme::tag_on(ui, status_label(s.status), color, bg);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let text = theme::small(subtitle_text(s)).color(theme::MUTED);
            let r = ui.add(egui::Label::new(text).truncate().selectable(false));
            if let Some(folder) = &s.workspace_folder {
                r.on_hover_text(folder.strip_prefix("file://").unwrap_or(folder));
            }
        });
    });
}

/// Last path segment, the project name a person recognises.
fn folder_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

/// Label/value lines on a darker inset, as the artifact's connection panel.
fn details(ui: &mut egui::Ui, s: &SessionView) {
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::WELL)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            ui.spacing_mut().interact_size.y = 14.0; // label rows, not control rows
            for (label, value) in [
                ("VM Service", &s.protocol_version),
                ("Dart", &s.target.dart_version),
                ("Flutter", &s.target.flutter_version),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::small(label).color(theme::MUTED));
                    ui.label(theme::mono(value.as_deref().unwrap_or("—")).size(11.0).color(theme::TEXT_SOFT));
                });
            }
            // Isolates flow inline and wrap only when the sidebar runs out of width.
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::small("Isolates").color(theme::MUTED));
                if s.isolates.is_empty() {
                    ui.label(theme::small("—").color(theme::TEXT_SOFT));
                }
                for i in &s.isolates {
                    ui.label(theme::mono(&i.name).size(11.0).color(theme::TEXT_SOFT));
                    if s.main_isolate.as_ref() == Some(i) {
                        ui.label(theme::small("principal").color(theme::GREEN));
                    }
                }
            });
        });
}

/// Main area while no app is selected.
pub fn empty(ui: &mut egui::Ui) {
    theme::empty_card(ui, theme::Icon::Smartphone, "Nenhum app Flutter em execução", EMPTY_STATE);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(device: Option<&str>) -> SessionView {
        SessionView {
            id: SessionId("s".into()),
            name: "app".into(),
            workspace_folder: Some("file:///Users/x/dev/app_pedidos".into()),
            status: SessionStatus::Connected,
            build_mode: Some(BuildMode::Debug),
            protocol_version: None,
            failure_reason: None,
            isolates: vec![],
            main_isolate: None,
            target: SessionTarget {
                device_name: device.map(str::to_string),
                operating_system: Some("android".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn spec_0026_ca_01_and_02_card_shows_device_or_falls_back_to_the_folder() {
        assert_eq!(subtitle_text(&view(Some("Pixel 8"))), "Pixel 8 · android · debug");
        assert_eq!(subtitle_text(&view(None)), "app_pedidos · debug");
    }

    #[test]
    fn spec_0026_ca_05_status_bar_versions_with_dashes_for_unknown() {
        let t = SessionTarget { dart_version: Some("3.5.0".into()), ..Default::default() };
        assert_eq!(versions_line("0.1.0", Some(&t)), "Flask 0.1.0 · Dart 3.5.0 · Flutter —");
        assert_eq!(versions_line("0.1.0", None), "Flask 0.1.0");
    }

    #[test]
    fn folder_name_is_last_segment() {
        assert_eq!(super::folder_name("/Users/x/dev/app_pedidos/"), "app_pedidos");
        assert_eq!(super::folder_name("app"), "app");
    }

    /// A fresh `preferences.json` path in its own temp folder; `content` is written first when given.
    fn prefs_with(name: &str, content: Option<&str>) -> (Preferences, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flask-sidebar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        if let Some(c) = content {
            std::fs::write(&path, c).unwrap();
        }
        (Preferences::new(path.clone()), path)
    }

    #[test]
    fn spec_0039_ca_01_without_preferences_the_sidebar_is_expanded() {
        let (prefs, _) = prefs_with("ca01", None);
        assert_eq!(Sidebar::new(Some(prefs)).mode(), SidebarMode::Expanded);
        assert_eq!(Sidebar::new(None).mode(), SidebarMode::Expanded);
    }

    #[test]
    fn spec_0039_ca_02_a_saved_collapse_opens_collapsed_at_its_width() {
        let (prefs, _) = prefs_with("ca02", Some(r#"{"sidebar": {"mode": "collapsed"}}"#));
        let sidebar = Sidebar::new(Some(prefs));
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
        // egui's clock starts at 0: the first frame already has the collapsed width.
        assert_eq!(sidebar_width(sidebar.progress(0.0)), theme::SIDEBAR_COLLAPSED_WIDTH);
        assert_eq!(theme::SIDEBAR_COLLAPSED_WIDTH, 56.0);
    }

    #[test]
    fn spec_0039_ca_03_invalid_or_unknown_preferences_mean_expanded() {
        for (name, content) in [("ca03-json", "{not json"), ("ca03-value", r#"{"sidebar": {"mode": "hidden"}}"#)] {
            let (prefs, _) = prefs_with(name, Some(content));
            assert_eq!(Sidebar::new(Some(prefs)).mode(), SidebarMode::Expanded, "{name}");
        }
    }

    #[test]
    fn spec_0039_ca_04_collapsing_saves_the_mode_and_keeps_other_fields() {
        let (prefs, path) = prefs_with("ca04", Some(r#"{"network": {"detail_placement": "right"}}"#));
        let mut sidebar = Sidebar::new(Some(prefs));
        sidebar.toggle(1.0);
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc["sidebar"]["mode"], "collapsed");
        assert_eq!(doc["network"]["detail_placement"], "right");
    }

    #[test]
    fn spec_0039_ca_05_a_failed_write_still_collapses() {
        let prefs = Preferences::new("/dev/null/flask/preferences.json".into());
        let mut sidebar = Sidebar::new(Some(prefs));
        sidebar.toggle(1.0);
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
    }

    #[test]
    fn spec_0039_ca_06_width_follows_the_progress_and_icons_only_wait_for_the_end() {
        assert_eq!(sidebar_width(0.0), 224.0);
        assert_eq!(sidebar_width(1.0), 56.0);
        assert_eq!(sidebar_width(0.5), 140.0);
        let mut sidebar = Sidebar::new(None);
        sidebar.toggle(10.0);
        let dur = f64::from(theme::DUR_PANEL);
        let mid = sidebar.progress(10.0 + dur / 2.0);
        assert!(0.0 < mid && mid < 1.0, "mid-way {mid}");
        assert!(sidebar.progress(10.0 + dur * 0.99) < 1.0, "the compact form waits for the very end");
        assert!(sidebar.is_animating(10.0 + dur / 2.0));
        assert_eq!(sidebar.progress(10.0 + dur), 1.0);
        assert!(!sidebar.is_animating(10.0 + dur));
        // A click mid-way turns back from the current width, without a jump.
        sidebar.toggle(10.0 + dur / 2.0);
        assert_eq!(sidebar.progress(10.0 + dur / 2.0), mid);
        assert!(sidebar.progress(10.0 + dur) < mid);
        assert_eq!(sidebar.progress(10.0 + dur * 1.5), 0.0);
    }

    #[test]
    fn spec_0039_ca_07_the_toggle_is_named_after_what_it_does() {
        assert_eq!(SidebarMode::Expanded.toggle_hint(), "Recolher menu");
        assert_eq!(SidebarMode::Collapsed.toggle_hint(), "Expandir menu");
    }

    #[test]
    fn spec_0039_ca_08_a_collapsed_app_tells_its_name_status_and_failure() {
        let mut s = view(None);
        s.name = "financee".into();
        assert_eq!(compact_hint(&s), "financee · Conectada");
        s.status = SessionStatus::Failed;
        s.failure_reason = Some("VM Service recusou a conexão".into());
        assert_eq!(compact_hint(&s), "financee · Falhou\nVM Service recusou a conexão");
    }
}
