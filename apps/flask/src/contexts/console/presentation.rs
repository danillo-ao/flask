//! Painel do debug console (SPEC-0003 seção 8).
use super::application::{ConsoleService, EvaluationView};
use super::domain::{EvaluationState, LogEntry, LogLevel, LogSource};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const EMPTY: &str = "Nenhuma saída ainda.";
pub const NO_MATCH: &str = "Nenhuma entrada corresponde aos filtros.";
const ROW_HEIGHT: f32 = 26.0;

/// `HH:MM:SS.mmm` in local time.
pub fn format_time(ms: i64) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S%.3f").to_string())
}

fn level_color(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Severe | LogLevel::Shout => theme::RED,
        LogLevel::Warning => theme::WARN,
        LogLevel::Info | LogLevel::Config => theme::TEXT,
        _ => theme::MUTED,
    }
}

/// Origin tag colour: the level's, except plain info lines that keep the artifact's blue.
fn source_color(e: &LogEntry) -> egui::Color32 {
    match e.level {
        LogLevel::Info | LogLevel::Config => theme::BLUE,
        l => level_color(l),
    }
}

fn level_background(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Severe | LogLevel::Shout => theme::ERR_BG,
        LogLevel::Warning => theme::WARN_BG,
        _ => egui::Color32::TRANSPARENT,
    }
}

/// First line only, for the one-line row.
fn summary(e: &LogEntry) -> String {
    let first = e.message.lines().next().unwrap_or("");
    match &e.logger_name {
        Some(n) => format!("[{n}] {first}"),
        None => first.to_string(),
    }
}

#[derive(Default)]
pub struct ConsolePanel {
    text: String,
    input: String,
    selected: Option<u64>,
}

impl ConsolePanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: Option<&SessionId>) {
        let Some(id) = id else {
            ui.label(EMPTY);
            return;
        };
        let view = svc.view(id);
        let mut filter = view.filter.clone();
        theme::tool_bar(ui, "console_filters", |ui| {
            // Right group first, so the filters wrap in the width left over instead of running under it.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if theme::icon_button(ui, theme::Icon::Trash, "Limpar").clicked() {
                    svc.clear(id);
                    self.selected = None;
                }
                theme::search_field(ui, &mut self.text, "Filtrar texto", 200.0);
                filter.text.clone_from(&self.text);
                ui.label(theme::muted(format!("{} de {}", view.entries.len(), view.total_count)));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                    egui::ComboBox::from_id_salt("level")
                        .selected_text(format!("Nível: {}", filter.min_level.name()))
                        .show_ui(ui, |ui| {
                            for l in LogLevel::ALL {
                                ui.selectable_value(&mut filter.min_level, l, l.name());
                            }
                        });
                    for s in LogSource::ALL {
                        let on = filter.sources.contains(&s);
                        if theme::chip(ui, s.name(), on) {
                            if on {
                                filter.sources.remove(&s)
                            } else {
                                filter.sources.insert(s)
                            };
                        }
                    }
                    if view.dropped_count > 0 {
                        let text = format!("{} entradas antigas descartadas", view.dropped_count);
                        ui.label(theme::muted(text).color(theme::WARN));
                    }
                });
            });
        });
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        egui::TopBottomPanel::bottom("console_eval")
            .frame(theme::bar(theme::SIDEBAR, egui::Margin::symmetric(16, 10)))
            .show_separator_line(true)
            .show_inside(ui, |ui| self.eval_box(ui, svc, id));
        let selected = view.entries.iter().find(|e| Some(e.sequence) == self.selected).cloned();
        if let Some(e) = &selected {
            egui::TopBottomPanel::bottom("log_detail")
                .resizable(true)
                .default_height(180.0)
                .frame(theme::bar(theme::SURFACE, egui::Margin::symmetric(16, 12)))
                .show_inside(ui, |ui| self.detail(ui, svc, id, e));
        }
        if view.entries.is_empty() {
            theme::empty_state_with(
                ui,
                Some(theme::Icon::Terminal),
                if view.total_count == 0 { EMPTY } else { NO_MATCH },
                "",
            );
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true).show_rows(
            ui,
            ROW_HEIGHT,
            view.entries.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for e in &view.entries[range] {
                    let on = Some(e.sequence) == self.selected;
                    let fill = if on { theme::SELECTED } else { level_background(e.level) };
                    let color = level_color(e.level);
                    let r = egui::Frame::new()
                        .fill(fill)
                        .inner_margin(egui::Margin::symmetric(16, 0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height(ROW_HEIGHT);
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.label(theme::mono(format_time(e.timestamp)).color(theme::MUTED));
                                ui.add_sized(
                                    [56.0, ROW_HEIGHT],
                                    egui::Label::new(
                                        theme::mono(format!("[{}]", e.source.name())).color(source_color(e)),
                                    )
                                    .truncate(),
                                );
                                if e.expandable() {
                                    ui.add(theme::Icon::ChevronRight.image(12.0, theme::MUTED));
                                }
                                ui.add(egui::Label::new(theme::mono(summary(e)).color(color)).truncate());
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    theme::row_line(ui, r.rect);
                    if r.clicked() {
                        self.selected = if on { None } else { Some(e.sequence) };
                    }
                }
            },
        );
    }

    fn detail(&self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, e: &LogEntry) {
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::title("Detalhes"));
                ui.label(theme::small(format!("{} · isolate {}", format_time(e.timestamp), e.isolate)));
            });
            ui.add_space(4.0);
            ui.label(theme::mono(&e.message));
            if let Some(err) = &e.error {
                ui.label(theme::mono(err).color(theme::RED));
            }
            for f in &e.stack_trace {
                ui.horizontal(|ui| {
                    if f.location.is_some() {
                        let r = ui.add(
                            egui::Button::image_and_text(
                                theme::Icon::OpenExternal.image(12.0, theme::BLUE),
                                theme::mono(&f.text).color(theme::BLUE),
                            )
                            .frame(false),
                        );
                        if r.on_hover_text("Abrir no editor").clicked() {
                            svc.open_frame(id, f);
                        }
                    } else {
                        ui.label(theme::mono(&f.text).color(theme::MUTED));
                    }
                });
            }
        });
    }

    fn eval_box(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId) {
        let evals: Vec<EvaluationView> = svc.evaluations(id);
        for e in evals.iter().rev().take(5).rev() {
            ui.label(theme::mono(format!("> {}", e.expression)).color(theme::BLUE));
            match e.state {
                EvaluationState::Running => ui.label(theme::muted("…")),
                EvaluationState::Succeeded => ui.label(theme::mono(e.result_text.as_deref().unwrap_or(""))),
                EvaluationState::Failed => {
                    ui.label(theme::mono(e.error_text.as_deref().unwrap_or("")).color(theme::RED))
                }
            };
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(theme::mono(">").color(theme::BLUE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::tag(ui, "Enter para executar", theme::TAG_TEXT);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.eval_input(ui, svc, id));
            });
        });
    }

    fn eval_input(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId) {
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.input)
                .hint_text("Avalie uma expressão Dart no app")
                .font(egui::TextStyle::Monospace)
                .frame(false)
                .desired_width(f32::INFINITY),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.input.trim().is_empty() {
            let (svc, id, expr) = (svc.clone(), id.clone(), std::mem::take(&mut self.input));
            tokio::spawn(async move { svc.evaluate(&id, &expr).await });
            r.request_focus();
        }
    }
}
