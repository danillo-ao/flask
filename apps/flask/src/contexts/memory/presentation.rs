//! Painel do monitor de memória (SPEC-0006 seção 8), no sistema visual do artefato de referência (ADR-0010).
use super::application::{MemoryService, MemoryView};
use super::domain::{AllocationSnapshot, GcSpace, MemorySample, Millis, allocation_diff};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const EMPTY_CLASSES: &str = "Capture um perfil de alocação para ver as classes.";
const WINDOWS_S: [(i64, &str); 3] = [(60, "1 min"), (300, "5 min"), (600, "10 min")];
const CHART_HEIGHT: f32 = 220.0;
const ROW_HEIGHT: f32 = 22.0;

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
    ("Heap", theme::ACCENT, |s| Some(s.heap_usage)),
    ("Capacidade", theme::MUTED, |s| Some(s.heap_capacity)),
    ("Externa", theme::WARN, |s| Some(s.external_usage)),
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
        egui::TopBottomPanel::top("memory_bar")
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(16, 10)))
            .show_separator_line(true)
            .show_inside(ui, |ui| self.bar(ui, svc, id, &view));
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                self.current(ui, &view);
                self.chart(ui, &view);
                ui.add_space(14.0);
                self.snapshots(ui, &view);
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<MemoryService>, id: &SessionId, view: &MemoryView) {
        ui.horizontal_wrapped(|ui| {
            let latest = view.samples.last().map(|s| s.timestamp);
            if self.paused_at.is_some() {
                if ui.add(theme::primary_button("Retomar", theme::Icon::Play)).clicked() {
                    self.paused_at = None;
                }
            } else if theme::icon_button(ui, theme::Icon::Pause, "Pausar").clicked() {
                self.paused_at = latest;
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
                theme::tag(ui, f, theme::RED);
            }
        });
    }

    fn current(&self, ui: &mut egui::Ui, view: &MemoryView) {
        let last = view.samples.last();
        ui.horizontal_wrapped(|ui| {
            for (label, color, get) in SERIES {
                theme::dot(ui, color);
                let value = last.and_then(get).map_or("—".to_string(), format_mb);
                ui.label(theme::muted(label));
                ui.label(theme::mono(value));
                ui.add_space(14.0);
            }
        });
        ui.add_space(8.0);
    }

    fn chart(&self, ui: &mut egui::Ui, view: &MemoryView) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART_HEIGHT), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, theme::SURFACE);
        painter.rect_stroke(rect, 8.0, egui::Stroke::new(1.0_f32, theme::BORDER), egui::StrokeKind::Inside);
        let Some(end) = self.paused_at.or_else(|| view.samples.last().map(|s| s.timestamp)) else {
            return theme_empty(&painter, rect, "Aguardando amostras…");
        };
        let start = end - self.window_s * 1000;
        let visible: Vec<&MemorySample> =
            view.samples.iter().filter(|s| s.timestamp >= start && s.timestamp <= end).collect();
        let top = visible.iter().flat_map(|s| SERIES.iter().filter_map(|(_, _, get)| get(s))).max().unwrap_or(1).max(1)
            as f32
            * 1.1;
        let plot = rect.shrink2(egui::vec2(52.0, 14.0)).translate(egui::vec2(24.0, 0.0));
        let x = |t: Millis| plot.left() + (t - start) as f32 / (end - start).max(1) as f32 * plot.width();
        let y = |v: i64| plot.bottom() - v as f32 / top * plot.height();
        for i in 0..=4 {
            let v = (top as f64 * i as f64 / 4.0) as i64;
            let yy = y(v);
            painter.hline(plot.x_range(), yy, egui::Stroke::new(1.0_f32, theme::ROW_LINE));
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
            painter.vline(x(gc.timestamp), plot.y_range(), egui::Stroke::new(1.0_f32, color.gamma_multiply(0.6)));
        }
        for (_, color, get) in SERIES {
            let pts: Vec<egui::Pos2> =
                visible.iter().filter_map(|s| get(s).map(|v| egui::pos2(x(s.timestamp), y(v)))).collect();
            let mut mesh = egui::Mesh::default();
            let fill = color.gamma_multiply(0.12);
            for (i, p) in pts.iter().enumerate() {
                mesh.colored_vertex(*p, fill);
                mesh.colored_vertex(egui::pos2(p.x, plot.bottom()), fill);
                if i > 0 {
                    let b = (i * 2) as u32;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b, b + 1);
                }
            }
            painter.add(mesh);
            painter.add(egui::Shape::line(pts, egui::Stroke::new(1.5_f32, color)));
        }
    }

    fn snapshots(&mut self, ui: &mut egui::Ui, view: &MemoryView) {
        self.picked.retain(|id| view.snapshots.iter().any(|s| s.id == *id));
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::muted("Perfis de alocação"));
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
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Buscar classe").desired_width(180.0));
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
            return theme::empty_state(ui, EMPTY_CLASSES, "");
        };
        let needle = self.search.to_lowercase();
        let rows: Vec<_> =
            rows.into_iter().filter(|r| needle.is_empty() || r.0.to_lowercase().contains(&needle)).collect();
        let (c1, c2) = if self.compare { ("Δ instâncias", "Δ bytes") } else { ("Instâncias", "Bytes") };
        ui.horizontal(|ui| {
            for (w, h) in [(120.0, c1), (120.0, c2)] {
                ui.add_sized([w, 24.0], egui::Label::new(theme::muted(h)));
            }
            ui.label(theme::muted("Classe"));
        });
        egui::ScrollArea::vertical().id_salt("memory_classes").max_height(320.0).show_rows(
            ui,
            ROW_HEIGHT,
            rows.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, lib, i, b) in &rows[range] {
                    ui.horizontal(|ui| {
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
                }
            },
        );
    }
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
