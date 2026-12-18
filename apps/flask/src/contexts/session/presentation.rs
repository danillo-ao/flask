//! Barra lateral de sessões (SPEC-0002 seção 8).
use super::application::{SessionStatus, SessionView, SessionsSnapshot};
use super::domain::BuildMode;
use crate::shared_kernel::SessionId;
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

fn status_color(s: SessionStatus) -> egui::Color32 {
    match s {
        SessionStatus::Connecting => egui::Color32::LIGHT_BLUE,
        SessionStatus::Connected => egui::Color32::LIGHT_GREEN,
        SessionStatus::Failed => egui::Color32::LIGHT_RED,
        SessionStatus::Disconnected => egui::Color32::GRAY,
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
        ui.label(EMPTY_STATE);
        return None;
    }
    for s in &snap.sessions {
        let active = snap.active_id.as_ref() == Some(&s.id);
        ui.horizontal(|ui| {
            if ui.selectable_label(active, &s.name).clicked() {
                action = Some(SidebarAction::Select(s.id.clone()));
            }
            ui.colored_label(status_color(s.status), status_label(s.status));
            if s.status == SessionStatus::Disconnected && ui.small_button("Remover").clicked() {
                action = Some(SidebarAction::Remove(s.id.clone()));
            }
        });
        if active {
            details(ui, s);
        }
    }
    action
}

fn details(ui: &mut egui::Ui, s: &SessionView) {
    ui.indent(&s.id.0, |ui| {
        if let Some(folder) = &s.workspace_folder {
            ui.label(folder);
        }
        if let Some(reason) = &s.failure_reason {
            ui.colored_label(egui::Color32::LIGHT_RED, reason);
        }
        ui.label(format!("Modo de build: {}", build_mode_label(s.build_mode)));
        ui.label(format!("Protocolo VM Service: {}", s.protocol_version.as_deref().unwrap_or("—")));
        ui.label("Isolates");
        for i in &s.isolates {
            let main = s.main_isolate.as_ref() == Some(i);
            ui.label(format!("{} {}", if main { "★" } else { "•" }, i.name));
        }
    });
}
