//! Painel do debug console (SPEC-0003 e SPEC-0011 seção 8).
use super::application::{ConsoleService, ConsoleView, EvaluationView, Expansion, LogExport};
use super::domain::{
    EvaluationState, LevelBand, LogEntry, LogFileSink, LogFileState, LogLevel, LogSource, StructuredValue,
    group_by_logger,
};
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
/// Fits "[logging]" in SF Mono.
const SOURCE_COLUMN: f32 = 72.0;
/// How long "Copiado" replaces "Copiar" after a copy, in seconds.
const COPIED_FEEDBACK: f64 = 1.5;

/// One line of the list: an entry, or a logger group's header when grouped (SPEC-0030).
#[derive(Clone, Debug, PartialEq)]
pub enum ListRow {
    Group { key: String, count: usize, collapsed: bool },
    Entry(Arc<LogEntry>),
}

/// The visible entries as list rows; a collapsed group keeps only its header.
pub fn list_rows(entries: &[Arc<LogEntry>], grouped: bool, collapsed: &HashSet<String>) -> Vec<ListRow> {
    if !grouped {
        return entries.iter().cloned().map(ListRow::Entry).collect();
    }
    let mut rows = vec![];
    for g in group_by_logger(entries) {
        let folded = collapsed.contains(&g.key);
        rows.push(ListRow::Group { key: g.key, count: g.entries.len(), collapsed: folded });
        if !folded {
            rows.extend(g.entries.into_iter().map(ListRow::Entry));
        }
    }
    rows
}

/// "N entradas · M erros" (errors = the `severe` band).
pub fn status_line(view: &ConsoleView) -> String {
    let errors = view.band_counts.iter().find(|(b, _)| *b == LevelBand::Severe).map_or(0, |(_, n)| *n);
    format!("{} entradas · {} erros", group_digits(view.total_count as u64), group_digits(errors as u64))
}

fn band_color(b: LevelBand) -> egui::Color32 {
    match b {
        LevelBand::Warning => theme::WARN,
        LevelBand::Severe => theme::RED,
        _ => theme::TAG_TEXT,
    }
}

/// `1.204` (pt-BR digit grouping).
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Line under "Salvar em disco" (SPEC-0029 section 8).
pub fn log_file_status(s: &LogFileSink) -> String {
    match s.state() {
        LogFileState::Failed(reason) => format!("Gravação parou: {reason}"),
        _ => format!("{} entradas gravadas", group_digits(s.written_count())),
    }
}

/// End message of "Exportar".
pub fn export_status(e: &LogExport) -> String {
    match e {
        LogExport::Running => "Exportando…".into(),
        LogExport::Done { path, .. } => format!("Log exportado em {}", path.display()),
        LogExport::Failed(reason) => format!("Falha ao exportar log: {reason}"),
    }
}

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
    /// "Agrupar por logger" and the groups folded by the user.
    grouped: bool,
    collapsed: HashSet<String>,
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
                let running = view.export == Some(LogExport::Running);
                let export = egui::Button::new(egui::RichText::new("Exportar").size(12.0));
                if ui.add_enabled(!view.entries.is_empty() && !running, export).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("flask.log")
                        .add_filter("Texto", &["log"])
                        .add_filter("JSON Lines", &["jsonl"])
                        .save_file()
                {
                    let (svc, id) = (svc.clone(), id.clone());
                    tokio::spawn(async move { svc.export(&id, path).await });
                }
                if let Some(e) = &view.export {
                    let color = if matches!(e, LogExport::Failed(_)) { theme::RED } else { theme::MUTED };
                    ui.label(theme::small(export_status(e)).color(color));
                }
                theme::search_field(ui, &mut self.text, "Filtrar texto", 200.0);
                filter.text.clone_from(&self.text);
                ui.label(theme::muted(format!("{} de {}", view.entries.len(), view.total_count)));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                    let all = filter.min_level == LogLevel::Finest;
                    if theme::chip(ui, format!("Tudo {}", group_digits(view.total_count as u64)), all) {
                        filter.min_level = LogLevel::Finest;
                    }
                    for (band, n) in &view.band_counts {
                        let on = filter.min_level == band.min_level();
                        let label = format!("{} {}", band.label(), group_digits(*n as u64));
                        if theme::chip_tinted(ui, label, on, band_color(*band)) {
                            filter.min_level = band.min_level();
                        }
                    }
                    ui.add_space(4.0);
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
                    ui.allocate_ui(egui::vec2(176.0, theme::ROW_HEIGHT), |ui| {
                        if theme::switch(ui, self.grouped, "Agrupar por logger") {
                            self.grouped = !self.grouped;
                        }
                    });
                    if view.dropped_count > 0 {
                        let text = format!("{} entradas antigas descartadas", view.dropped_count);
                        ui.label(theme::muted(text).color(theme::WARN));
                    }
                });
            });
        });
        egui::SidePanel::left("console_facets")
            .resizable(false)
            .exact_width(200.0)
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(12, 12)))
            .show_inside(ui, |ui| {
                log_file(ui, svc, id, view.log_file.as_ref());
                facets(ui, &view, &mut filter);
            });
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        egui::TopBottomPanel::bottom("console_status")
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(16, 4)))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                ui.label(theme::small(status_line(&view)).color(theme::MUTED));
            });
        egui::TopBottomPanel::bottom("console_eval")
            .frame(theme::bar(theme::WELL, egui::Margin::symmetric(16, 10)))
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
        let rows = list_rows(&view.entries, self.grouped, &self.collapsed);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true).show_rows(
            ui,
            ROW_HEIGHT,
            rows.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &rows[range] {
                    let e = match row {
                        ListRow::Entry(e) => e,
                        ListRow::Group { key, count, collapsed } => {
                            if group_header(ui, key, *count, *collapsed) && !self.collapsed.remove(key) {
                                self.collapsed.insert(key.clone());
                            }
                            continue;
                        }
                    };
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
                                    [SOURCE_COLUMN, ROW_HEIGHT],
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

/// Header of a logger group; returns true when clicked (fold or unfold).
fn group_header(ui: &mut egui::Ui, key: &str, count: usize, collapsed: bool) -> bool {
    let r = egui::Frame::new()
        .fill(theme::SURFACE)
        .inner_margin(egui::Margin::symmetric(16, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ROW_HEIGHT);
            ui.horizontal_centered(|ui| {
                let icon = if collapsed { theme::Icon::ChevronRight } else { theme::Icon::ChevronDown };
                ui.add(icon.image(12.0, theme::TEXT_SOFT));
                ui.label(theme::mono(key).color(theme::TEXT));
                ui.label(theme::small(group_digits(count as u64)).color(theme::MUTED));
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    theme::row_line(ui, r.rect);
    r.clicked()
}

/// "Arquivo" section: the "Salvar em disco" switch (SPEC-0029 section 8).
fn log_file(ui: &mut egui::Ui, svc: &Arc<ConsoleService>, id: &SessionId, sink: Option<&LogFileSink>) {
    ui.label(theme::small("Arquivo"));
    let on = sink.is_some_and(LogFileSink::is_active);
    if theme::switch(ui, on, "Salvar em disco") {
        if on {
            svc.stop_log_file(id);
        } else if let Some(path) = rfd::FileDialog::new()
            .set_file_name("flask.log")
            .add_filter("Texto", &["log"])
            .add_filter("JSON Lines", &["jsonl"])
            .save_file()
        {
            svc.start_log_file(id, path);
        }
    }
    if let Some(s) = sink.filter(|s| *s.state() != LogFileState::Closed) {
        ui.add(egui::Label::new(theme::small(s.path.display().to_string()).color(theme::MUTED)).truncate());
        let failed = matches!(s.state(), LogFileState::Failed(_));
        ui.label(theme::small(log_file_status(s)).color(if failed { theme::RED } else { theme::TEXT_SOFT }));
    }
    ui.add_space(12.0);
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
                let count = view.logger_counts.get(name).copied().unwrap_or(0);
                let changed = ui
                    .horizontal(|ui| {
                        let c = ui.checkbox(&mut on, name.as_str()).changed();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(theme::small(group_digits(count as u64)).color(theme::MUTED));
                        });
                        c
                    })
                    .inner;
                if changed {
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

    #[test]
    fn spec_0029_status_texts() {
        assert_eq!(group_digits(1204), "1.204");
        assert_eq!(group_digits(25_000_000), "25.000.000");
        assert_eq!(group_digits(7), "7");
        let done = LogExport::Done { path: "/tmp/a.log".into(), count: 3 };
        assert_eq!(export_status(&done), "Log exportado em /tmp/a.log");
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(1204);
        assert_eq!(log_file_status(&s), "1.204 entradas gravadas");
        s.fail("disco cheio".into());
        assert_eq!(log_file_status(&s), "Gravação parou: disco cheio");
    }

    fn entry(seq: u64, logger: Option<&str>) -> Arc<LogEntry> {
        Arc::new(LogEntry {
            sequence: seq,
            timestamp: 0,
            isolate_id: "i".into(),
            isolate: "main".into(),
            source: LogSource::Stdout,
            level: LogLevel::Info,
            logger_name: logger.map(Into::into),
            message: String::new(),
            error: None,
            stack_trace: vec![],
            details: None,
        })
    }

    #[test]
    fn spec_0030_ca_07_a_collapsed_group_hides_only_its_entries() {
        let entries = [entry(0, Some("http")), entry(1, Some("auth")), entry(2, Some("http"))];
        let collapsed: HashSet<String> = ["http".to_string()].into();
        let rows = list_rows(&entries, true, &collapsed);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], ListRow::Group { key: "http".into(), count: 2, collapsed: true });
        assert_eq!(rows[1], ListRow::Group { key: "auth".into(), count: 1, collapsed: false });
        assert_eq!(rows[2], ListRow::Entry(entries[1].clone()));
        assert_eq!(list_rows(&entries, false, &collapsed).len(), 3);
    }

    #[test]
    fn spec_0030_status_line_counts_entries_and_errors() {
        let view = ConsoleView {
            total_count: 1204,
            band_counts: vec![(LevelBand::Info, 1195), (LevelBand::Severe, 9)],
            ..Default::default()
        };
        assert_eq!(status_line(&view), "1.204 entradas · 9 erros");
    }
}
