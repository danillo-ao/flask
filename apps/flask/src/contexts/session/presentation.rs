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
        let row = egui::Frame::new()
            .fill(fill)
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 6));
        let r = row
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                // Pill first, so the name truncates in the width left over instead of running under it.
                let line = egui::vec2(ui.available_width(), 20.0); // bounded, or the layout takes all the height
                ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (color, bg) = status_colors(s.status);
                    theme::tag_on(ui, status_label(s.status), color, bg);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let name = egui::RichText::new(&s.name).size(12.0);
                        let name = if active { name.color(egui::Color32::WHITE) } else { name };
                        ui.add(egui::Label::new(name).truncate()).on_hover_text(&s.name);
                    });
                });
                let place = s.workspace_folder.as_deref().map_or("—", folder_name);
                ui.label(
                    theme::mono(format!("{place} · {}", build_mode_label(s.build_mode))).size(11.0).color(theme::MUTED),
                );
                if let Some(reason) = &s.failure_reason {
                    ui.label(theme::small(reason).color(theme::RED));
                }
                if s.status == SessionStatus::Disconnected && ui.small_button("Remover").clicked() {
                    action = Some(SidebarAction::Remove(s.id.clone()));
                }
                if active {
                    details(ui, s);
                }
            })
            .response
            .interact(egui::Sense::click());
        if r.clicked() && action.is_none() {
            action = Some(SidebarAction::Select(s.id.clone()));
        }
    }
    action
}

/// Last path segment, the project name a person recognises.
fn folder_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

fn details(ui: &mut egui::Ui, s: &SessionView) {
    ui.add_space(4.0);
    if let Some(folder) = &s.workspace_folder {
        let path = folder.strip_prefix("file://").unwrap_or(folder);
        ui.add(egui::Label::new(theme::mono(path).size(11.0).color(theme::MUTED)).truncate()).on_hover_text(path);
    }
    ui.label(theme::small(format!("Protocolo VM Service {}", s.protocol_version.as_deref().unwrap_or("—"))));
    for i in &s.isolates {
        let main = s.main_isolate.as_ref() == Some(i);
        ui.horizontal(|ui| {
            ui.label(theme::mono(&i.name).size(11.0).color(theme::TEXT_SOFT));
            if main {
                theme::tag(ui, "principal", theme::TAG_TEXT);
            }
        });
    }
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
