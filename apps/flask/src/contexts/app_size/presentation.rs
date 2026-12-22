//! Painel da análise de tamanho (SPEC-0013 seção 8), no sistema visual do artefato de referência (ADR-0010):
//! total, treemap do nó em foco e árvore ordenada; na comparação, cores e colunas por delta.
use super::application::{AppSizeService, AppSizeView, Slot};
use super::domain::{DiffNode, DiffStatus, SizeAnalysis, SizeNode};
use crate::shared_kernel::theme;
use eframe::egui::{self, Color32, Rect, pos2, vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

pub const EMPTY: &str = "Gere um arquivo com flutter build <alvo> --analyze-size e abra aqui.";
const ROW: f32 = 24.0;
const INDENT: f32 = 16.0;
const TREEMAP_SHARE: f32 = 0.42;

/// `1,2 MB`, `640 KB`, `12 B`: decimal units with the decimal comma of the reference artifact.
pub fn format_bytes(b: u64) -> String {
    let b = b as f64;
    let (v, unit) = if b >= 1e9 {
        (b / 1e9, "GB")
    } else if b >= 1e6 {
        (b / 1e6, "MB")
    } else if b >= 1e3 {
        (b / 1e3, "KB")
    } else {
        return format!("{b:.0} B");
    };
    format!("{} {unit}", if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}").replace('.', ",") })
}

/// `+2 KB`, `−1,5 MB`, `0 B`: the sign is part of the text, so colour never carries it alone.
pub fn format_delta(d: i64) -> String {
    let sign = match d.signum() {
        1 => "+",
        -1 => "−",
        _ => "",
    };
    format!("{sign}{}", format_bytes(d.unsigned_abs()))
}

/// `12,5%` of `whole`.
pub fn format_share(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "—".into();
    }
    format!("{:.1}%", part as f64 * 100.0 / whole as f64).replace('.', ",")
}

/// Squarified treemap: one rectangle per weight, in order, areas proportional to the weights.
/// Weights must be positive and sorted largest first.
pub fn squarify(weights: &[f64], rect: Rect) -> Vec<Rect> {
    let total: f64 = weights.iter().sum();
    if total <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return vec![Rect::NOTHING; weights.len()];
    }
    let scale = (rect.width() * rect.height()) as f64 / total;
    let areas: Vec<f64> = weights.iter().map(|w| w * scale).collect();
    let mut out = Vec::with_capacity(areas.len());
    let (mut free, mut i) = (rect, 0);
    while i < areas.len() {
        let side = free.width().min(free.height()) as f64;
        let worst = |row: &[f64]| {
            let sum: f64 = row.iter().sum();
            let (max, min) = row.iter().fold((0.0_f64, f64::MAX), |(a, b), &x| (a.max(x), b.min(x)));
            (side * side * max / (sum * sum)).max(sum * sum / (side * side * min))
        };
        let mut j = i + 1;
        while j < areas.len() && worst(&areas[i..=j]) <= worst(&areas[i..j]) {
            j += 1;
        }
        let sum: f64 = areas[i..j].iter().sum();
        let thick = (sum / side) as f32;
        let column = free.width() >= free.height(); // lay the row along the short side
        let mut offset = 0.0;
        for a in &areas[i..j] {
            let len = (a / sum * side) as f32;
            out.push(if column {
                Rect::from_min_size(pos2(free.left(), free.top() + offset), vec2(thick, len))
            } else {
                Rect::from_min_size(pos2(free.left() + offset, free.top()), vec2(len, thick))
            });
            offset += len;
        }
        free = if column {
            Rect::from_min_max(pos2(free.left() + thick, free.top()), free.max)
        } else {
            Rect::from_min_max(pos2(free.left(), free.top() + thick), free.max)
        };
        i = j;
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Single,
    Compare,
}

/// A tile of the treemap.
struct Tile {
    name: String,
    weight: u64,
    detail: String,
    color: Color32,
    drillable: bool,
}

/// A line of the tree: path from the analysis root, depth below the focus, three value columns.
struct Line {
    path: Vec<String>,
    depth: usize,
    has_children: bool,
    cells: [String; 3],
    color: Color32,
}

const PALETTE: [Color32; 5] = [theme::CHART_BLUE, theme::GREEN, theme::CHART_RASTER, theme::WARN, theme::TEXT_SOFT];

fn status_color(s: DiffStatus) -> Color32 {
    match s {
        DiffStatus::Grown | DiffStatus::Added => theme::RED,
        DiffStatus::Shrunk | DiffStatus::Removed => theme::GREEN,
        DiffStatus::Unchanged => theme::BORDER_STRONG,
    }
}

fn status_label(s: DiffStatus) -> &'static str {
    match s {
        DiffStatus::Added => "Novo",
        DiffStatus::Removed => "Removido",
        DiffStatus::Grown => "Cresceu",
        DiffStatus::Shrunk => "Diminuiu",
        DiffStatus::Unchanged => "Sem mudança",
    }
}

const STATUSES: [DiffStatus; 5] =
    [DiffStatus::Grown, DiffStatus::Shrunk, DiffStatus::Added, DiffStatus::Removed, DiffStatus::Unchanged];

pub struct AppSizePanel {
    mode: Mode,
    /// Path of the node in focus, from the root; the treemap shows its children.
    focus: Vec<String>,
    expanded: HashSet<Vec<String>>,
    only_changes: bool,
    statuses: HashSet<DiffStatus>,
}

impl Default for AppSizePanel {
    fn default() -> Self {
        Self {
            mode: Mode::Single,
            focus: vec![],
            expanded: HashSet::new(),
            only_changes: false,
            statuses: STATUSES.into_iter().collect(),
        }
    }
}

impl AppSizePanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<AppSizeService>) {
        let view = svc.view();
        self.take_dropped(ui, svc, &view);
        theme::tool_bar(ui, "size_bar", |ui| self.bar(ui, svc, &view));
        if let Some(name) = &view.loading {
            theme::empty_state(ui, &format!("Lendo {name}…"), "Arquivos grandes levam alguns segundos.");
            ui.vertical_centered(|ui| ui.spinner());
            return;
        }
        match self.mode {
            Mode::Single => match &view.single {
                Some(a) => self.single(ui, a),
                None => empty(ui, svc, Slot::Single, &view),
            },
            Mode::Compare => match &view.diff {
                Some(d) => self.compare(ui, d),
                None => empty(ui, svc, if view.old.is_none() { Slot::Old } else { Slot::New }, &view),
            },
        }
    }

    /// A file dropped on the window opens in the current mode (the first free side when comparing).
    fn take_dropped(&mut self, ui: &egui::Ui, svc: &Arc<AppSizeService>, view: &AppSizeView) {
        let dropped: Vec<PathBuf> =
            ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for path in dropped {
            let slot = match self.mode {
                Mode::Single => Slot::Single,
                Mode::Compare if view.old.is_none() => Slot::Old,
                Mode::Compare => Slot::New,
            };
            self.open(svc, slot, path);
        }
    }

    fn open(&mut self, svc: &Arc<AppSizeService>, slot: Slot, path: PathBuf) {
        (self.focus, self.expanded) = (vec![], HashSet::new());
        let svc = svc.clone();
        tokio::spawn(async move { svc.open(slot, path).await });
    }

    fn pick(&mut self, svc: &Arc<AppSizeService>, slot: Slot) {
        // The dialog is modal on the UI thread, as the timeline export's save dialog.
        if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
            self.open(svc, slot, path);
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<AppSizeService>, view: &AppSizeView) {
        let selected = usize::from(self.mode == Mode::Compare);
        if let Some(i) = theme::tabs(ui, &["Análise", "Comparação"], selected) {
            self.mode = if i == 0 { Mode::Single } else { Mode::Compare };
            (self.focus, self.expanded) = (vec![], HashSet::new());
        }
        ui.add_space(12.0);
        match self.mode {
            Mode::Single => {
                if let Some(a) = &view.single {
                    theme::tag(ui, &a.file_name, theme::TAG_TEXT);
                    theme::tag(ui, &a.kind, theme::TAG_TEXT);
                    ui.label(theme::title(format!("Total {}", format_bytes(a.root.bytes))));
                }
            }
            Mode::Compare => {
                for (slot, label, a) in [(Slot::Old, "Antigo", &view.old), (Slot::New, "Novo", &view.new)] {
                    let text = a
                        .as_ref()
                        .map_or_else(|| format!("{label}: escolher…"), |a| format!("{label}: {}", a.file_name));
                    if theme::icon_button(ui, theme::Icon::FolderOpen, &text).clicked() {
                        self.pick(svc, slot);
                    }
                }
                if let Some(d) = &view.diff {
                    let total = format!("Total {} ({})", format_bytes(d.new_bytes), format_delta(d.delta));
                    ui.label(theme::title(total));
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (has, slots): (bool, &[Slot]) = match self.mode {
                Mode::Single => (view.single.is_some(), &[Slot::Single]),
                Mode::Compare => (view.old.is_some() || view.new.is_some(), &[Slot::Old, Slot::New]),
            };
            if has {
                if theme::icon_button(ui, theme::Icon::Close, "Fechar").clicked() {
                    for s in slots {
                        svc.close(*s);
                    }
                    (self.focus, self.expanded) = (vec![], HashSet::new());
                }
                if self.mode == Mode::Single
                    && theme::icon_button(ui, theme::Icon::FolderOpen, "Abrir outro…").clicked()
                {
                    self.pick(svc, Slot::Single);
                }
            }
            if let Some(e) = &view.failure {
                ui.label(egui::RichText::new(e).color(theme::RED).size(12.0));
            }
        });
    }

    fn single(&mut self, ui: &mut egui::Ui, a: &SizeAnalysis) {
        let root = &a.root;
        let Some(focus) = root.at(&self.focus) else {
            self.focus.clear();
            return;
        };
        let names = breadcrumb_names(&root.name, &self.focus);
        self.breadcrumb(ui, &names);
        let tiles: Vec<Tile> = focus
            .children
            .iter()
            .enumerate()
            .map(|(i, c)| Tile {
                name: c.name.clone(),
                weight: c.bytes,
                detail: format_bytes(c.bytes),
                color: PALETTE[i % PALETTE.len()],
                drillable: !c.children.is_empty(),
            })
            .collect();
        self.treemap_panel(ui, &tiles);
        let mut lines = vec![];
        for c in &focus.children {
            let mut path = self.focus.clone();
            path.push(c.name.clone());
            flatten_size(c, path, 0, focus.bytes, root.bytes, &self.expanded, &mut lines);
        }
        self.tree(ui, ["Tamanho", "% do pai", "% do total"], &lines);
    }

    fn compare(&mut self, ui: &mut egui::Ui, d: &DiffNode) {
        egui::TopBottomPanel::top("size_filters")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(16, 8)))
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if theme::chip(ui, "Só mudanças", self.only_changes) {
                        self.only_changes = !self.only_changes;
                    }
                    ui.add_space(8.0);
                    for s in STATUSES {
                        let on = self.statuses.contains(&s);
                        if theme::chip(ui, status_label(s), on) {
                            if on {
                                self.statuses.remove(&s);
                            } else {
                                self.statuses.insert(s);
                            }
                        }
                    }
                });
            });
        let (only, statuses) = (self.only_changes, self.statuses.clone());
        let keep = move |n: &DiffNode| statuses.contains(&n.status) && (!only || n.status != DiffStatus::Unchanged);
        // CA-09: the root always stays, so an empty filter shows an empty list, not a blank screen.
        let filtered = d.filter(&keep).unwrap_or_else(|| DiffNode { children: vec![], ..d.clone() });
        let Some(focus) = filtered.at(&self.focus) else {
            self.focus.clear();
            return;
        };
        let names = breadcrumb_names(&filtered.name, &self.focus);
        self.breadcrumb(ui, &names);
        let tiles: Vec<Tile> = focus
            .children
            .iter()
            .map(|c| Tile {
                name: c.name.clone(),
                weight: c.new_bytes.max(c.old_bytes),
                detail: format_delta(c.delta),
                color: status_color(c.status),
                drillable: !c.children.is_empty(),
            })
            .collect();
        self.treemap_panel(ui, &tiles);
        let mut lines = vec![];
        for c in &focus.children {
            let mut path = self.focus.clone();
            path.push(c.name.clone());
            flatten_diff(c, path, 0, &self.expanded, &mut lines);
        }
        if lines.is_empty() {
            theme::empty_state(ui, "Nenhum nó com esses filtros.", "Mude os filtros.");
            return;
        }
        self.tree(ui, ["Antigo", "Novo", "Delta"], &lines);
    }

    fn breadcrumb(&mut self, ui: &mut egui::Ui, names: &[String]) {
        egui::TopBottomPanel::top("size_crumbs")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(16, 6)))
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (depth, name) in names.iter().enumerate() {
                        if depth > 0 {
                            ui.add(theme::Icon::ChevronRight.image(12.0, theme::MUTED));
                        }
                        let last = depth + 1 == names.len();
                        let text = egui::RichText::new(name).size(12.0).color(if last {
                            theme::HEADING
                        } else {
                            theme::TEXT_SOFT
                        });
                        if ui.add_enabled(!last, egui::Button::new(text).frame(false)).clicked() {
                            self.focus.truncate(depth);
                        }
                    }
                });
            });
    }

    fn treemap_panel(&mut self, ui: &mut egui::Ui, tiles: &[Tile]) {
        let height = (ui.available_height() * TREEMAP_SHARE).max(140.0);
        egui::TopBottomPanel::top("size_treemap")
            .exact_height(height)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(16, 8)))
            .show_inside(ui, |ui| {
                if let Some(name) = treemap(ui, tiles) {
                    self.focus.push(name);
                }
            });
    }

    fn tree(&mut self, ui: &mut egui::Ui, heads: [&str; 3], lines: &[Line]) {
        let col = 96.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::hover());
        let p = ui.painter();
        p.text(
            pos2(rect.left() + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Nome",
            egui::FontId::proportional(11.0),
            theme::MUTED,
        );
        for (i, h) in heads.iter().enumerate() {
            let x = rect.right() - 16.0 - (2 - i) as f32 * col;
            p.text(
                pos2(x, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                *h,
                egui::FontId::proportional(11.0),
                theme::MUTED,
            );
        }
        theme::header_line(ui);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &lines[range] {
                self.line(ui, line, col);
            }
        });
    }

    fn line(&mut self, ui: &mut egui::Ui, l: &Line, col: f32) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
        let fill = if r.hovered() { theme::SURFACE } else { Color32::TRANSPARENT };
        ui.painter().rect_filled(rect.shrink2(vec2(6.0, 1.0)), 4.0, fill);
        if r.has_focus() {
            let focus = egui::Stroke::new(1.5_f32, theme::FOCUS);
            ui.painter().rect_stroke(rect.shrink2(vec2(6.0, 1.0)), 4.0, focus, egui::StrokeKind::Inside);
        }
        let x = rect.left() + 12.0 + l.depth as f32 * INDENT;
        let chevron = Rect::from_center_size(pos2(x + 6.0, rect.center().y), vec2(16.0, ROW));
        let open = self.expanded.contains(&l.path);
        if l.has_children {
            let icon = if open { theme::Icon::ChevronDown } else { theme::Icon::ChevronRight };
            icon.image(12.0, theme::MUTED).paint_at(ui, Rect::from_center_size(chevron.center(), vec2(12.0, 12.0)));
        }
        let p = ui.painter();
        let y = rect.center().y;
        p.rect_filled(Rect::from_center_size(pos2(x + 20.0, y), vec2(8.0, 8.0)), 2.0, l.color);
        let name = l.path.last().map_or("", String::as_str);
        let name_clip = rect.with_max_x(rect.right() - 16.0 - 3.0 * col);
        p.with_clip_rect(name_clip).text(
            pos2(x + 30.0, y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::monospace(12.0),
            theme::TEXT,
        );
        for (i, cell) in l.cells.iter().enumerate() {
            let cx = rect.right() - 16.0 - (2 - i) as f32 * col;
            p.text(pos2(cx, y), egui::Align2::RIGHT_CENTER, cell, egui::FontId::monospace(12.0), theme::TEXT_SOFT);
        }
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{name} {}", l.cells.join(" ")))
        });
        let on_chevron = r.interact_pointer_pos().is_some_and(|p| chevron.contains(p));
        if l.has_children && r.clicked() && on_chevron {
            if open {
                self.expanded.remove(&l.path);
            } else {
                self.expanded.insert(l.path.clone());
            }
        } else if l.has_children && r.clicked() {
            self.focus = l.path.clone(); // navigate into the node
        }
        if l.has_children {
            r.on_hover_text("Clique para entrar; a seta expande aqui.");
        }
    }
}

fn breadcrumb_names(root: &str, focus: &[String]) -> Vec<String> {
    std::iter::once(root.to_string()).chain(focus.iter().cloned()).collect()
}

/// Draws the tiles; returns the name of a drillable tile that was clicked.
fn treemap(ui: &mut egui::Ui, tiles: &[Tile]) -> Option<String> {
    let area = ui.available_rect_before_wrap();
    let shown: Vec<&Tile> = tiles.iter().filter(|t| t.weight > 0).collect();
    if shown.is_empty() {
        ui.centered_and_justified(|ui| ui.label(theme::muted("Sem partes para mostrar.")));
        return None;
    }
    let weights: Vec<f64> = shown.iter().map(|t| t.weight as f64).collect();
    let mut order: Vec<usize> = (0..shown.len()).collect();
    order.sort_by(|&a, &b| weights[b].total_cmp(&weights[a]));
    let sorted: Vec<f64> = order.iter().map(|&i| weights[i]).collect();
    let rects = squarify(&sorted, area);
    let mut clicked = None;
    for (k, &i) in order.iter().enumerate() {
        let (t, rect) = (shown[i], rects[k].shrink(1.0));
        if rect.width() < 1.0 || rect.height() < 1.0 {
            continue;
        }
        let r = ui.interact(rect, ui.id().with(("tile", &t.name)), egui::Sense::click());
        let hover = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.14);
        let fill = t.color.gamma_multiply(0.35 + 0.2 * hover);
        let p = ui.painter();
        p.rect_filled(rect, 3.0, fill);
        if r.has_focus() {
            p.rect_stroke(rect, 3.0, egui::Stroke::new(1.5_f32, theme::FOCUS), egui::StrokeKind::Inside);
        }
        if rect.width() > 56.0 && rect.height() > 34.0 {
            let clip = p.with_clip_rect(rect.shrink(6.0));
            clip.text(
                rect.left_top() + vec2(8.0, 7.0),
                egui::Align2::LEFT_TOP,
                &t.name,
                egui::FontId::proportional(12.0),
                theme::HEADING,
            );
            clip.text(
                rect.left_top() + vec2(8.0, 23.0),
                egui::Align2::LEFT_TOP,
                &t.detail,
                egui::FontId::monospace(11.0),
                theme::TEXT_SOFT,
            );
        }
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} {}", t.name, t.detail)));
        let r = r.on_hover_text(format!("{}\n{}", t.name, t.detail));
        if t.drillable && r.clicked() {
            clicked = Some(t.name.clone());
        }
    }
    clicked
}

fn flatten_size(
    n: &SizeNode,
    path: Vec<String>,
    depth: usize,
    parent: u64,
    total: u64,
    expanded: &HashSet<Vec<String>>,
    out: &mut Vec<Line>,
) {
    let open = expanded.contains(&path);
    out.push(Line {
        path: path.clone(),
        depth,
        has_children: !n.children.is_empty(),
        cells: [format_bytes(n.bytes), format_share(n.bytes, parent), format_share(n.bytes, total)],
        color: PALETTE[0].gamma_multiply(0.6),
    });
    if open {
        for c in &n.children {
            let mut p = path.clone();
            p.push(c.name.clone());
            flatten_size(c, p, depth + 1, n.bytes, total, expanded, out);
        }
    }
}

fn flatten_diff(n: &DiffNode, path: Vec<String>, depth: usize, expanded: &HashSet<Vec<String>>, out: &mut Vec<Line>) {
    let open = expanded.contains(&path);
    out.push(Line {
        path: path.clone(),
        depth,
        has_children: !n.children.is_empty(),
        cells: [format_bytes(n.old_bytes), format_bytes(n.new_bytes), format_delta(n.delta)],
        color: status_color(n.status),
    });
    if open {
        for c in &n.children {
            let mut p = path.clone();
            p.push(c.name.clone());
            flatten_diff(c, p, depth + 1, expanded, out);
        }
    }
}

fn empty(ui: &mut egui::Ui, svc: &Arc<AppSizeService>, slot: Slot, view: &AppSizeView) {
    let title = match slot {
        Slot::Single => "Nenhuma análise aberta",
        Slot::Old => "Escolha o arquivo antigo",
        Slot::New => "Escolha o arquivo novo",
    };
    egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        theme::panel().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            theme::empty_state_with(ui, Some(theme::Icon::Package), title, EMPTY);
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                if ui.add(theme::primary_button("Abrir arquivo…", theme::Icon::FolderOpen)).clicked() {
                    // Modal pick on the UI thread; the read and parse run off it.
                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                        let svc = svc.clone();
                        tokio::spawn(async move { svc.open(slot, path).await });
                    }
                }
                ui.add_space(4.0);
                ui.label(theme::small("Ou arraste o arquivo para esta janela."));
                if let Some(e) = &view.failure {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(e).color(theme::RED).size(12.0));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_deltas_and_shares() {
        assert_eq!(
            (format_bytes(12), format_bytes(1_250_000), format_bytes(640_000)),
            ("12 B".into(), "1,2 MB".into(), "640 KB".into())
        );
        assert_eq!(
            (format_delta(2_000), format_delta(-1_500_000), format_delta(0)),
            ("+2,0 KB".into(), "−1,5 MB".into(), "0 B".into())
        );
        assert_eq!((format_share(1, 8), format_share(1, 0)), ("12,5%".into(), "—".into()));
    }

    #[test]
    fn squarify_fills_the_rect_with_proportional_areas() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
        let rects = squarify(&[6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0], rect);
        let total: f32 = rects.iter().map(|r| r.area()).sum();
        assert!((total - rect.area()).abs() < 1.0);
        assert!((rects[0].area() / rect.area() - 6.0 / 24.0).abs() < 0.001);
        assert!(rects.iter().all(|r| rect.expand(0.01).contains_rect(*r)));
    }
}
