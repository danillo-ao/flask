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

fn status_color(s: SessionStatus) -> egui::Color32 {
    match s {
        SessionStatus::Connecting => theme::BLUE,
        SessionStatus::Connected => theme::GREEN,
        SessionStatus::Failed => theme::RED,
        SessionStatus::Disconnected => theme::MUTED,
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
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(theme::muted("Nenhum app conectado"));
        });
        return None;
    }
    for s in &snap.sessions {
        let active = snap.active_id.as_ref() == Some(&s.id);
        let fill = if active { theme::SELECTED } else { egui::Color32::TRANSPARENT };
        let row = egui::Frame::new()
            .fill(fill)
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 6));
        let r = row
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::dot(ui, status_color(s.status));
                    ui.label(egui::RichText::new(&s.name).color(if active {
                        egui::Color32::WHITE
                    } else {
                        theme::TEXT_SOFT
                    }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if s.status == SessionStatus::Disconnected && ui.small_button("Remover").clicked() {
                            action = Some(SidebarAction::Remove(s.id.clone()));
                        }
                        ui.label(theme::muted(status_label(s.status)));
                    });
                });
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

fn details(ui: &mut egui::Ui, s: &SessionView) {
    if let Some(folder) = &s.workspace_folder {
        ui.label(theme::mono(folder).color(theme::MUTED));
    }
    if let Some(reason) = &s.failure_reason {
        ui.colored_label(theme::RED, reason);
    }
    ui.label(theme::muted(format!("Modo de build: {}", build_mode_label(s.build_mode))));
    ui.label(theme::muted(format!("Protocolo VM Service: {}", s.protocol_version.as_deref().unwrap_or("—"))));
    ui.label(theme::muted("Isolates"));
    for i in &s.isolates {
        let main = s.main_isolate.as_ref() == Some(i);
        ui.label(theme::mono(format!("{} {}", if main { "★" } else { "•" }, i.name)));
    }
}
