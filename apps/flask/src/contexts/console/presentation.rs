//! Painel do debug console (SPEC-0003 e SPEC-0011 seção 8).
use super::application::{ConsoleService, ConsoleView, EvaluationView, Expansion};
use super::domain::{EvaluationState, LogEntry, LogLevel, LogSource, StructuredValue};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;

pub const EMPTY: &str = "Nenhuma saída ainda.";
pub const NO_MATCH: &str = "Nenhuma entrada corresponde aos filtros.";
pub const OBJECT_UNAVAILABLE: &str = "objeto não está mais disponível";
const ROW_HEIGHT: f32 = 26.0;
const ISOLATE_COLUMN: f32 = 96.0;
/// How long "Copiado" replaces "Copiar" after a copy, in seconds.
const COPIED_FEEDBACK: f64 = 1.5;

/// Toggles `item` in a filter set where empty means "all of `all`".
/// Checking the last unchecked item goes back to empty.
pub fn toggle_member<T: Eq + Hash + Clone>(set: &mut HashSet<T>, all: &[T], item: &T) {
    if set.is_empty() {
        set.extend(all.iter().filter(|i| *i != item).cloned());
    } else if !set.remove(item) {
        set.insert(item.clone());
        if all.iter().all(|i| set.contains(i)) {
            set.clear();
        }
    }
}

/// Details as JSON for "Copiar"; objects become their preview text.
pub fn details_json(v: &StructuredValue) -> Value {
    match v {
        StructuredValue::Text(t) => Value::String(t.clone()),
        StructuredValue::Object { preview, .. } => Value::String(preview.clone()),
        StructuredValue::Fields(f) => {
            Value::Object(f.iter().map(|(k, v)| (k.clone(), details_json(v))).collect::<Map<_, _>>())
        }
    }
}

fn copy_text(e: &LogEntry) -> String {
    match &e.details {
        Some(d) => format!("{}\n{}", e.message, serde_json::to_string_pretty(&details_json(d)).unwrap_or_default()),
        None => e.message.clone(),
    }
}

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
    /// Sequence of the entry last copied and when (egui time).
    copied: Option<(u64, f64)>,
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
        if view.isolates.len() > 1 || !view.loggers.is_empty() {
            egui::SidePanel::left("console_facets")
                .resizable(false)
                .exact_width(200.0)
                .frame(theme::bar(theme::BG, egui::Margin::symmetric(12, 12)))
                .show_inside(ui, |ui| facets(ui, &view, &mut filter));
        }
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        egui::TopBottomPanel::bottom("console_eval")
            .frame(theme::bar(theme::SIDEBAR, egui::Margin::symmetric(16, 10)))
            .show_separator_line(true)
            .show_inside(ui, |ui| self.eval_box(ui, svc, id));
        let selected = view.entries.iter().find(|e| Some(e.sequence) == self.selected).cloned();
        if let Some(e) = &selected {
            egui::SidePanel::right("log_detail")
                .resizable(true)
                .default_width(380.0)
                .frame(theme::bar(theme::SURFACE, egui::Margin::symmetric(16, 12)))
                .show_inside(ui, |ui| self.detail(ui, svc, id, e));
        }
        let show_isolate = view.isolates.len() > 1;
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
                                if show_isolate {
                                    let exited = view.exited_isolates.contains(&e.isolate_id);
                                    ui.add_sized(
                                        [ISOLATE_COLUMN, ROW_HEIGHT],
                                        egui::Label::new(theme::mono(&e.isolate).color(if exited {
                                            theme::MUTED
                                        } else {
                                            theme::TEXT_SOFT
                                        }))
                                        .truncate(),
                                    )
                                    .on_hover_text(if exited {
                                        "Isolate encerrado"
                                    } else {
                                        "Isolate"
                                    });
                                }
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

    fn detail(&mut self, ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, e: &LogEntry) {
        let now = ui.input(|i| i.time);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::title("Detalhes"));
                ui.label(theme::small(format!("{} · isolate {}", format_time(e.timestamp), e.isolate)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let copied = self.copied.is_some_and(|(seq, at)| seq == e.sequence && now - at < COPIED_FEEDBACK);
                    let label = if copied { "Copiado" } else { "Copiar" };
                    if ui.button(label).on_hover_text("Copia a mensagem e os detalhes em JSON").clicked() {
                        ui.ctx().copy_text(copy_text(e));
                        self.copied = Some((e.sequence, now));
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED_FEEDBACK));
                    }
                });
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
            if let Some(StructuredValue::Fields(fields)) = &e.details {
                ui.add_space(8.0);
                for (name, value) in fields {
                    field(ui, svc, id, &e.isolate_id, name, value, e.sequence);
                }
            }
        });
    }
}

/// Isolate and logger filters, as checkboxes (SPEC-0011 section 8).
fn facets(ui: &mut egui::Ui, view: &ConsoleView, filter: &mut super::application::ConsoleFilter) {
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        if view.isolates.len() > 1 {
            ui.label(theme::small("Isolates"));
            let all: Vec<String> = view.isolates.iter().map(|i| i.id.clone()).collect();
            for iso in &view.isolates {
                let mut on = filter.isolates.is_empty() || filter.isolates.contains(&iso.id);
                let exited = view.exited_isolates.contains(&iso.id);
                let text = egui::RichText::new(&iso.name).color(if exited { theme::MUTED } else { theme::TEXT });
                let r = ui.checkbox(&mut on, text);
                if r.on_hover_text(if exited { "Isolate encerrado" } else { iso.id.as_str() }).changed() {
                    toggle_member(&mut filter.isolates, &all, &iso.id);
                }
            }
            ui.add_space(12.0);
        }
        if !view.loggers.is_empty() {
            ui.label(theme::small("Loggers"));
            for name in &view.loggers {
                // Empty = all entries, so a box starts unchecked: checking narrows to `logging` entries.
                let mut on = filter.loggers.contains(name);
                if ui.checkbox(&mut on, name.as_str()).changed() {
                    if on {
                        filter.loggers.insert(name.clone())
                    } else {
                        filter.loggers.remove(name)
                    };
                }
            }
        }
    });
}

/// One name/value pair of the details tree; objects expand on demand.
fn field(
    ui: &mut egui::Ui,
    svc: &Arc<ConsoleService>,
    id: &SessionId,
    isolate_id: &str,
    name: &str,
    value: &StructuredValue,
    salt: u64,
) {
    match value {
        StructuredValue::Text(t) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::mono(format!("{name}:")).color(theme::MUTED));
                ui.label(theme::mono(t));
            });
        }
        StructuredValue::Fields(fields) => {
            egui::CollapsingHeader::new(theme::mono(name)).id_salt((salt, name)).show(ui, |ui| {
                for (n, v) in fields {
                    field(ui, svc, id, isolate_id, n, v, salt);
                }
            });
        }
        StructuredValue::Object { id: object_id, preview } => {
            let header = egui::CollapsingHeader::new(
                egui::RichText::new(format!("{name}: {preview}")).monospace().color(theme::BLUE),
            )
            .id_salt((salt, name, object_id.as_str()));
            header.show(ui, |ui| match svc.expansion(id, isolate_id, object_id) {
                None => {
                    let (svc, id, iso, obj) = (svc.clone(), id.clone(), isolate_id.to_string(), object_id.clone());
                    tokio::spawn(async move { svc.expand_object(&id, &iso, &obj).await });
                    ui.label(theme::muted("carregando…"));
                }
                Some(Expansion::Loading) => {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    ui.label(theme::muted("carregando…"));
                }
                Some(Expansion::Unavailable) => {
                    ui.label(theme::muted(OBJECT_UNAVAILABLE));
                }
                Some(Expansion::Loaded(fields)) if fields.is_empty() => {
                    ui.label(theme::muted("sem campos"));
                }
                Some(Expansion::Loaded(fields)) => {
                    for (n, v) in &fields {
                        field(ui, svc, id, isolate_id, n, v, salt);
                    }
                }
            });
        }
    }
}

impl ConsolePanel {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_from_all_narrows_and_rechecking_everything_goes_back_to_all() {
        let all = ["a".to_string(), "b".to_string()];
        let mut set = HashSet::new();
        toggle_member(&mut set, &all, &all[1]);
        assert_eq!(set, HashSet::from(["a".to_string()]));
        toggle_member(&mut set, &all, &all[1]);
        assert!(set.is_empty());
    }

    #[test]
    fn spec_0011_copy_has_the_message_and_details_as_json() {
        let d = StructuredValue::Fields(vec![("user".into(), StructuredValue::Text("a".into()))]);
        assert_eq!(details_json(&d), serde_json::json!({"user": "a"}));
    }
}
