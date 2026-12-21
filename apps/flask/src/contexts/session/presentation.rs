//! Barra lateral de sessões (SPEC-0002 seção 8).
use super::application::{SessionStatus, SessionView, SessionsSnapshot};
use super::domain::BuildMode;
use crate::shared_kernel::{SessionId, theme};
use eframe::egui;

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
        let fill = if active { theme::SELECTED } else { egui::Color32::TRANSPARENT };
        // The card's click sense must be registered before its children, or it sits on top and eats the Remove click.
        let card = egui::UiBuilder::new().sense(egui::Sense::click());
        let r = ui.scope_builder(card, |ui| {
            egui::Frame::new()
                .fill(fill)
                .corner_radius(egui::CornerRadius::same(8))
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
            let color = if active { egui::Color32::WHITE } else { theme::TEXT };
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
            let place = s.workspace_folder.as_deref().map_or("—", folder_name);
            let text = theme::small(format!("{place} · {}", build_mode_label(s.build_mode))).color(theme::MUTED);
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
        .fill(theme::BG.gamma_multiply(0.6))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 3.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::small("VM Service").color(theme::MUTED));
                ui.label(theme::small(s.protocol_version.as_deref().unwrap_or("—")).color(theme::TEXT_SOFT));
            });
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
    #[test]
    fn folder_name_is_last_segment() {
        assert_eq!(super::folder_name("/Users/x/dev/app_pedidos/"), "app_pedidos");
        assert_eq!(super::folder_name("app"), "app");
    }
}
