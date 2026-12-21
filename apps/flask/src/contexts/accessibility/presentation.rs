//! Painel da auditoria de acessibilidade (SPEC-0012 seção 8), no sistema visual do artefato de referência
//! (ADR-0010): problemas no topo, árvore de semântica abaixo.
use super::application::{AccessibilityService, AccessibilityView};
use super::domain::{A11yIssue, A11yRule, SemanticsNode, Severity};
use crate::shared_kernel::{SessionId, theme};
use eframe::egui;
use std::sync::Arc;

pub const PROFILE_ONLY: &str = "Auditoria de acessibilidade só funciona em modo debug.";
pub const INTRO: &str = "Para ler a árvore, o Flask liga a geração de semântica no app. Isso deixa cada frame um pouco mais caro até você desligar.";
pub const NO_ISSUES: &str = "Nenhum problema encontrado nesta tela.";
const SEMANTICS_OFF: &str = "O app não entregou a árvore de semântica. Ligue a semântica de novo e analise.";
const ROW: f32 = 24.0;
const INDENT: f32 = 16.0;

/// `"40 × 40"` with the decimal comma of the reference artifact.
pub fn format_size(w: f64, h: f64) -> String {
    let f = |v: f64| if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.1}").replace('.', ",") };
    format!("{} × {}", f(w), f(h))
}

/// The node's label, or what it is when it has none.
pub fn node_name(n: &SemanticsNode) -> String {
    for text in [&n.label, &n.value, &n.tooltip] {
        if !text.is_empty() {
            return format!("\"{text}\"");
        }
    }
    let kind = [
        ("isButton", "Botão"),
        ("isLink", "Link"),
        ("isImage", "Imagem"),
        ("isTextField", "Campo de texto"),
        ("isSlider", "Slider"),
    ]
    .iter()
    .find(|(f, _)| n.flags.contains(*f))
    .map_or("Nó", |(_, k)| k);
    format!("{kind} sem rótulo")
}

/// `HH:MM:SS` in local time.
fn clock(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

#[derive(Default)]
pub struct AccessibilityPanel {
    session: Option<SessionId>,
    selected: Option<i64>,
    /// Set when an issue is clicked; the tree scrolls to the node once.
    scroll_to: Option<i64>,
}

impl AccessibilityPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<AccessibilityService>, id: &SessionId, debug: bool) {
        if self.session.as_ref() != Some(id) {
            *self = Self { session: Some(id.clone()), ..Self::default() };
        }
        if !debug {
            theme::empty_card(
                ui,
                theme::Icon::Accessibility,
                PROFILE_ONLY,
                "Rode o app com flutter run em modo debug.",
            );
            return;
        }
        let view = svc.view(id);
        if !view.semantics_enabled {
            intro(ui, svc, id, &view);
            return;
        }
        theme::tool_bar(ui, "a11y_bar", |ui| bar(ui, svc, id, &view));
        let Some(tree) = view.tree.clone() else {
            match &view.failure {
                Some(e) => theme::empty_state_with(ui, Some(theme::Icon::Alert), "Não foi possível analisar", e),
                None => theme::empty_state(ui, "Lendo a árvore de semântica…", ""),
            }
            return;
        };
        if tree.roots.is_empty() {
            theme::empty_state_with(ui, Some(theme::Icon::Accessibility), "Sem árvore de semântica", SEMANTICS_OFF);
            return;
        }
        egui::TopBottomPanel::top("a11y_issues")
            .resizable(true)
            .default_height(220.0)
            .min_height(90.0)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(16, 12)))
            .show_inside(ui, |ui| self.issues(ui, &view, &tree));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(8, 8)))
            .show_inside(ui, |ui| self.tree(ui, &view, &tree));
    }

    fn issues(&mut self, ui: &mut egui::Ui, view: &AccessibilityView, tree: &super::domain::SemanticsTree) {
        ui.label(theme::title("Problemas"));
        if view.issues.is_empty() {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::GREEN);
                ui.label(theme::muted(NO_ISSUES));
            });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW, view.issues.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for issue in &view.issues[range] {
                if let Some(node) = tree.find(issue.node_id) {
                    self.issue_row(ui, issue, node, view.min_tap_target);
                }
            }
        });
    }

    fn issue_row(&mut self, ui: &mut egui::Ui, issue: &A11yIssue, node: &SemanticsNode, min: f64) {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
        let on = self.selected == Some(node.id);
        let fill = if on {
            theme::SELECTED
        } else if r.hovered() {
            theme::SURFACE
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 4.0, fill);
        if r.has_focus() {
            let focus = egui::Stroke::new(1.5_f32, theme::BLUE);
            ui.painter().rect_stroke(rect, 4.0, focus, egui::StrokeKind::Inside);
        }
        let color = if issue.severity == Severity::Error { theme::RED } else { theme::WARN };
        let icon =
            egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), egui::vec2(14.0, 14.0));
        theme::Icon::Alert.image(14.0, color).paint_at(ui, icon);
        let p = ui.painter();
        let y = rect.center().y;
        let rule = issue.rule.code();
        let end = p.text(
            egui::pos2(rect.left() + 30.0, y),
            egui::Align2::LEFT_CENTER,
            rule,
            egui::FontId::monospace(12.0),
            color,
        );
        let what = format!("{}  #{}", node_name(node), node.id);
        p.text(
            egui::pos2(end.right() + 12.0, y),
            egui::Align2::LEFT_CENTER,
            &what,
            egui::FontId::proportional(13.0),
            theme::TEXT,
        );
        let measure = match issue.rule {
            A11yRule::TapTarget => format!("{} (mínimo {})", format_size(node.width(), node.height()), min),
            A11yRule::MissingLabel => "sem rótulo, valor ou tooltip".into(),
        };
        p.text(
            egui::pos2(rect.right() - 8.0, y),
            egui::Align2::RIGHT_CENTER,
            measure,
            egui::FontId::proportional(12.0),
            theme::MUTED,
        );
        let severity = if issue.severity == Severity::Error { "erro" } else { "aviso" };
        r.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                on,
                format!("{severity} {rule}: {what}"),
            )
        });
        if r.clicked() {
            (self.selected, self.scroll_to) = (Some(node.id), Some(node.id));
        }
    }

    fn tree(&mut self, ui: &mut egui::Ui, view: &AccessibilityView, tree: &super::domain::SemanticsTree) {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            theme::tag(ui, "Árvore de semântica", theme::TAG_TEXT);
            ui.label(theme::small(format!("{} nós", tree.count())));
        });
        ui.add_space(4.0);
        let mut rows = vec![];
        for r in &tree.roots {
            flatten(r, 0, &mut rows);
        }
        let mut area = egui::ScrollArea::both().auto_shrink([false; 2]);
        if let Some(target) = self.scroll_to.take()
            && let Some(i) = rows.iter().position(|(n, _)| n.id == target)
        {
            area = area.vertical_scroll_offset((i as f32 * ROW - 2.0 * ROW).max(0.0));
        }
        area.show_rows(ui, ROW, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (node, depth) in &rows[range] {
                self.tree_row(ui, node, *depth, view);
            }
        });
    }

    fn tree_row(&mut self, ui: &mut egui::Ui, n: &SemanticsNode, depth: usize, view: &AccessibilityView) {
        let worst = view.issues.iter().filter(|i| i.node_id == n.id).map(|i| i.severity).min();
        let detail = [
            n.actions.iter().cloned().collect::<Vec<_>>().join(", "),
            n.flags.iter().cloned().collect::<Vec<_>>().join(", "),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ");
        let x = 12.0 + depth as f32 * INDENT;
        let name = node_name(n);
        let text_w = ui
            .painter()
            .layout_no_wrap(format!("#{} {name} {detail}", n.id), egui::FontId::monospace(12.0), theme::TEXT)
            .size()
            .x;
        let width = ui.available_width().max(x + text_w + 140.0);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::click());
        let on = self.selected == Some(n.id);
        let fill = if on {
            theme::SELECTED
        } else if r.hovered() {
            theme::SURFACE
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect.shrink2(egui::vec2(4.0, 1.0)), 4.0, fill);
        if r.has_focus() {
            let focus = egui::Stroke::new(1.5_f32, theme::BLUE);
            ui.painter().rect_stroke(rect.shrink2(egui::vec2(4.0, 1.0)), 4.0, focus, egui::StrokeKind::Inside);
        }
        let y = rect.center().y;
        let p = ui.painter();
        let mono = egui::FontId::monospace(12.0);
        let id_end = p.text(
            egui::pos2(rect.left() + x, y),
            egui::Align2::LEFT_CENTER,
            format!("#{}", n.id),
            mono.clone(),
            theme::MUTED,
        );
        let color = match worst {
            Some(Severity::Error) => theme::RED,
            Some(Severity::Warning) => theme::WARN,
            None if on => egui::Color32::WHITE,
            None => theme::TEXT,
        };
        let name_end =
            p.text(egui::pos2(id_end.right() + 8.0, y), egui::Align2::LEFT_CENTER, &name, mono.clone(), color);
        if !detail.is_empty() {
            p.text(
                egui::pos2(name_end.right() + 10.0, y),
                egui::Align2::LEFT_CENTER,
                &detail,
                mono.clone(),
                theme::MUTED,
            );
        }
        let size = format_size(n.width(), n.height());
        p.text(egui::pos2(rect.right() - 10.0, y), egui::Align2::RIGHT_CENTER, size, mono, theme::MUTED);
        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &name));
        if !n.hint.is_empty() {
            r.clone().on_hover_text(format!("Dica: {}", n.hint));
        }
        if r.clicked() {
            self.selected = Some(n.id);
        }
    }
}

fn flatten<'a>(n: &'a SemanticsNode, depth: usize, out: &mut Vec<(&'a SemanticsNode, usize)>) {
    out.push((n, depth));
    for c in &n.children {
        flatten(c, depth + 1, out);
    }
}

fn spawn<F, Fut>(svc: &Arc<AccessibilityService>, id: &SessionId, f: F)
where
    F: FnOnce(Arc<AccessibilityService>, SessionId) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(f(svc.clone(), id.clone()));
}

/// First opening in the session: what turning semantics on costs, and the confirmation.
fn intro(ui: &mut egui::Ui, svc: &Arc<AccessibilityService>, id: &SessionId, view: &AccessibilityView) {
    egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        theme::panel().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            theme::empty_state_with(ui, Some(theme::Icon::Accessibility), "Auditoria de acessibilidade", INTRO);
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                if view.busy {
                    ui.spinner();
                } else if ui
                    .add_enabled(view.connected, theme::primary_button("Ligar e analisar", theme::Icon::Play))
                    .clicked()
                {
                    spawn(svc, id, |s, id| async move { s.enable_and_analyze(&id).await });
                }
                if let Some(e) = &view.failure {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(e).color(theme::RED).size(12.0));
                }
            });
        });
    });
}

fn bar(ui: &mut egui::Ui, svc: &Arc<AccessibilityService>, id: &SessionId, view: &AccessibilityView) {
    let errors = view.issues.iter().filter(|i| i.severity == Severity::Error).count();
    let warnings = view.issues.len() - errors;
    let nodes = view.tree.as_ref().map_or(0, |t| t.count());
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    ui.label(theme::title(format!(
        "{}, {} em {}",
        plural(errors, "erro", "erros"),
        plural(warnings, "aviso", "avisos"),
        plural(nodes, "nó", "nós")
    )));
    if let Some(at) = view.captured_at {
        ui.label(theme::muted(format!("Analisado às {}", clock(at))));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let connected = view.connected && !view.busy;
        if ui.add_enabled(connected, egui::Button::new(egui::RichText::new("Desligar semântica").size(12.0))).clicked()
        {
            spawn(svc, id, |s, id| async move { s.release(&id).await });
        }
        if ui.add_enabled(connected, theme::primary_button("Analisar de novo", theme::Icon::Play)).clicked() {
            spawn(svc, id, |s, id| async move { s.analyze(&id).await });
        }
        if view.busy {
            ui.spinner();
        }
        if let Some(e) = &view.failure {
            ui.label(egui::RichText::new(e).color(theme::RED).size(12.0));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_nodes_by_label_or_kind() {
        let mut n = SemanticsNode::default();
        n.flags.insert("isButton".into());
        assert_eq!(node_name(&n), "Botão sem rótulo");
        n.tooltip = "Info".into();
        assert_eq!(node_name(&n), "\"Info\"");
        assert_eq!(format_size(40.0, 47.5), "40 × 47,5");
    }
}
