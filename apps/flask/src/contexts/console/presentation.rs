//! Painel do debug console (SPEC-0003 seção 8).
use super::application::{ConsoleService, EvaluationView};
use super::domain::{EvaluationState, LogEntry, LogLevel, LogSource};
use crate::shared_kernel::SessionId;
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const EMPTY: &str = "Nenhuma saída ainda.";
pub const NO_MATCH: &str = "Nenhuma entrada corresponde aos filtros.";
const ROW_HEIGHT: f32 = 18.0;

/// `HH:MM:SS.mmm` in local time.
pub fn format_time(ms: i64) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S%.3f").to_string())
}

fn level_color(l: LogLevel) -> egui::Color32 {
    match l {
        LogLevel::Severe | LogLevel::Shout => egui::Color32::LIGHT_RED,
        LogLevel::Warning => egui::Color32::YELLOW,
        LogLevel::Info | LogLevel::Config => egui::Color32::LIGHT_GRAY,
        _ => egui::Color32::GRAY,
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
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("level").selected_text(filter.min_level.name()).show_ui(ui, |ui| {
                for l in LogLevel::ALL {
                    ui.selectable_value(&mut filter.min_level, l, l.name());
                }
            });
            for s in LogSource::ALL {
                let mut on = filter.sources.contains(&s);
                if ui.checkbox(&mut on, s.name()).changed() {
                    if on {
                        filter.sources.insert(s)
                    } else {
                        filter.sources.remove(&s)
                    };
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.text).hint_text("Filtrar texto").desired_width(160.0));
            filter.text.clone_from(&self.text);
            if ui.button("Limpar").clicked() {
                svc.clear(id);
                self.selected = None;
            }
            ui.weak(format!(
                "{} de {}{}",
                view.entries.len(),
                view.total_count,
                if view.dropped_count > 0 { format!(" ({} descartadas)", view.dropped_count) } else { String::new() }
            ));
        });
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        ui.separator();
        self.eval_box(ui, svc, id);
        let selected = view.entries.iter().find(|e| Some(e.sequence) == self.selected).cloned();
        if let Some(e) = &selected {
            egui::TopBottomPanel::bottom("log_detail")
                .resizable(true)
                .show_inside(ui, |ui| self.detail(ui, svc, id, e));
        }
        if view.entries.is_empty() {
            ui.label(if view.total_count == 0 { EMPTY } else { NO_MATCH });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true).show_rows(
            ui,
            ROW_HEIGHT,
            view.entries.len(),
            |ui, range| {
                for e in &view.entries[range] {
                    let line = format!("{}  {}  {}", format_time(e.timestamp), e.isolate, summary(e));
                    let text = egui::RichText::new(line).monospace().color(level_color(e.level));
                    if ui.selectable_label(Some(e.sequence) == self.selected, text).clicked() {
                        self.selected = Some(e.sequence);
                    }
                }
            },
        );
    }

    fn detail(&self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, e: &LogEntry) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.monospace(&e.message);
            if let Some(err) = &e.error {
                ui.monospace(err);
            }
            for f in &e.stack_trace {
                let r = ui.add(
                    egui::Label::new(egui::RichText::new(&f.text).monospace().underline()).sense(egui::Sense::click()),
                );
                if f.location.is_some() && r.clicked() {
                    svc.open_frame(id, f);
                }
            }
        });
    }

    fn eval_box(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId) {
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.input)
                .hint_text("Avaliar expressão Dart")
                .desired_width(f32::INFINITY),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.input.trim().is_empty() {
            let (svc, id, expr) = (svc.clone(), id.clone(), std::mem::take(&mut self.input));
            tokio::spawn(async move { svc.evaluate(&id, &expr).await });
            r.request_focus();
        }
        let evals: Vec<EvaluationView> = svc.evaluations(id);
        for e in evals.iter().rev().take(5).rev() {
            ui.monospace(format!("> {}", e.expression));
            match e.state {
                EvaluationState::Running => ui.weak("…"),
                EvaluationState::Succeeded => ui.monospace(e.result_text.as_deref().unwrap_or("")),
                EvaluationState::Failed => {
                    ui.colored_label(egui::Color32::LIGHT_RED, e.error_text.as_deref().unwrap_or(""))
                }
            };
        }
    }
}
