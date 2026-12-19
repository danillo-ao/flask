//! Painel do monitor de memória (SPEC-0006 seção 8), no sistema visual do artefato de referência (ADR-0010).
use super::application::{MemoryService, MemoryView, POLL_INTERVAL};
use super::domain::{AllocationSnapshot, GcSpace, MemorySample, Millis, allocation_diff};
use crate::shared_kernel::{SessionId, now_ms, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const EMPTY_CLASSES: &str = "Capture um perfil de alocação para ver as classes.";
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
    ("Heap", theme::BLUE, |s| Some(s.heap_usage)),
    ("Capacidade", theme::MUTED, |s| Some(s.heap_capacity)),
    ("Externa", theme::CHART_BLUE, |s| Some(s.external_usage)),
    ("RSS", theme::GREEN, |s| s.rss),
];

pub struct MemoryPanel {
    window_s: i64,
    /// While set, the chart stops following new samples (sampling goes on).
    paused_at: Option<Millis>,
    gc_before: bool,
    compare: bool,
    /// Snapshot ids the user picked, oldest pick first (at most two).
    picked: Vec<u32>,
    search: String,
}

impl Default for MemoryPanel {
    fn default() -> Self {
        Self { window_s: 60, paused_at: None, gc_before: true, compare: false, picked: vec![], search: String::new() }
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
                    self.snapshots(ui, &view);
                });
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        {
            if self.paused_at.is_some() {
                if ui.add(theme::primary_button("Retomar", theme::Icon::Play)).clicked() {
                    self.paused_at = None;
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
                ui.label(egui::RichText::new(heap).size(22.0).strong().color(egui::Color32::WHITE));
            });
        });
    }

    fn chart(&self, ui: &mut egui::Ui, view: &MemoryView) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART_HEIGHT), egui::Sense::hover());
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
            visible.iter().flat_map(|s| SERIES.iter().filter_map(|(_, _, get)| get(s))).max().unwrap_or(1).max(1) as f32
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
            let mut mesh = egui::Mesh::default();
            let fill = color.gamma_multiply(0.18);
            for (i, p) in pts.iter().enumerate() {
                mesh.colored_vertex(*p, fill);
                mesh.colored_vertex(egui::pos2(p.x, plot.bottom()), fill);
                if i > 0 {
                    let b = (i * 2) as u32;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b, b + 1);
                }
            }
            series.add(mesh);
            series.add(egui::Shape::line(pts, egui::Stroke::new(2.0_f32, color)));
        }
        series.add(edge_fade(plot.with_max_x(plot.left() + CHART_FADE), true));
        series.add(edge_fade(plot.with_min_x(plot.right() - CHART_FADE), false));
    }

    fn snapshots(&mut self, ui: &mut egui::Ui, view: &MemoryView) {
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
        let Some(rows) = rows else {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(theme::muted(EMPTY_CLASSES)));
            ui.add_space(12.0);
            return;
        };
        let needle = self.search.to_lowercase();
        let rows: Vec<_> =
            rows.into_iter().filter(|r| needle.is_empty() || r.0.to_lowercase().contains(&needle)).collect();
        let (c1, c2) = if self.compare { ("Δ instâncias", "Δ bytes") } else { ("Instâncias", "Bytes") };
        ui.horizontal(|ui| {
            for (w, h) in [(120.0, c1), (120.0, c2)] {
                ui.add_sized([w, 28.0], egui::Label::new(theme::small(h)));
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
                for (name, lib, i, b) in &rows[range] {
                    let r = ui.horizontal(|ui| {
                        let (i, b) = if self.compare {
                            (format_delta(*i), format_delta(*b))
                        } else {
                            (i.to_string(), format_mb(*b))
                        };
                        ui.add_sized([120.0, ROW_HEIGHT], egui::Label::new(theme::mono(i)));
                        ui.add_sized([120.0, ROW_HEIGHT], egui::Label::new(theme::mono(b)));
                        ui.add(egui::Label::new(theme::mono(name)).truncate());
                        ui.label(theme::muted(lib));
                    });
                    theme::row_line(ui, r.response.rect.with_max_x(ui.max_rect().right()));
                }
            },
        );
    }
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

type Row = (String, String, i64, i64);

fn plain_rows(s: &AllocationSnapshot) -> Vec<Row> {
    let mut v: Vec<Row> =
        s.classes.iter().map(|c| (c.class_name.clone(), c.library_uri.clone(), c.instances, c.bytes)).collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.3));
    v
}

/// The older snapshot is always `A`, whichever the user picked first.
fn diff_rows(a: &AllocationSnapshot, b: &AllocationSnapshot) -> Vec<Row> {
    let (a, b) = if a.id <= b.id { (a, b) } else { (b, a) };
    allocation_diff(a, b).into_iter().map(|d| (d.class_name, d.library_uri, d.delta_instances, d.delta_bytes)).collect()
}

/// Gradient from the panel colour at the plot border to transparent inwards.
fn edge_fade(rect: egui::Rect, solid_left: bool) -> egui::Mesh {
    let (l, r) = if solid_left {
        (theme::SURFACE, egui::Color32::TRANSPARENT)
    } else {
        (egui::Color32::TRANSPARENT, theme::SURFACE)
    };
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [(rect.left_top(), l), (rect.right_top(), r), (rect.right_bottom(), r), (rect.left_bottom(), l)] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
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
}
