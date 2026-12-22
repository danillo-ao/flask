//! Aba "Sobre" (SPEC-0035 seção 8): identidade do Flask e o estado da atualização.
use super::application::UpdateView;
use super::domain::{AppVersion, UpdateState};
use crate::shared_kernel::theme;
use chrono::TimeZone;
use eframe::egui;

pub const DESCRIPTION: &str = "Debugger desktop para apps Flutter. Conecta ao VS Code e inspeciona o app em execução (console, requisições, CPU, memória, performance e widgets) sem exigir mudança no código do app. Nenhum dado do app inspecionado sai da sua máquina.";
pub const RESTART_WARNING: &str = "Reiniciar encerra as sessões de debug conectadas.";
pub const CHECK: &str = "Buscar atualizações";
pub const RESTART: &str = "Reiniciar agora";
/// Spoken with the "Sobre" item when its amber dot shows.
pub const NAV_HINT: &str = "versão nova instalada";

/// Name and running version of the identity block (CA-14).
pub fn identity(running: AppVersion) -> (&'static str, String) {
    ("Flask", running.to_string())
}

fn local_hhmm(ms: i64) -> String {
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(|| "--:--".into(), |t| t.format("%H:%M").to_string())
}

pub fn status_line(state: &UpdateState) -> String {
    match state {
        UpdateState::Unavailable(reason) => format!("Atualização indisponível: {reason}."),
        UpdateState::Idle => "Nenhuma busca feita nesta execução.".into(),
        UpdateState::Checking => "Buscando atualizações…".into(),
        UpdateState::UpToDate { checked_at } => {
            format!("Você está na versão mais recente. Verificado às {}.", local_hhmm(*checked_at))
        }
        UpdateState::Installing { version } => format!("Instalando a versão {version}…"),
        UpdateState::ReadyToRestart { version } => format!("Versão {version} instalada. Reinicie o Flask para usar."),
        UpdateState::Failed { reason, .. } => format!("Não foi possível atualizar: {reason}."),
    }
}

/// The block's one button.
#[derive(Debug, PartialEq, Eq)]
pub enum Button {
    Check { enabled: bool },
    Restart,
}

pub fn button(state: &UpdateState) -> Option<Button> {
    match state {
        UpdateState::Unavailable(_) => None,
        UpdateState::Checking | UpdateState::Installing { .. } => Some(Button::Check { enabled: false }),
        UpdateState::ReadyToRestart { .. } => Some(Button::Restart),
        UpdateState::Idle | UpdateState::UpToDate { .. } | UpdateState::Failed { .. } => {
            Some(Button::Check { enabled: true })
        }
    }
}

/// The amber dot on the "Sobre" item: an update installed by the check on open is seen without the tab.
pub fn needs_restart(state: &UpdateState) -> bool {
    matches!(state, UpdateState::ReadyToRestart { .. })
}

pub fn restart_warning(state: &UpdateState, sessions_connected: bool) -> Option<&'static str> {
    (needs_restart(state) && sessions_connected).then_some(RESTART_WARNING)
}

#[derive(Debug, PartialEq, Eq)]
pub enum AboutAction {
    Check,
    Restart,
}

/// Draws the tab; returns the button pressed, if any.
pub fn show(ui: &mut egui::Ui, view: &UpdateView, sessions_connected: bool) -> Option<AboutAction> {
    let mut action = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
            ui.set_max_width(720.0); // a reading measure, not the window's width
            ui.spacing_mut().item_spacing.y = 16.0;
            identity_block(ui, view.running);
            action = updates_block(ui, &view.state, sessions_connected);
        });
    });
    action
}

fn identity_block(ui: &mut egui::Ui, running: AppVersion) {
    let (name, version) = identity(running);
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.add(theme::app_icon(56.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(egui::RichText::new(name).size(20.0).strong().color(theme::HEADING));
                    ui.label(theme::mono(version).color(theme::TEXT_SOFT));
                });
                ui.add_space(4.0);
                ui.add(egui::Label::new(egui::RichText::new(DESCRIPTION).size(13.0).color(theme::TEXT)).wrap());
            });
        });
    });
}

fn updates_block(ui: &mut egui::Ui, state: &UpdateState, sessions_connected: bool) -> Option<AboutAction> {
    let mut action = None;
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title("Atualizações"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if matches!(state, UpdateState::Checking | UpdateState::Installing { .. }) {
                ui.add(egui::Spinner::new().size(12.0).color(theme::MUTED));
            }
            let color = match state {
                UpdateState::Failed { .. } => theme::RED,
                UpdateState::ReadyToRestart { .. } => theme::HEADING,
                _ => theme::TEXT_SOFT,
            };
            ui.add(egui::Label::new(egui::RichText::new(status_line(state)).size(12.0).color(color)).wrap());
        });
        let Some(button) = button(state) else { return };
        ui.add_space(12.0);
        match button {
            Button::Restart => {
                if ui.add(theme::primary_button(RESTART, theme::Icon::Check)).clicked() {
                    action = Some(AboutAction::Restart);
                }
            }
            Button::Check { enabled } => {
                if ui.add_enabled(enabled, egui::Button::new(egui::RichText::new(CHECK).size(12.0))).clicked() {
                    action = Some(AboutAction::Check);
                }
            }
        }
        if let Some(warning) = restart_warning(state, sessions_connected) {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(warning).size(12.0).color(theme::WARN));
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: AppVersion = AppVersion { major: 0, minor: 2, patch: 0 };

    #[test]
    fn spec_0035_ca_14_identity_shows_flask_the_cargo_version_and_the_description() {
        let running = AppVersion::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(identity(running), ("Flask", env!("CARGO_PKG_VERSION").to_string()));
        assert!(DESCRIPTION.starts_with("Debugger desktop para apps Flutter."));
        assert!(DESCRIPTION.ends_with("Nenhum dado do app inspecionado sai da sua máquina."));
    }

    #[test]
    fn spec_0035_ca_13_restart_warning_only_with_connected_sessions() {
        let ready = UpdateState::ReadyToRestart { version: V };
        assert_eq!(restart_warning(&ready, true), Some("Reiniciar encerra as sessões de debug conectadas."));
        assert_eq!(restart_warning(&ready, false), None);
        assert_eq!(restart_warning(&UpdateState::Idle, true), None);
    }

    #[test]
    fn spec_0035_ca_07_ready_to_restart_offers_restart_and_marks_the_nav_item() {
        let ready = UpdateState::ReadyToRestart { version: V };
        assert_eq!(button(&ready), Some(Button::Restart));
        assert!(needs_restart(&ready));
        assert_eq!(status_line(&ready), "Versão 0.2.0 instalada. Reinicie o Flask para usar.");
        for other in [UpdateState::Idle, UpdateState::Checking, UpdateState::Installing { version: V }] {
            assert!(!needs_restart(&other));
        }
    }

    #[test]
    fn spec_0035_section_8_status_lines_and_buttons() {
        let unavailable = UpdateState::Unavailable("sem permissão para escrever em /Applications".into());
        assert_eq!(
            status_line(&unavailable),
            "Atualização indisponível: sem permissão para escrever em /Applications."
        );
        assert_eq!(button(&unavailable), None);
        assert_eq!(status_line(&UpdateState::Idle), "Nenhuma busca feita nesta execução.");
        assert_eq!(button(&UpdateState::Checking), Some(Button::Check { enabled: false }));
        assert_eq!(status_line(&UpdateState::Installing { version: V }), "Instalando a versão 0.2.0…");
        assert_eq!(button(&UpdateState::Installing { version: V }), Some(Button::Check { enabled: false }));
        let up = status_line(&UpdateState::UpToDate { checked_at: 0 });
        assert!(up.starts_with("Você está na versão mais recente. Verificado às ") && up.ends_with('.'), "{up}");
        let failed = UpdateState::Failed { reason: "sem conexão com o GitHub".into(), at: 0 };
        assert_eq!(status_line(&failed), "Não foi possível atualizar: sem conexão com o GitHub.");
        assert_eq!(button(&failed), Some(Button::Check { enabled: true }));
    }
}
