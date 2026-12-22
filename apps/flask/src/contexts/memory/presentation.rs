//! Painel do monitor de memória (SPEC-0006 seção 8, SPEC-0008), no sistema visual do artefato de referência (ADR-0010).
use super::application::{MemoryService, MemoryView, POLL_INTERVAL};
use super::domain::{
    AllocationSnapshot, GcEvent, GcSpace, MemorySample, Millis, RETAINING_PATH_LIMIT, RetainingPath, RetentionState,
    allocation_diff,
};
use crate::shared_kernel::{SessionId, now_ms, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const EMPTY_CLASSES: &str = "Capture um perfil de alocação para ver as classes.";
pub const RETENTION_LOADING: &str = "Buscando uma instância…";
pub const NO_INSTANCES: &str = "Nenhuma instância viva agora; capture um perfil novo.";
const WINDOWS_S: [(i64, &str); 3] = [(60, "1 min"), (300, "5 min"), (600, "10 min")];
const CHART_HEIGHT: f32 = 220.0;
const ROW_HEIGHT: f32 = 22.0;
/// The chart's right edge trails the wall clock by a bit more than one poll, so each new
/// sample slides in from the edge instead of the whole window jumping when it lands.
/// Pixels at each side of the plot where series are drawn but clipped away, so points entering on the
/// right and leaving on the left are never seen being created or dropped.
const CHART_EDGE_HIDDEN: f32 = 32.0;
/// Width of the soft fade into the panel at each side of the plot.
const CHART_FADE: f32 = 28.0;
const CHART_LAG_MS: i64 = POLL_INTERVAL.as_millis() as i64 * 3 / 2;
/// SPEC-0008: GCs this close to the inspected sample are listed in its tooltip.
const GC_NEAR_MS: Millis = 1_000;

/// SPEC-0008: the sample closest to `t` (ties go to the older one), by binary search over the
/// time-ordered samples, so hovering the 10 min window stays O(log n) per frame.
pub fn nearest_sample(samples: &[MemorySample], t: Millis) -> Option<&MemorySample> {
    let i = samples.partition_point(|s| s.timestamp < t);
    match (i.checked_sub(1).map(|j| &samples[j]), samples.get(i)) {
        (Some(before), Some(after)) => Some(if t - before.timestamp <= after.timestamp - t { before } else { after }),
        (before, after) => before.or(after),
    }
}

pub fn format_mb(bytes: i64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn format_delta(v: i64) -> String {
    format!("{v:+}")
}

fn format_clock(ms: Millis) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S").to_string())
}

type Series = (&'static str, egui::Color32, fn(&MemorySample) -> Option<i64>);

const SERIES: [Series; 4] = [
    ("Heap", theme::CHART_BLUE, |s| Some(s.heap_usage)),
    ("Capacidade", theme::MUTED, |s| Some(s.heap_capacity)),
    ("Externa", theme::CHART_RASTER, |s| Some(s.external_usage)),
    ("RSS", theme::GREEN, |s| s.rss),
];

pub struct MemoryPanel {
    window_s: i64,
    /// While set, the chart stops following new samples (sampling goes on).
    paused_at: Option<Millis>,
    /// Timestamp of the sample pinned by a click on the chart (SPEC-0008 `inspected`).
    pinned: Option<Millis>,
    gc_before: bool,
    compare: bool,
    /// Snapshot ids the user picked, oldest pick first (at most two).
    picked: Vec<u32>,
    search: String,
    /// Class whose retention panel is open, with the profile it belongs to (SPEC-0032).
    retention_of: Option<(u32, String)>,
}

impl Default for MemoryPanel {
    fn default() -> Self {
        Self {
            window_s: 60,
            paused_at: None,
            pinned: None,
            gc_before: true,
            compare: false,
            picked: vec![],
            search: String::new(),
            retention_of: None,
        }
    }
}

impl MemoryPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId) {
        let view = svc.view(id);
        theme::tool_bar(ui, "memory_bar", |ui| self.bar(ui, svc, id, &view));
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                theme::panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.current(ui, &view);
                    self.chart(ui, &view);
                    legend(ui, &view);
                });
                theme::panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.snapshots(ui, svc, id, &view);
                });
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        {
            if self.paused_at.is_some() {
                if ui.add(theme::primary_button("Retomar", theme::Icon::Play)).clicked() {
                    self.resume();
                }
            } else if theme::icon_button(ui, theme::Icon::Pause, "Pausar").clicked() {
                self.paused_at = Some(now_ms() - CHART_LAG_MS);
            }
            if ui.add_enabled(!view.busy, egui::Button::new("Forçar GC")).clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.force_gc(&id).await });
            }
            if ui.add_enabled(!view.busy, theme::primary_button("Capturar perfil", theme::Icon::Play)).clicked() {
                let (svc, id, gc) = (svc.clone(), id.clone(), self.gc_before);
                tokio::spawn(async move { svc.capture_snapshot(&id, gc).await });
            }
            ui.checkbox(&mut self.gc_before, "Forçar GC antes");
            for (secs, label) in WINDOWS_S {
                if theme::chip(ui, label, self.window_s == secs) {
                    self.window_s = secs;
                }
            }
            if let Some(f) = &view.failure {
                theme::tag_on(ui, f, theme::RED, theme::ERR_BG);
            }
        }
    }

    /// Block header: title, what it measures and the current heap, set large.
    fn current(&self, ui: &mut egui::Ui, view: &MemoryView) {
        ui.horizontal(|ui| {
            ui.label(theme::title("Memória"));
            ui.label(theme::muted("heap, memória externa e RSS"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let heap = view.samples.last().map_or("—".to_string(), |s| format_mb(s.heap_usage));
                ui.label(theme::reading(heap));
            });
        });
    }

    /// SPEC-0008: a click on the chart pins the sample nearest `t` and pauses at `end`; a click while
    /// something is pinned releases it and the chart scrolls again.
    fn click_chart(&mut self, samples: &[MemorySample], t: Millis, end: Millis) {
        if self.pinned.is_some() {
            return self.resume();
        }
        if let Some(s) = nearest_sample(samples, t) {
            self.pinned = Some(s.timestamp);
            self.paused_at = Some(end);
        }
    }

    fn resume(&mut self) {
        self.paused_at = None;
        self.pinned = None;
    }

    fn chart(&mut self, ui: &mut egui::Ui, view: &MemoryView) {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART_HEIGHT), egui::Sense::click());
        let painter = ui.painter_at(rect);
        if view.samples.is_empty() {
            return theme_empty(&painter, rect, "Aguardando amostras…");
        }
        let end = self.paused_at.unwrap_or_else(|| {
            ui.ctx().request_repaint(); // SPEC-0006: the window scrolls continuously, every frame
            now_ms() - CHART_LAG_MS
        });
        let start = end - self.window_s * 1000;
        // One sample past each edge keeps the lines running into the (clipped) borders.
        let first = view.samples.iter().rposition(|s| s.timestamp < start).unwrap_or(0);
        let last = view.samples.iter().position(|s| s.timestamp > end).map_or(view.samples.len(), |i| i + 1);
        let visible: Vec<&MemorySample> = view.samples[first..last].iter().collect();
        let target =
            visible.iter().flat_map(|s| SERIES.iter().filter_map(|(_, _, get)| get(s))).max().unwrap_or(1).max(1)
                as f32
                * 1.1;
        // Ease the Y scale too, so a new peak (or one leaving the window) doesn't snap the lines.
        let top = ui.ctx().animate_value_with_time(ui.id().with("memory_chart_top"), target, 0.35);
        let plot = rect.shrink2(egui::vec2(52.0, 14.0)).translate(egui::vec2(24.0, 0.0));
        let track = plot.expand2(egui::vec2(CHART_EDGE_HIDDEN, 0.0));
        let x = |t: Millis| track.left() + (t - start) as f32 / (end - start).max(1) as f32 * track.width();
        let series = painter.with_clip_rect(plot);
        let y = |v: f32| plot.bottom() - v / top * plot.height();
        for i in 0..=4 {
            let v = (top as f64 * i as f64 / 4.0) as i64;
            let yy = y(v as f32);
            painter.hline(plot.x_range(), yy, egui::Stroke::new(1.0_f32, theme::BORDER));
            painter.text(
                egui::pos2(plot.left() - 6.0, yy),
                egui::Align2::RIGHT_CENTER,
                format_mb(v),
                egui::FontId::monospace(10.0),
                theme::MUTED,
            );
        }
        for gc in view.gcs.iter().filter(|g| g.timestamp >= start && g.timestamp <= end) {
            let color = if gc.space == GcSpace::New { theme::BLUE } else { theme::RED };
            series.vline(x(gc.timestamp), plot.y_range(), egui::Stroke::new(1.0_f32, color.gamma_multiply(0.6)));
        }
        for (label, color, get) in SERIES {
            let mut pts: Vec<egui::Pos2> =
                visible.iter().filter_map(|s| get(s).map(|v| egui::pos2(x(s.timestamp), y(v as f32)))).collect();
            // Samples land at an uneven pace (one poll plus VM Service latency), so the newest one can fall
            // short of the right edge. Ease its value in and hold it flat up to the edge: the head then grows
            // smoothly instead of the line ending early and a whole segment popping in when the next sample lands.
            if let (Some(head), Some(v)) = (pts.last_mut(), visible.iter().rev().find_map(|s| get(s))) {
                head.y = y(ui.ctx().animate_value_with_time(ui.id().with(("memory_head", label)), v as f32, 0.3));
                let held = egui::pos2(head.x.max(track.right()), head.y);
                pts.push(held);
            }
            // Only the heap, the figure this chart is read for, gets an area; it fades toward the axis.
            if label == SERIES[0].0 {
                let mut mesh = egui::Mesh::default();
                for (i, p) in pts.iter().enumerate() {
                    mesh.colored_vertex(*p, color.gamma_multiply(0.22));
                    mesh.colored_vertex(egui::pos2(p.x, plot.bottom()), color.gamma_multiply(0.03));
                    if i > 0 {
                        let b = (i * 2) as u32;
                        mesh.add_triangle(b - 2, b - 1, b);
                        mesh.add_triangle(b - 1, b, b + 1);
                    }
                }
                series.add(mesh);
            }
            series.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, color)));
        }
        series.add(theme::edge_fade(plot.with_max_x(plot.left() + CHART_FADE), true));
        series.add(theme::edge_fade(plot.with_min_x(plot.right() - CHART_FADE), false));

        // SPEC-0008: inspection. No motion here: the line follows the pointer many times a minute.
        let t_at = |px: f32| start + ((px - track.left()) / track.width() * (end - start) as f32) as Millis;
        let pointer = resp.hover_pos().filter(|p| plot.contains(*p));
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos().filter(|p| plot.contains(*p))
        {
            self.click_chart(&view.samples, t_at(p.x), end);
        }
        let Some(s) = self.pinned.or(pointer.map(|p| t_at(p.x))).and_then(|t| nearest_sample(&view.samples, t)) else {
            return;
        };
        let sx = x(s.timestamp);
        if !(plot.left()..=plot.right()).contains(&sx) {
            return;
        }
        painter.vline(sx, plot.y_range(), egui::Stroke::new(1.0_f32, theme::TEXT_SOFT));
        for (_, color, get) in SERIES {
            if let Some(v) = get(s) {
                painter.circle(egui::pos2(sx, y(v as f32)), 3.5, color, egui::Stroke::new(1.5_f32, theme::SURFACE));
            }
        }
        // Card beside the line, on whichever side has room; it stays put while pinned.
        let right_side = sx < plot.center().x;
        let (pivot, ax) =
            if right_side { (egui::Align2::LEFT_TOP, sx + 10.0) } else { (egui::Align2::RIGHT_TOP, sx - 10.0) };
        egui::Area::new(ui.id().with("memory_inspected"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(ax, plot.top()))
            .pivot(pivot)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| inspected_tooltip(ui, s, &view.gcs, self.pinned.is_some()))
            });
    }

    fn snapshots(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        self.picked.retain(|id| view.snapshots.iter().any(|s| s.id == *id));
        ui.horizontal(|ui| {
            ui.label(theme::title("Alocações por classe"));
            if let Some(last) = view.snapshots.last() {
                ui.label(theme::muted(format!("último perfil às {}", format_clock(last.taken_at))));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::small("Perfis"));
            for s in &view.snapshots {
                let label = format!("#{} {}", s.id, format_clock(s.taken_at));
                if theme::chip(ui, label, self.picked.contains(&s.id)) {
                    toggle(&mut self.picked, s.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if theme::chip(ui, "Comparar os dois escolhidos", self.compare) {
                self.compare = !self.compare;
            }
            theme::search_field(ui, &mut self.search, "Buscar classe", 220.0);
        });
        ui.add_space(6.0);
        let find = |id: u32| view.snapshots.iter().find(|s| s.id == id);
        let rows = match (self.compare, self.picked.as_slice()) {
            (true, [a, b]) => {
                let (a, b) = (find(*a), find(*b));
                a.zip(b).map(|(a, b)| diff_rows(a, b))
            }
            (false, [.., last]) => find(*last).map(plain_rows),
            _ => None,
        };
        // Retention belongs to the profile shown alone (SPEC-0032 CA-06).
        let shown = match (self.compare, self.picked.as_slice()) {
            (false, [.., last]) => find(*last),
            _ => None,
        };
        if self.retention_of.as_ref().is_some_and(|(s, _)| shown.is_none_or(|p| p.id != *s)) {
            self.retention_of = None;
        }
        let Some(rows) = rows else {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(theme::muted(EMPTY_CLASSES)));
            ui.add_space(12.0);
            return;
        };
        let needle = self.search.to_lowercase();
        let rows: Vec<_> =
            rows.into_iter().filter(|r| needle.is_empty() || r.name.to_lowercase().contains(&needle)).collect();
        let (c1, c2) = if self.compare { ("Δ instâncias", "Δ bytes") } else { ("Instâncias", "Bytes") };
        ui.horizontal(|ui| {
            for (w, h) in [(120.0, c1), (120.0, c2)] {
                ui.add_sized([w, 28.0], egui::Label::new(theme::small(h)));
            }
            if shown.is_some() {
                ui.add_sized([RETAINED_BY_WIDTH, 28.0], egui::Label::new(theme::small("Retida por")));
            }
            ui.label(theme::small("Classe · biblioteca"));
        });
        theme::header_line(ui);
        egui::ScrollArea::vertical().id_salt("memory_classes").max_height(320.0).show_rows(
            ui,
            ROW_HEIGHT,
            rows.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &rows[range] {
                    let r = ui.horizontal(|ui| {
                        let (i, b) = if self.compare {
                            (format_delta(row.instances), format_delta(row.bytes))
                        } else {
                            (row.instances.to_string(), format_mb(row.bytes))
                        };
                        ui.add_sized([120.0, ROW_HEIGHT], egui::Label::new(theme::mono(i)));
                        ui.add_sized([120.0, ROW_HEIGHT], egui::Label::new(theme::mono(b)));
                        if let Some(p) = shown {
                            ui.allocate_ui(egui::vec2(RETAINED_BY_WIDTH, ROW_HEIGHT), |ui| {
                                self.retained_by(ui, svc, id, p, row);
                            });
                        }
                        ui.add(egui::Label::new(theme::mono(&row.name)).truncate());
                        ui.label(theme::muted(&row.lib));
                    });
                    theme::row_line(ui, r.response.rect.with_max_x(ui.max_rect().right()));
                }
            },
        );
        self.retention_panel(ui, svc, id, view);
    }
}

const RETAINED_BY_WIDTH: f32 = 150.0;

impl MemoryPanel {
    /// "Retida por" cell: the first retainer once asked for, else the "Ver retenção" button.
    fn retained_by(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<MemoryService>,
        id: &SessionId,
        profile: &AllocationSnapshot,
        row: &Row,
    ) {
        if row.class_id.is_empty() {
            return;
        }
        let state = profile.retention.get(&row.class_id);
        let text = match state {
            None => {
                let ask = egui::Button::new(egui::RichText::new("Ver retenção").size(11.0)).small();
                if ui.add(ask).clicked() {
                    self.retention_of = Some((profile.id, row.class_id.clone()));
                    let (svc, id, snapshot, class) = (svc.clone(), id.clone(), profile.id, row.class_id.clone());
                    tokio::spawn(async move { svc.show_retention(&id, snapshot, &class).await });
                }
                return;
            }
            Some(RetentionState::Loading) => "…".to_string(),
            Some(RetentionState::Found(p)) => p.first_retainer(),
            Some(RetentionState::NoInstances) => "—".to_string(),
            Some(RetentionState::Failed(_)) => "falhou".to_string(),
        };
        let link = egui::Button::new(theme::mono(text).color(theme::BLUE)).frame(false);
        if ui.add(link).on_hover_text("Ver o caminho de retenção").clicked() {
            self.retention_of = Some((profile.id, row.class_id.clone()));
        }
    }

    /// "Retenção · <Classe>" (SPEC-0032 section 8), below the table.
    fn retention_panel(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        let Some((snapshot, class_id)) = self.retention_of.clone() else { return };
        let Some(profile) = view.snapshots.iter().find(|s| s.id == snapshot) else { return };
        let Some(state) = profile.retention.get(&class_id) else { return };
        let name = profile.classes.iter().find(|c| c.class_id == class_id).map_or("", |c| c.class_name.as_str());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(theme::title(format!("Retenção · {name}")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::Close, "Fechar").clicked() {
                    self.retention_of = None;
                }
            });
        });
        match state {
            RetentionState::Loading => {
                ui.label(theme::muted(RETENTION_LOADING));
            }
            RetentionState::NoInstances => {
                ui.label(theme::muted(NO_INSTANCES));
            }
            RetentionState::Failed(e) => {
                ui.label(egui::RichText::new(e).size(12.0).color(theme::RED));
                if ui.button("Tentar de novo").clicked() {
                    let (svc, id) = (svc.clone(), id.clone());
                    tokio::spawn(async move { svc.show_retention(&id, snapshot, &class_id).await });
                }
            }
            RetentionState::Found(path) => path_lines(ui, svc, id, path),
        }
    }
}

/// The path from the target to the root, one link per line; links with a class open its source.
fn path_lines(ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, path: &RetainingPath) {
    for (i, e) in path.elements.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(theme::mono(if i == 0 { "  " } else { "← " }).color(theme::MUTED));
            let label = theme::mono(e.label()).color(if i == 0 { theme::TEXT } else { theme::TEXT_SOFT });
            match &e.class_id {
                Some(class) => {
                    if ui.add(egui::Button::new(label).frame(false)).on_hover_text("Abrir no editor").clicked() {
                        let (svc, id, class) = (svc.clone(), id.clone(), class.clone());
                        tokio::spawn(async move { svc.open_class(&id, &class).await });
                    }
                }
                None => {
                    ui.label(label);
                }
            }
        });
    }
    ui.label(theme::mono(format!("raiz: {}", path.gc_root_type)).color(theme::MUTED));
    if path.truncated {
        ui.label(theme::small(format!("caminho cortado em {RETAINING_PATH_LIMIT} elos")).color(theme::WARN));
    }
}

fn inspected_tooltip(ui: &mut egui::Ui, s: &MemorySample, gcs: &[GcEvent], pinned: bool) {
    ui.label(theme::title(format_clock(s.timestamp)));
    egui::Grid::new("memory_tip").num_columns(3).spacing([8.0, 2.0]).show(ui, |ui| {
        for (label, color, get) in SERIES {
            theme::swatch(ui, color);
            ui.label(theme::muted(label));
            ui.label(theme::mono(get(s).map_or("—".to_string(), format_mb)));
            ui.end_row();
        }
    });
    for gc in gcs.iter().filter(|g| (g.timestamp - s.timestamp).abs() <= GC_NEAR_MS) {
        let (kind, color) = if gc.space == GcSpace::New { ("New", theme::BLUE) } else { ("Old", theme::RED) };
        ui.label(egui::RichText::new(format!("GC {kind} às {}", format_clock(gc.timestamp))).size(12.0).color(color));
    }
    ui.label(theme::small(if pinned { "Clique no gráfico para soltar." } else { "Clique para fixar e pausar." }));
}

/// Series keys with their latest values, under the chart.
fn legend(ui: &mut egui::Ui, view: &MemoryView) {
    let last = view.samples.last();
    ui.horizontal_wrapped(|ui| {
        for (label, color, get) in SERIES {
            ui.spacing_mut().item_spacing.x = 6.0;
            theme::swatch(ui, color);
            ui.label(egui::RichText::new(label).size(12.0));
            ui.label(theme::mono(last.and_then(get).map_or("—".to_string(), format_mb)).color(theme::TEXT_SOFT));
            ui.add_space(10.0);
        }
        let gcs = view.gcs.len();
        if gcs > 0 {
            ui.label(theme::muted(format!("GC: {gcs} coletas")).color(theme::WARN));
        }
    });
}

fn toggle(picked: &mut Vec<u32>, id: u32) {
    if let Some(i) = picked.iter().position(|p| *p == id) {
        picked.remove(i);
    } else {
        picked.push(id);
        if picked.len() > 2 {
            picked.remove(0);
        }
    }
}

/// A class line of the table: its figures, or their change when comparing.
struct Row {
    name: String,
    lib: String,
    class_id: String,
    instances: i64,
    bytes: i64,
}

fn plain_rows(s: &AllocationSnapshot) -> Vec<Row> {
    let mut v: Vec<Row> = s
        .classes
        .iter()
        .map(|c| Row {
            name: c.class_name.clone(),
            lib: c.library_uri.clone(),
            class_id: c.class_id.clone(),
            instances: c.instances,
            bytes: c.bytes,
        })
        .collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    v
}

/// The older snapshot is always `A`, whichever the user picked first.
fn diff_rows(a: &AllocationSnapshot, b: &AllocationSnapshot) -> Vec<Row> {
    let (a, b) = if a.id <= b.id { (a, b) } else { (b, a) };
    allocation_diff(a, b)
        .into_iter()
        .map(|d| Row {
            name: d.class_name,
            lib: d.library_uri,
            class_id: String::new(),
            instances: d.delta_instances,
            bytes: d.delta_bytes,
        })
        .collect()
}

fn theme_empty(painter: &egui::Painter, rect: egui::Rect, text: &str) {
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), theme::MUTED);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_picks() {
        assert_eq!(format_mb(1_572_864), "1.5 MB");
        assert_eq!(format_delta(5), "+5");
        let mut p = vec![];
        for id in [1, 2, 3] {
            toggle(&mut p, id);
        }
        assert_eq!(p, [2, 3]);
        toggle(&mut p, 2);
        assert_eq!(p, [3]);
    }

    fn samples(ts: &[Millis]) -> Vec<MemorySample> {
        ts.iter()
            .map(|&timestamp| MemorySample { timestamp, heap_usage: 1, heap_capacity: 2, external_usage: 3, rss: None })
            .collect()
    }

    #[test]
    fn spec_0008_ca_01_nearest_sample_picks_the_closest() {
        let s = samples(&[0, 1000, 2000]);
        assert_eq!(nearest_sample(&s, 1400).map(|s| s.timestamp), Some(1000));
        assert_eq!(nearest_sample(&s, -50).map(|s| s.timestamp), Some(0));
        assert_eq!(nearest_sample(&s, 9000).map(|s| s.timestamp), Some(2000));
    }

    #[test]
    fn spec_0008_ca_02_nearest_sample_tie_goes_to_the_older() {
        let s = samples(&[0, 1000]);
        assert_eq!(nearest_sample(&s, 500).map(|s| s.timestamp), Some(0));
    }

    #[test]
    fn spec_0008_ca_03_nearest_sample_of_nothing_is_none() {
        assert!(nearest_sample(&[], 500).is_none());
    }

    #[test]
    fn spec_0008_ca_04_click_pauses_and_pins_the_nearest_sample() {
        let mut panel = MemoryPanel::default();
        panel.click_chart(&samples(&[0, 1000, 2000]), 1700, 5000);
        assert_eq!(panel.paused_at, Some(5000));
        assert_eq!(panel.pinned, Some(2000));
    }

    #[test]
    fn spec_0008_ca_05_resume_drops_the_pin_and_scrolls_again() {
        let mut panel = MemoryPanel::default();
        let s = samples(&[0, 1000]);
        panel.click_chart(&s, 900, 5000);
        panel.resume();
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
        // A second click on the chart releases the pin too (SPEC-0008 section 6).
        panel.click_chart(&s, 900, 5000);
        panel.click_chart(&s, 100, 6000);
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
    }

    #[test]
    fn spec_0008_click_without_samples_is_ignored() {
        let mut panel = MemoryPanel::default();
        panel.click_chart(&[], 900, 5000);
        assert_eq!((panel.paused_at, panel.pinned), (None, None));
    }
}
