//! Indicador de conexão com o VS Code (SPEC-0001) e tela "VS Code Bridge" (SPEC-0023).
use super::application::{BridgeStatus, BridgeVersionIssue, IdeLinkInfo, LaunchView};
use super::domain::{ProjectKind, WorkspaceProject};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::time::Duration;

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

const RESTART_WARNING: &str = "As janelas do VS Code vão reconectar sozinhas e as ferramentas recomeçam a coleta.";
const UNKNOWN_EXTENSION: &str = "versão da extensão desconhecida";

/// "há N s", "há N min".
pub fn ago(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 { format!("há {s} s") } else { format!("há {} min", s / 60) }
}

pub fn latency_label(ms: i64) -> String {
    format!("Latência {ms} ms")
}

/// "VS Code 1.96 · extensão 0.2.0", or the unknown-version text for old extensions (SPEC-0023 CA-09).
pub fn versions_label(link: &IdeLinkInfo) -> String {
    let ide = format!("{} {}", link.ide_name, link.ide_version);
    match &link.extension_version {
        Some(v) => format!("{} · extensão {v}", ide.trim()),
        None => format!("{} · {UNKNOWN_EXTENSION}", ide.trim()),
    }
}

/// Card title: connected, or how long it has been silent.
pub fn state_label(link: &IdeLinkInfo) -> String {
    if link.responsive { "Conectado ao VS Code".into() } else { format!("Sem resposta {}", ago(link.silent_for)) }
}

fn start_time(ms: i64) -> String {
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(|| "--:--".into(), |t| t.format("%H:%M").to_string())
}

/// Status bar items; the caller lays them out in a row. Shows the latency of
/// the link that owns `active` (SPEC-0023).
pub fn show(ui: &mut egui::Ui, status: &BridgeStatus, active: Option<&SessionId>) {
    let (main, install, issue) = labels(status);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        theme::dot(ui, if status.connected() { theme::GREEN } else { theme::RED });
        let r = ui.label(theme::small(main).color(if status.connected() { theme::TEXT_SOFT } else { theme::RED }));
        if status.connected() {
            r.on_hover_text(status.links.iter().map(|l| l.workspace_folders.join(", ")).collect::<Vec<_>>().join("\n"));
        }
    });
    if let Some(ms) = active.and_then(|id| status.link_of(id)).and_then(|l| l.latency_ms) {
        ui.label(theme::small(latency_label(ms)));
    }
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

/// What the user asked for on the "VS Code Bridge" screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeAction {
    TestConnection,
    Restart,
    Disconnect(String),
}

/// "VS Code Bridge" screen (SPEC-0023): one card per link, actions, how to connect, recent sessions.
#[derive(Default)]
pub struct BridgePanel {
    confirm_restart: bool,
}

impl BridgePanel {
    pub fn show(&mut self, ui: &mut egui::Ui, status: &BridgeStatus) -> Option<BridgeAction> {
        let mut action = None;
        theme::tool_bar(ui, "bridge_tools", |ui| {
            ui.label(theme::muted(format!("{} janela(s) vinculada(s)", status.links.len())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::primary_button("Testar conexão", theme::Icon::Check)).clicked() {
                    action = Some(BridgeAction::TestConnection);
                }
                if ui.button("Reiniciar bridge").clicked() {
                    self.confirm_restart = true;
                }
            });
        });
        if self.confirm_restart {
            action = self.restart_dialog(ui).or(action);
        }
        if status.links.is_empty() {
            disconnected(ui);
            return action;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 16.0;
                for link in &status.links {
                    if link_card(ui, link) {
                        action = Some(BridgeAction::Disconnect(link.link_id.clone()));
                    }
                }
                ui.columns(2, |cols| {
                    theme::panel().show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        how_to_connect(ui);
                    });
                    theme::panel().show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        recent_sessions(ui, status);
                    });
                });
            });
        });
        action
    }

    fn restart_dialog(&mut self, ui: &mut egui::Ui) -> Option<BridgeAction> {
        let mut action = None;
        let modal = egui::Modal::new(egui::Id::new("bridge_restart")).show(ui.ctx(), |ui| {
            ui.set_width(360.0);
            ui.label(theme::title("Reiniciar a bridge?"));
            ui.add_space(4.0);
            ui.label(theme::muted(RESTART_WARNING));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button("Reiniciar", theme::Icon::Check)).clicked() {
                    action = Some(BridgeAction::Restart);
                    self.confirm_restart = false;
                }
                if ui.button("Cancelar").clicked() {
                    self.confirm_restart = false;
                }
            });
        });
        if modal.should_close() {
            self.confirm_restart = false;
        }
        action
    }
}

/// One link; returns true when "Desconectar" is clicked.
fn link_card(ui: &mut egui::Ui, link: &IdeLinkInfo) -> bool {
    let (color, frame) = if link.responsive {
        (theme::GREEN, theme::panel())
    } else {
        (theme::WARN, theme::panel().fill(theme::WARN_BG).stroke(egui::Stroke::new(1.0_f32, theme::WARN)))
    };
    let mut clicked = false;
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 6.0, color);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title = egui::RichText::new(state_label(link)).size(15.0).strong();
                ui.label(if link.responsive { title.color(egui::Color32::WHITE) } else { title.color(theme::WARN) });
                let folders =
                    link.workspace_folders.iter().map(|f| f.trim_start_matches("file://")).collect::<Vec<_>>();
                ui.label(theme::mono(folders.join(", ")).color(theme::TEXT_SOFT));
                ui.label(theme::muted(versions_label(link)));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = ui.button("Desconectar").clicked();
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(theme::muted("Último sinal"));
                    ui.label(link.last_heartbeat_age.map_or_else(|| "aguardando".into(), ago));
                    if let Some(ms) = link.latency_ms {
                        ui.label(theme::small(latency_label(ms)));
                    }
                });
            });
        });
    });
    clicked
}

fn how_to_connect(ui: &mut egui::Ui) {
    ui.label(theme::title("Como conectar"));
    ui.add_space(4.0);
    for (i, step) in HOW_TO_CONNECT.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::muted(format!("{}.", i + 1)));
            ui.label(egui::RichText::new(*step).size(12.0));
        });
    }
}

fn recent_sessions(ui: &mut egui::Ui, status: &BridgeStatus) {
    ui.label(theme::title("Sessões recentes"));
    ui.add_space(4.0);
    if status.recent_sessions.is_empty() {
        ui.label(theme::muted("Nenhuma sessão encerrada desde que o Flask abriu."));
    }
    for s in &status.recent_sessions {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&s.name).size(12.0));
            ui.label(theme::small(start_time(s.started_at)));
        });
    }
}

const NO_APP_TITLE: &str = "Nenhum app Flutter em execução";
const NO_APP_BODY: &str = "O VS Code está conectado, mas nenhum projeto foi iniciado em modo debug. Inicie um app para ver requisições, logs e performance.";
const LAUNCH_TIP: &str = "O Flask detecta o app assim que ele inicia em debug.";

/// Tag of a project row: "rodando", "parado" or "sem Flutter".
pub fn project_tag(p: &WorkspaceProject) -> &'static str {
    match (p.kind, p.running) {
        (_, true) => "rodando",
        (ProjectKind::Flutter, false) => "parado",
        _ => "sem Flutter",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchAction {
    Run { link_id: String, folder_uri: String },
    Refresh,
}

/// Empty state with linked windows (SPEC-0024): the projects open in VS Code and "Executar em debug".
#[derive(Default)]
pub struct LaunchPanel {
    selected: Option<String>,
}

impl LaunchPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, view: &LaunchView) -> Option<LaunchAction> {
        if self.selected.as_ref().is_none_or(|f| !view.projects.iter().any(|p| &p.folder_uri == f)) {
            self.selected = view.projects.iter().find(|p| p.can_start()).map(|p| p.folder_uri.clone());
        }
        let chosen = view.projects.iter().find(|p| Some(&p.folder_uri) == self.selected.as_ref());
        let mut action = None;
        egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
            let gap = 12.0;
            let (w, h) = (ui.available_width(), ui.available_height());
            let left = (w - gap) * 1.6 / 2.6;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui(egui::vec2(left, h), |ui| {
                    theme::panel().show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        theme::empty_state_with(ui, Some(theme::Icon::Smartphone), NO_APP_TITLE, NO_APP_BODY);
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            ui.horizontal(|ui| {
                                let run = theme::primary_button("Executar em debug", theme::Icon::Play);
                                let enabled =
                                    view.starting.is_none() && chosen.is_some_and(WorkspaceProject::can_start);
                                // Center the two buttons: egui has no centered horizontal layout.
                                ui.add_space((ui.available_width() - 250.0).max(0.0) / 2.0);
                                if ui.add_enabled(enabled, run).clicked()
                                    && let Some(p) = chosen
                                {
                                    action = Some(LaunchAction::Run {
                                        link_id: p.link_id.clone(),
                                        folder_uri: p.folder_uri.clone(),
                                    });
                                }
                                if ui.button("Atualizar lista").clicked() {
                                    action = Some(LaunchAction::Refresh);
                                }
                            });
                            if view.starting.is_some() {
                                ui.horizontal(|ui| {
                                    ui.add_space((ui.available_width() - 170.0).max(0.0) / 2.0);
                                    ui.spinner();
                                    ui.label(theme::muted("Iniciando pelo VS Code…"));
                                });
                            } else if let Some(e) = &view.error {
                                ui.label(theme::muted(e).color(theme::RED));
                            }
                        });
                    });
                });
                ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                    theme::panel().show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        ui.label(theme::title("Projetos no VS Code"));
                        ui.add_space(4.0);
                        for p in &view.projects {
                            self.project_row(ui, p);
                        }
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            ui.label(theme::small(format!("Dica: {LAUNCH_TIP}")));
                        });
                    });
                });
            });
        });
        action
    }

    fn project_row(&mut self, ui: &mut egui::Ui, p: &WorkspaceProject) {
        let on = self.selected.as_ref() == Some(&p.folder_uri);
        let r = egui::Frame::new()
            .fill(if on { theme::SELECTED } else { egui::Color32::TRANSPARENT })
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(egui::RichText::new(&p.name).size(12.0).strong().color(egui::Color32::WHITE));
                        ui.label(
                            theme::mono(p.folder_uri.trim_start_matches("file://")).color(theme::MUTED).size(11.0),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let color = if p.running { theme::GREEN } else { theme::TAG_TEXT };
                        theme::tag(ui, project_tag(p), color);
                    });
                });
            })
            .response
            .interact(egui::Sense::click());
        if r.clicked() {
            self.selected = Some(p.folder_uri.clone());
        }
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
                    how_to_connect(ui);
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
        s.links.push(IdeLinkInfo { link_id: "l".into(), ide_name: "VS Code".into(), ..Default::default() });
        assert_eq!(labels(&s), (CONNECTED, None, None));
    }

    #[test]
    fn spec_0023_ca_09_old_extension_shows_unknown_version() {
        let mut l = IdeLinkInfo { ide_name: "VS Code".into(), ide_version: "1.96".into(), ..Default::default() };
        assert_eq!(versions_label(&l), "VS Code 1.96 · versão da extensão desconhecida");
        l.extension_version = Some("0.2.0".into());
        assert_eq!(versions_label(&l), "VS Code 1.96 · extensão 0.2.0");
    }

    #[test]
    fn spec_0024_ca_02_tags_follow_kind_and_running() {
        let p = |kind, running: &[String]| WorkspaceProject::new("l", "file:///w/a", kind, running);
        let run = vec!["file:///w/a".to_string()];
        assert_eq!(project_tag(&p(ProjectKind::Flutter, &[])), "parado");
        assert_eq!(project_tag(&p(ProjectKind::Flutter, &run)), "rodando");
        assert_eq!(project_tag(&p(ProjectKind::Dart, &[])), "sem Flutter");
    }

    #[test]
    fn spec_0023_card_labels() {
        let l = IdeLinkInfo { silent_for: Duration::from_secs(17), ..Default::default() };
        assert_eq!(state_label(&l), "Sem resposta há 17 s");
        assert_eq!(ago(Duration::from_secs(125)), "há 2 min");
        assert_eq!(latency_label(4), "Latência 4 ms");
    }
}
