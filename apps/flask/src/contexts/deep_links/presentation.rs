//! Painel de deep links (SPEC-0014 seção 8), no sistema visual do artefato de referência (ADR-0010):
//! abas por plataforma, tabela de links e o painel do link selecionado.
use super::application::{DeepLinksService, DeepLinksView, Fetch, IosBuildOptions, project_dir};
use super::domain::{DeepLinkReport, Platform, Severity};
use crate::shared_kernel::theme;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NO_SESSION: &str = "Abra um app pelo VS Code para escolher o projeto.";
pub const RUNNING: &str = "Analisando o projeto… isso pode levar um minuto na primeira vez.";
pub const NOTICE: &str =
    "Só a configuração do projeto é verificada. Os arquivos de associação no seu domínio não são consultados.";
pub const NO_LINKS: &str = "Nenhum deep link declarado.";
const ROW: f32 = 28.0;
const SIDE_WIDTH: f32 = 340.0;

#[derive(Default)]
pub struct DeepLinksPanel {
    project: Option<PathBuf>,
    platform: Option<Platform>,
    variant: String,
    configuration: String,
    target: String,
    selected: Option<usize>,
}

impl DeepLinksPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<DeepLinksService>, project: Option<&str>) {
        let Some(project) = project.map(project_dir) else {
            theme::empty_card(ui, theme::Icon::Link, "Sem projeto", NO_SESSION);
            return;
        };
        if self.project.as_ref() != Some(&project) {
            *self = Self { project: Some(project.clone()), ..Self::default() };
            let (svc, p) = (svc.clone(), project.clone());
            tokio::spawn(async move { svc.load_options(&p).await });
        }
        let view = svc.view(&project);
        if self.platform.is_none_or(|p| !view.platforms.contains(&p)) {
            self.platform = view.platforms.first().copied();
        }
        let Some(platform) = self.platform else {
            let body = format!("{} não tem pasta android/ nem ios/.", project.display());
            theme::empty_card(ui, theme::Icon::Link, NO_LINKS, &body);
            return;
        };
        self.defaults(&view);
        theme::tool_bar(ui, "links_bar", |ui| self.bar(ui, svc, &project, &view, platform));
        egui::TopBottomPanel::top("links_notice")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(16, 8)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(theme::Icon::Alert.image(14.0, theme::MUTED));
                    ui.label(theme::muted(NOTICE));
                });
            });
        if view.running == Some(platform) {
            theme::empty_state(ui, RUNNING, "");
            ui.vertical_centered(|ui| ui.spinner());
            return;
        }
        if let Some(e) = &view.failure {
            failure(ui, e);
            return;
        }
        let report = match platform {
            Platform::Android => view.android.clone(),
            Platform::Ios => view.ios.clone(),
        };
        let Some(report) = report else {
            theme::empty_state_with(ui, Some(theme::Icon::Link), "Escolha a variante e clique em Analisar.", "");
            return;
        };
        if report.links.is_empty() {
            theme::empty_state_with(ui, Some(theme::Icon::Link), NO_LINKS, "");
            return;
        }
        egui::SidePanel::right("links_detail")
            .exact_width(SIDE_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(14)))
            .show_inside(ui, |ui| detail(ui, &report, self.selected));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(8, 8)))
            .show_inside(ui, |ui| self.table(ui, &report));
    }

    /// The first variant (`debug` when there is one) and the first configuration and target.
    fn defaults(&mut self, view: &DeepLinksView) {
        if let Some(Fetch::Ready(v)) = &view.android_variants
            && !v.contains(&self.variant)
        {
            self.variant = v.iter().find(|x| *x == "debug").or(v.first()).cloned().unwrap_or_default();
        }
        if let Some(Fetch::Ready(o)) = &view.ios_options {
            if !o.configurations.contains(&self.configuration) {
                self.configuration = o.configurations.first().cloned().unwrap_or_default();
            }
            if !o.targets.contains(&self.target) {
                self.target =
                    o.targets.iter().find(|t| *t == "Runner").or(o.targets.first()).cloned().unwrap_or_default();
            }
        }
    }

    fn bar(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<DeepLinksService>,
        project: &Path,
        view: &DeepLinksView,
        platform: Platform,
    ) {
        let labels: Vec<&str> =
            view.platforms.iter().map(|p| if *p == Platform::Android { "Android" } else { "iOS" }).collect();
        let selected = view.platforms.iter().position(|p| *p == platform).unwrap_or(0);
        if let Some(i) = theme::tabs(ui, &labels, selected) {
            (self.platform, self.selected) = (Some(view.platforms[i]), None);
        }
        ui.add_space(12.0);
        let ready = match platform {
            Platform::Android => options(ui, "Variante", &view.android_variants, |ui, v: &Vec<String>| {
                combo(ui, "links_variant", &mut self.variant, v)
            }),
            Platform::Ios => options(ui, "Configuração", &view.ios_options, |ui, o: &IosBuildOptions| {
                combo(ui, "links_configuration", &mut self.configuration, &o.configurations);
                combo(ui, "links_target", &mut self.target, &o.targets);
            }),
        };
        let running = view.running.is_some();
        if running {
            if theme::icon_button(ui, theme::Icon::Close, "Cancelar").clicked() {
                svc.cancel(project);
            }
        } else if ui.add_enabled(ready, theme::primary_button("Analisar", theme::Icon::Play)).clicked() {
            self.selected = None;
            let (variant, target) = match platform {
                Platform::Android => (self.variant.clone(), String::new()),
                Platform::Ios => (self.configuration.clone(), self.target.clone()),
            };
            svc.analyze(project, platform, variant, target);
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, report: &DeepLinkReport) {
        let cols = [("Domínio", 0.34), ("Esquema", 0.12), ("Caminho", 0.30), ("Variante", 0.24)];
        let (head, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::hover());
        let width = head.width() - 36.0;
        let mut x = head.left() + 36.0;
        for (name, share) in cols {
            ui.painter().text(
                egui::pos2(x, head.center().y),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(11.0),
                theme::MUTED,
            );
            x += width * share;
        }
        theme::header_line(ui);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW, report.links.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let l = &report.links[i];
                let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
                let on = self.selected == Some(i);
                let fill = if on {
                    theme::SELECTED
                } else if r.hovered() {
                    theme::SURFACE
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect.shrink2(egui::vec2(4.0, 1.0)), 4.0, fill);
                if r.has_focus() {
                    let focus = egui::Stroke::new(1.5_f32, theme::FOCUS);
                    ui.painter().rect_stroke(rect.shrink2(egui::vec2(4.0, 1.0)), 4.0, focus, egui::StrokeKind::Inside);
                }
                let (color, status) = status(report.worst(i));
                let icon = if report.worst(i).is_some() { theme::Icon::Alert } else { theme::Icon::Check };
                let icon_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 18.0, rect.center().y),
                    egui::vec2(14.0, 14.0),
                );
                icon.image(14.0, color).paint_at(ui, icon_rect);
                let mut x = rect.left() + 36.0;
                for (text, (_, share)) in [&l.host, &l.scheme, &l.path_pattern, &l.variant].into_iter().zip(cols) {
                    let cell =
                        egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(width * share - 8.0, ROW));
                    ui.painter().with_clip_rect(cell).text(
                        egui::pos2(x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        egui::FontId::monospace(12.0),
                        theme::TEXT,
                    );
                    x += width * share;
                }
                r.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        on,
                        format!("{} {}, {status}", l.scheme, l.host),
                    )
                });
                if r.clicked() {
                    self.selected = Some(i);
                }
            }
        });
    }
}

fn status(worst: Option<Severity>) -> (egui::Color32, &'static str) {
    match worst {
        Some(Severity::Error) => (theme::RED, "erro"),
        Some(Severity::Warning) => (theme::WARN, "aviso"),
        None => (theme::GREEN, "ok"),
    }
}

/// The selector of a platform's options, or its loading or failure state. Returns whether it is ready.
fn options<T>(ui: &mut egui::Ui, label: &str, fetch: &Option<Fetch<T>>, add: impl FnOnce(&mut egui::Ui, &T)) -> bool {
    ui.label(theme::muted(label));
    match fetch {
        Some(Fetch::Ready(v)) => {
            add(ui, v);
            true
        }
        Some(Fetch::Failed(e)) => {
            ui.label(egui::RichText::new("Não foi possível ler as opções").color(theme::RED).size(12.0))
                .on_hover_text(e);
            false
        }
        _ => {
            ui.spinner();
            ui.label(theme::small("Lendo as opções do projeto…"));
            false
        }
    }
}

fn combo(ui: &mut egui::Ui, id: &str, value: &mut String, items: &[String]) {
    egui::ComboBox::from_id_salt(id).selected_text(value.as_str()).show_ui(ui, |ui| {
        for item in items {
            ui.selectable_value(value, item.clone(), item);
        }
    });
}

fn failure(ui: &mut egui::Ui, e: &str) {
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(theme::Icon::Alert.image(16.0, theme::RED));
                ui.label(theme::title("A análise falhou"));
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(theme::mono(e).color(theme::TEXT_SOFT)).wrap());
        });
    });
}

fn detail(ui: &mut egui::Ui, report: &DeepLinkReport, selected: Option<usize>) {
    let Some(i) = selected.filter(|i| *i < report.links.len()) else {
        theme::empty_state(ui, "Detalhes", "Selecione um link para ver os problemas e a correção.");
        return;
    };
    let l = &report.links[i];
    ui.spacing_mut().item_spacing.y = 10.0;
    ui.label(theme::title(format!("{}://{}", l.scheme, l.host)));
    ui.label(theme::muted(format!("Caminho {}   Variante {}", l.path_pattern, l.variant)));
    let issues = &report.issues[i];
    if issues.is_empty() {
        ui.horizontal(|ui| {
            ui.add(theme::Icon::Check.image(14.0, theme::GREEN));
            ui.label(theme::muted("Nenhum problema na configuração local."));
        });
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        for issue in issues {
            let (color, word) = status(Some(issue.rule.severity()));
            theme::panel().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(theme::Icon::Alert.image(14.0, color));
                    ui.label(egui::RichText::new(issue.rule.code()).monospace().size(12.0).color(color));
                    ui.label(theme::small(word));
                });
                ui.add(egui::Label::new(egui::RichText::new(issue.rule.explanation()).size(12.0)).wrap());
                ui.label(theme::small("Correção"));
                ui.add(egui::Label::new(theme::mono(issue.rule.fix()).color(theme::BLUE)).wrap());
            });
        }
    });
}
