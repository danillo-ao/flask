//! Indicador de conexão com o VS Code (SPEC-0001 seção de interface).
use super::application::{BridgeStatus, BridgeVersionIssue};
use crate::shared_kernel::theme;
use eframe::egui;

pub const CONNECTED: &str = "VS Code conectado";
pub const DISCONNECTED: &str = "VS Code não conectado";
pub const UPDATE_EXTENSION: &str = "Atualize a extensão Flask Bridge";
pub const UPDATE_FLASK: &str = "Atualize o Flask";
pub const INSTALL_EXTENSION: &str = "Instalar a extensão Flask Bridge";
const NOT_LINKED_TITLE: &str = "VS Code não está conectado";
const NOT_LINKED_BODY: &str = "O Flask recebe as sessões de debug pela extensão Flask Bridge. Sem ela, não há console, requisições nem abertura de arquivos no editor.";
const HOW_TO_CONNECT: [&str; 3] = [
    "Abra o VS Code na pasta do projeto Flutter.",
    "Instale ou ative a extensão Flask Bridge.",
    "Rode o app pelo VS Code (F5).",
];

/// Texto principal, link de instalação (só sem conexão) e aviso de versão.
pub fn labels(status: &BridgeStatus) -> (&'static str, Option<&'static str>, Option<&'static str>) {
    let issue = match status.version_issue {
        BridgeVersionIssue::None => None,
        BridgeVersionIssue::ExtensionOutdated => Some(UPDATE_EXTENSION),
        BridgeVersionIssue::FlaskOutdated => Some(UPDATE_FLASK),
    };
    if status.connected() { (CONNECTED, None, issue) } else { (DISCONNECTED, Some(INSTALL_EXTENSION), issue) }
}

/// Status bar items; the caller lays them out in a row.
pub fn show(ui: &mut egui::Ui, status: &BridgeStatus) {
    let (main, install, issue) = labels(status);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        theme::dot(ui, if status.connected() { theme::GREEN } else { theme::RED });
        let r = ui.label(theme::small(main).color(if status.connected() { theme::TEXT_SOFT } else { theme::RED }));
        if status.connected() {
            r.on_hover_text(status.links.iter().map(|l| l.workspace_folders.join(", ")).collect::<Vec<_>>().join("\n"));
        }
    });
    if let Some(t) = install {
        ui.label(theme::small(t));
    }
    if let Some(t) = issue {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(theme::Icon::Alert.image(13.0, theme::WARN));
            ui.label(theme::small(t).color(theme::WARN));
        });
    }
}

/// Main area while no VS Code window is linked: what is missing and how to fix it.
pub fn disconnected(ui: &mut egui::Ui) {
    egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        let gap = 12.0;
        let (w, h) = (ui.available_width(), ui.available_height());
        let left = (w - gap) * 1.6 / 2.6;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui(egui::vec2(left, h), |ui| {
                theme::panel().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    theme::empty_state_with(ui, Some(theme::Icon::Unlink), NOT_LINKED_TITLE, NOT_LINKED_BODY);
                });
            });
            ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                theme::panel().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.label(theme::title("Como conectar"));
                    ui.add_space(4.0);
                    for (i, step) in HOW_TO_CONNECT.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::muted(format!("{}.", i + 1)));
                            ui.label(egui::RichText::new(*step).size(12.0));
                        });
                    }
                });
            });
        });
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
