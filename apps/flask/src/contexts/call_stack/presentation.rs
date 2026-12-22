//! Tela "Call Stack" (SPEC-0017 seção 8), no sistema visual do artefato de referência (ADR-0010):
//! isolates pausados, frames à esquerda e variáveis do frame à direita.
use super::application::{CallStackService, CallStackView};
use super::domain::{FrameKind, PausedIsolate, StackFrameView, Variable};
use crate::shared_kernel::{SessionId, theme};
use eframe::egui::{self, Rect, pos2, vec2};
use std::collections::HashSet;
use std::sync::Arc;

pub const RUNNING: &str = "Nenhum isolate pausado. Pause pelo VS Code (breakpoint ou exceção) para ver o stack aqui.";
const ROW: f32 = 26.0;
const INDENT: f32 = 16.0;

#[derive(Default)]
pub struct CallStackPanel {
    /// Open variables, by path from the isolate and frame (a path, not an object id, so cycles stay finite).
    expanded: HashSet<Vec<String>>,
}

/// A visible line of the variables tree.
enum Line {
    Var { depth: usize, var: Variable, path: Vec<String> },
    Info { depth: usize, text: String, color: egui::Color32 },
    More { depth: usize, object_id: String, shown: usize, total: usize },
}

impl CallStackPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<CallStackService>, id: &SessionId) {
        let view = svc.view(id);
        let Some((isolate, frame)) = selected(&view) else {
            self.expanded.clear();
            theme::empty_card(ui, theme::Icon::Layers, "Em execução", RUNNING);
            return;
        };
        theme::tool_bar(ui, "stack_bar", |ui| {
            for p in &view.paused {
                let on = p.isolate.id == isolate.isolate.id;
                if theme::chip(ui, format!("{} ({})", p.isolate.name, p.reason.label()), on) && !on {
                    svc.select(id, &p.isolate.id, 0);
                }
            }
        });
        let Some(stack) = &isolate.stack else {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| match &isolate.failure {
                Some(e) => {
                    ui.label(egui::RichText::new(format!("Não foi possível ler o stack: {e}")).color(theme::RED))
                }
                None => ui.spinner(),
            });
            return;
        };
        egui::SidePanel::left("stack_frames")
            .resizable(true)
            .default_width(ui.available_width() * 0.45)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(8, 8)))
            .show_inside(ui, |ui| frames(ui, svc, id, isolate, &stack.frames, stack.truncated, frame));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(12, 8)))
            .show_inside(ui, |ui| {
                let mut lines = vec![];
                let base = vec![isolate.isolate.id.clone()];
                if let Some(e) = &isolate.exception {
                    lines.push(Line::Info { depth: 0, text: "Exceção".into(), color: theme::RED });
                    self.flatten(svc, id, &isolate.isolate.id, std::slice::from_ref(e), 0, &base, &mut lines);
                }
                let f = stack.frames.get(frame);
                lines.push(Line::Info {
                    depth: 0,
                    text: f.map_or("Variáveis".into(), |f| format!("Variáveis de {}", f.function_name)),
                    color: theme::MUTED,
                });
                match f.filter(|f| !f.variables.is_empty()) {
                    Some(f) => {
                        let path = vec![isolate.isolate.id.clone(), frame.to_string()];
                        self.flatten(svc, id, &isolate.isolate.id, &f.variables, 0, &path, &mut lines);
                    }
                    None => lines.push(Line::Info {
                        depth: 0,
                        text: "Sem variáveis neste frame.".into(),
                        color: theme::MUTED,
                    }),
                }
                self.variables(ui, svc, id, &isolate.isolate.id, &lines);
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn flatten(
        &self,
        svc: &CallStackService,
        id: &SessionId,
        isolate_id: &str,
        vars: &[Variable],
        depth: usize,
        parent: &[String],
        out: &mut Vec<Line>,
    ) {
        for var in vars {
            let mut path = parent.to_vec();
            path.push(var.name.clone());
            let open = self.expanded.contains(&path);
            out.push(Line::Var { depth, var: var.clone(), path: path.clone() });
            let (true, Some(object_id)) = (open, &var.object_id) else { continue };
            let Some(e) = svc.expansion(id, isolate_id, object_id) else { continue };
            self.flatten(svc, id, isolate_id, &e.page.children, depth + 1, &path, out);
            if e.loading {
                out.push(Line::Info { depth: depth + 1, text: "Carregando…".into(), color: theme::MUTED });
            } else if let Some(f) = e.failure {
                out.push(Line::Info { depth: depth + 1, text: f, color: theme::RED });
            } else if let Some(total) = e.page.total.filter(|t| *t > e.page.children.len()) {
                out.push(Line::More {
                    depth: depth + 1,
                    object_id: object_id.clone(),
                    shown: e.page.children.len(),
                    total,
                });
            } else if e.page.children.is_empty() {
                out.push(Line::Info { depth: depth + 1, text: "Sem campos.".into(), color: theme::MUTED });
            }
        }
    }

    fn variables(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<CallStackService>,
        id: &SessionId,
        isolate_id: &str,
        lines: &[Line],
    ) {
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &lines[range] {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
                let y = rect.center().y;
                let p = ui.painter();
                match line {
                    Line::Info { depth, text, color } => {
                        p.text(
                            pos2(rect.left() + 4.0 + *depth as f32 * INDENT, y),
                            egui::Align2::LEFT_CENTER,
                            text,
                            egui::FontId::proportional(12.0),
                            *color,
                        );
                    }
                    Line::More { depth, object_id, shown, total } => {
                        let x = rect.left() + 20.0 + *depth as f32 * INDENT;
                        let label = format!("Mais {} de {total}", (total - shown).min(super::application::PAGE));
                        let color = if r.hovered() { theme::TEXT } else { theme::BLUE };
                        p.text(pos2(x, y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.0), color);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Carregar mais"));
                        if r.clicked() {
                            svc.load_more(id, isolate_id, object_id);
                        }
                    }
                    Line::Var { depth, var, path } => {
                        if r.hovered() {
                            p.rect_filled(rect.shrink2(vec2(2.0, 1.0)), 4.0, theme::SURFACE);
                        }
                        let x = rect.left() + 4.0 + *depth as f32 * INDENT;
                        let open = self.expanded.contains(path);
                        if var.object_id.is_some() {
                            let icon = if open { theme::Icon::ChevronDown } else { theme::Icon::ChevronRight };
                            icon.image(12.0, theme::MUTED)
                                .paint_at(ui, Rect::from_center_size(pos2(x + 6.0, y), vec2(12.0, 12.0)));
                        }
                        let font = egui::FontId::monospace(12.0);
                        let name =
                            ui.painter().layout_no_wrap(format!("{}: ", var.name), font.clone(), theme::TEXT_SOFT);
                        let w = name.size().x;
                        ui.painter().galley(pos2(x + 16.0, y - name.size().y / 2.0), name, theme::TEXT_SOFT);
                        let value_rect = rect.with_min_x(x + 16.0 + w);
                        ui.painter().with_clip_rect(value_rect).text(
                            pos2(value_rect.left(), y),
                            egui::Align2::LEFT_CENTER,
                            &var.display,
                            font,
                            theme::TEXT,
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Other,
                                true,
                                format!("{} {}", var.name, var.display),
                            )
                        });
                        if r.clicked()
                            && let Some(object_id) = &var.object_id
                        {
                            if open {
                                self.expanded.remove(path);
                            } else {
                                self.expanded.insert(path.clone());
                                svc.expand(id, isolate_id, object_id);
                            }
                        }
                    }
                }
            }
        });
    }
}

fn selected(view: &CallStackView) -> Option<(&PausedIsolate, usize)> {
    let (iso, frame) = view.selected.as_ref()?;
    Some((view.paused.iter().find(|p| &p.isolate.id == iso)?, *frame))
}

/// `arquivo:linha` of a frame: the last path segment and the line.
pub fn location_label(f: &StackFrameView) -> String {
    f.location.as_ref().map_or(String::new(), |l| {
        let file = l.uri.rsplit('/').next().unwrap_or(&l.uri);
        format!("{file}:{}", l.line)
    })
}

fn frames(
    ui: &mut egui::Ui,
    svc: &CallStackService,
    id: &SessionId,
    isolate: &PausedIsolate,
    frames: &[StackFrameView],
    truncated: bool,
    selected: usize,
) {
    let rows = frames.len() + usize::from(truncated);
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW, rows, |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in range {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
            let y = rect.center().y;
            let Some(f) = frames.get(i) else {
                ui.painter().text(
                    pos2(rect.left() + 8.0, y),
                    egui::Align2::LEFT_CENTER,
                    "Stack truncado em 200 frames.",
                    egui::FontId::proportional(12.0),
                    theme::WARN,
                );
                continue;
            };
            if f.kind == FrameKind::AsyncSuspensionMarker {
                let p = ui.painter();
                let text =
                    p.layout_no_wrap("aguardando (async)".into(), egui::FontId::proportional(11.0), theme::MUTED);
                let w = text.size().x;
                p.hline(rect.left() + 8.0..=rect.left() + 20.0, y, egui::Stroke::new(1.0_f32, theme::BORDER));
                p.galley(pos2(rect.left() + 26.0, y - text.size().y / 2.0), text, theme::MUTED);
                p.hline(rect.left() + 32.0 + w..=rect.right() - 8.0, y, egui::Stroke::new(1.0_f32, theme::BORDER));
                continue;
            }
            let on = i == selected;
            let fill = if on {
                theme::SELECTED
            } else if r.hovered() {
                theme::SURFACE
            } else {
                egui::Color32::TRANSPARENT
            };
            let row = rect.shrink2(vec2(2.0, 1.0));
            ui.painter().rect_filled(row, 4.0, fill);
            if r.has_focus() {
                ui.painter().rect_stroke(row, 4.0, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
            }
            let color = if f.local { theme::TEXT } else { theme::MUTED };
            let loc = location_label(f);
            let p = ui.painter();
            let loc_galley = p.layout_no_wrap(loc.clone(), egui::FontId::monospace(11.0), theme::MUTED);
            let loc_w = loc_galley.size().x;
            p.galley(pos2(rect.right() - 8.0 - loc_w, y - loc_galley.size().y / 2.0), loc_galley, theme::MUTED);
            let name_rect = rect.with_max_x(rect.right() - 16.0 - loc_w);
            p.with_clip_rect(name_rect).text(
                pos2(rect.left() + 8.0, y),
                egui::Align2::LEFT_CENTER,
                &f.function_name,
                egui::FontId::monospace(12.0),
                color,
            );
            let r = r.on_hover_text(f.location.as_ref().map_or("Sem localização".into(), |l| {
                format!("{}:{} (clique duplo abre no VS Code)", l.uri, l.line)
            }));
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    on,
                    format!("{} {loc}", f.function_name),
                )
            });
            if r.clicked() {
                svc.select(id, &isolate.isolate.id, i);
            }
            if r.double_clicked()
                && let Some(l) = &f.location
            {
                svc.open_in_editor(id, l.clone());
            }
        }
    });
}
