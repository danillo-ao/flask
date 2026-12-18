//! Indicador de conexão com o VS Code (SPEC-0001 seção de interface).
use super::application::{BridgeStatus, BridgeVersionIssue};
use eframe::egui;

pub const CONNECTED: &str = "VS Code conectado";
pub const DISCONNECTED: &str = "VS Code não conectado";
pub const UPDATE_EXTENSION: &str = "Atualize a extensão Flask Bridge";
pub const UPDATE_FLASK: &str = "Atualize o Flask";
pub const INSTALL_EXTENSION: &str = "Instalar a extensão Flask Bridge";

/// Texto principal, link de instalação (só sem conexão) e aviso de versão.
pub fn labels(status: &BridgeStatus) -> (&'static str, Option<&'static str>, Option<&'static str>) {
    let issue = match status.version_issue {
        BridgeVersionIssue::None => None,
        BridgeVersionIssue::ExtensionOutdated => Some(UPDATE_EXTENSION),
        BridgeVersionIssue::FlaskOutdated => Some(UPDATE_FLASK),
    };
    if status.connected() { (CONNECTED, None, issue) } else { (DISCONNECTED, Some(INSTALL_EXTENSION), issue) }
}

pub fn show(ui: &mut egui::Ui, status: &BridgeStatus) {
    let (main, install, issue) = labels(status);
    let color = if status.connected() { egui::Color32::LIGHT_GREEN } else { egui::Color32::GRAY };
    ui.horizontal(|ui| {
        ui.colored_label(color, "●");
        let r = ui.label(main);
        if status.connected() {
            r.on_hover_text(status.links.iter().map(|l| l.workspace_folders.join(", ")).collect::<Vec<_>>().join("\n"));
        }
        if let Some(t) = install {
            ui.weak(t);
        }
        if let Some(t) = issue {
            ui.colored_label(egui::Color32::YELLOW, t);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contexts::bridge::application::IdeLinkInfo;

    #[test]
    fn labels_follow_connection_and_version_issue() {
        let mut s = BridgeStatus::default();
        assert_eq!(labels(&s), (DISCONNECTED, Some(INSTALL_EXTENSION), None));
        s.version_issue = BridgeVersionIssue::FlaskOutdated;
        assert_eq!(labels(&s).2, Some(UPDATE_FLASK));
        s.version_issue = BridgeVersionIssue::None;
        s.links.push(IdeLinkInfo { link_id: "l".into(), ide_name: "VS Code".into(), workspace_folders: vec![] });
        assert_eq!(labels(&s), (CONNECTED, None, None));
    }
}
