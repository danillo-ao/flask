//! Painel do CPU profiler (SPEC-0005 seção 8), no sistema visual do artefato de referência (ADR-0010).
use super::application::{CpuProfilerService, ProfileTab, ProfileTrees, ProfilerFlag};
use super::domain::{CallTree, Library, Micros, RecordingState, SamplingPeriod};
use crate::shared_kernel::{SessionId, theme};
use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

pub const DISABLED: &str = "Profiler desligado neste app";
pub const IDLE: &str = "Grave um intervalo para ver onde o tempo foi gasto.";
pub const NO_SAMPLES: &str = "Nenhuma amostra. O app estava ocioso?";
pub const DEBUG_WARNING: &str = "Tempos em modo debug não representam produção. Use profile.";
const ROW_HEIGHT: f32 = 26.0;
const FLAME_ROW: f32 = 18.0;

pub fn format_ms(us: Micros) -> String {
    format!("{:.2} ms", us as f64 / 1000.0)
}

pub fn format_percent(part: Micros, whole: Micros) -> String {
    if whole <= 0 { "0%".into() } else { format!("{:.1}%", part as f64 * 100.0 / whole as f64) }
}

pub fn format_elapsed(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn library_color(l: Library) -> egui::Color32 {
    match l {
        Library::App => theme::ACCENT,
        Library::Flutter => theme::BLUE,
        Library::DartSdk => theme::GREEN,
        Library::Package => theme::TEXT_SOFT,
    }
}

#[derive(Default)]
pub struct CpuPanel {
    expanded: HashSet<(bool, usize)>, // (bottom-up?, node)
    selected: Option<usize>,          // function index
    last_profile: usize,
}

impl CpuPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<CpuProfilerService>, id: &SessionId, debug: bool) {
        let view = svc.view(id);
        match view.flag {
            ProfilerFlag::Checking => return theme::empty_state(ui, "Verificando o profiler…", ""),
            ProfilerFlag::Off => {
                theme::empty_state_with(ui, Some(theme::Icon::Cpu), DISABLED, "");
                ui.vertical_centered(|ui| {
                    if ui.add(theme::primary_button("Ligar profiler", theme::Icon::Play)).clicked() {
                        let (svc, id) = (svc.clone(), id.clone());
                        tokio::spawn(async move { svc.enable_profiler(&id).await });
                    }
                });
                return;
            }
            ProfilerFlag::On => {}
        }
        let busy = matches!(view.state, RecordingState::Recording | RecordingState::Processing);
        theme::tool_bar(ui, "cpu_bar", |ui| {
            {
                if view.state == RecordingState::Recording {
                    if ui.add(theme::primary_button("Parar", theme::Icon::Pause)).clicked() {
                        let (svc, id) = (svc.clone(), id.clone());
                        tokio::spawn(async move { svc.stop_recording(&id).await });
                    }
                } else if ui.add_enabled(!busy, theme::primary_button("Gravar", theme::Icon::Play)).clicked() {
                    svc.start_recording(id);
                }
                // CA-07: the selector is disabled while recording.
                ui.add_enabled_ui(!busy, |ui| {
                    let mut period = view.period;
                    egui::ComboBox::from_id_salt("cpu_period").selected_text(period.label()).show_ui(ui, |ui| {
                        for p in SamplingPeriod::ALL {
                            ui.selectable_value(&mut period, p, p.label());
                        }
                    });
                    if period != view.period {
                        let _ = svc.set_period(id, period);
                    }
                });
                if let Some(e) = view.elapsed {
                    ui.label(theme::mono(format_elapsed(e)));
                }
                if debug {
                    theme::tag_on(ui, DEBUG_WARNING, theme::WARN, theme::WARN_BG);
                }
            }
        });
        match view.state {
            RecordingState::Idle => theme::empty_state_with(ui, Some(theme::Icon::Cpu), IDLE, ""),
            RecordingState::Recording => theme::empty_state(ui, "Gravando…", ""),
            RecordingState::Processing => theme::empty_state(ui, "Montando perfil…", ""),
            RecordingState::Failed => {
                theme::empty_state(ui, "A gravação falhou", view.failure.as_deref().unwrap_or(""));
            }
            RecordingState::Ready => match &view.trees {
                Some(t) if t.top_down.root().total > 0 => self.profile(ui, svc, id, &view.tab, &view.search, t),
                _ => theme::empty_state(ui, NO_SAMPLES, ""),
            },
        }
    }

    fn profile(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<CpuProfilerService>,
        id: &SessionId,
        tab: &ProfileTab,
        search: &str,
        t: &Arc<ProfileTrees>,
    ) {
        let key = Arc::as_ptr(t) as usize;
        if key != self.last_profile {
            (self.last_profile, self.selected) = (key, None);
            self.expanded.clear();
        }
        let mut text = search.to_string();
        const TABS: [(&str, ProfileTab); 3] = [
            ("Árvore de chamadas", ProfileTab::TopDown),
            ("Bottom-up", ProfileTab::BottomUp),
            ("Flame chart", ProfileTab::Flame),
        ];
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let labels = TABS.map(|(l, _)| l);
                let current = TABS.iter().position(|(_, w)| w == tab).unwrap_or(0);
                if let Some(i) = theme::tabs(ui, &labels, current) {
                    svc.set_tab(id, TABS[i].1);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::search_field(ui, &mut text, "Buscar função", 220.0);
                    if let Some(f) = self.selected.and_then(|i| t.profile.functions.get(i)) {
                        if f.location.is_some()
                            && theme::icon_button(ui, theme::Icon::OpenExternal, "Abrir no editor").clicked()
                        {
                            svc.open_function(id, f);
                        }
                        ui.add(egui::Label::new(theme::mono(&f.name)).truncate());
                    }
                });
            });
        });
        theme::header_line(ui);
        if text != search {
            svc.set_search(id, &text);
        }
        let needle = text.to_lowercase();
        match tab {
            ProfileTab::TopDown => self.tree(ui, false, &t.top_down, t, &needle),
            ProfileTab::BottomUp => self.tree(ui, true, &t.bottom_up, t, &needle),
            ProfileTab::Flame => self.flame(ui, t, &needle),
        }
    }

    fn tree(&mut self, ui: &mut egui::Ui, bottom_up: bool, tree: &CallTree, t: &ProfileTrees, needle: &str) {
        // Visible rows: (node, depth), children by total time, only below expanded nodes.
        let mut rows = Vec::new();
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        while let Some((n, depth)) = stack.pop() {
            if n != 0 {
                rows.push((n, depth - 1));
            }
            if n == 0 || self.expanded.contains(&(bottom_up, n)) {
                let mut kids = tree.nodes[n].children.clone();
                kids.sort_by_key(|&c| std::cmp::Reverse(tree.nodes[c].total));
                stack.extend(kids.into_iter().rev().map(|c| (c, depth + 1)));
            }
        }
        let whole = tree.root().total;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (w, h) in [(140.0, "Total"), (140.0, "Próprio")] {
                    ui.add_sized([w, 32.0], egui::Label::new(theme::small(h)));
                }
                ui.label(theme::small("Função · arquivo"));
            });
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0_f32, theme::BORDER));
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for &(n, depth) in &rows[range] {
                    let node = &tree.nodes[n];
                    let Some(fi) = node.function else { continue };
                    let f = &t.profile.functions[fi];
                    let hit = !needle.is_empty() && f.name.to_lowercase().contains(needle);
                    let fill = if self.selected == Some(fi) { theme::SELECTED } else { egui::Color32::TRANSPARENT };
                    let r = egui::Frame::new()
                        .fill(fill)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let cell = |us| theme::mono(format!("{} {}", format_ms(us), format_percent(us, whole)));
                                ui.add_sized([140.0, ROW_HEIGHT], egui::Label::new(cell(node.total)));
                                ui.add_sized([140.0, ROW_HEIGHT], egui::Label::new(cell(node.self_time)));
                                ui.add_space(depth as f32 * 14.0);
                                let open = self.expanded.contains(&(bottom_up, n));
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                if !node.children.is_empty() {
                                    let chevron =
                                        if open { theme::Icon::ChevronDown } else { theme::Icon::ChevronRight };
                                    chevron.image(12.0, theme::MUTED).paint_at(ui, rect);
                                }
                                let color = if hit { theme::ACCENT } else { library_color(f.library()) };
                                ui.add(egui::Label::new(theme::mono(&f.name).color(color)).truncate());
                                ui.label(theme::muted(&f.resolved_url));
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if r.clicked() {
                        self.selected = Some(fi);
                        if !self.expanded.remove(&(bottom_up, n)) {
                            self.expanded.insert((bottom_up, n));
                        }
                    }
                }
            });
        });
    }

    fn flame(&mut self, ui: &mut egui::Ui, t: &ProfileTrees, needle: &str) {
        let p = &t.profile;
        let rects = &t.flame;
        let depth = rects.iter().map(|r| r.depth).max().unwrap_or(0) + 1;
        let (t0, t1) = rects.iter().fold((Micros::MAX, Micros::MIN), |(a, b), r| (a.min(r.start), b.max(r.end)));
        let span = (t1 - t0).max(1) as f32;
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            let width = ui.available_width() - 32.0;
            let (resp, painter) =
                ui.allocate_painter(egui::vec2(width, depth as f32 * FLAME_ROW + 4.0), egui::Sense::click());
            let origin = resp.rect.left_top();
            let px = |us: Micros| (us - t0) as f32 / span * width;
            let pointer = resp.hover_pos();
            let mut hovered = None;
            for (i, r) in rects.iter().enumerate() {
                let rect = egui::Rect::from_min_max(
                    origin + egui::vec2(px(r.start), r.depth as f32 * FLAME_ROW),
                    origin + egui::vec2(px(r.end).max(px(r.start) + 1.0), (r.depth + 1) as f32 * FLAME_ROW - 1.0),
                );
                let f = &p.functions[r.function];
                let hit = !needle.is_empty() && f.name.to_lowercase().contains(needle);
                let base = library_color(f.library());
                let dim = !needle.is_empty() && !hit;
                painter.rect_filled(rect, 2.0, if dim { base.gamma_multiply(0.25) } else { base });
                if rect.width() > 40.0 {
                    painter.with_clip_rect(rect).text(
                        rect.left_center() + egui::vec2(4.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        &f.name,
                        egui::FontId::monospace(11.0),
                        theme::BG,
                    );
                }
                if pointer.is_some_and(|q| rect.contains(q)) {
                    hovered = Some(i);
                }
            }
            if let Some(r) = hovered.map(|i| &rects[i]) {
                let f = &p.functions[r.function];
                egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    resp.id.with("tip"),
                    egui::PopupAnchor::Pointer,
                )
                .show(|ui| {
                    ui.label(theme::mono(&f.name));
                    ui.label(theme::muted(format!("{} · {}", format_ms(r.end - r.start), f.resolved_url)));
                });
                if resp.clicked() {
                    self.selected = Some(r.function);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_ms(1500), "1.50 ms");
        assert_eq!(format_percent(250, 1000), "25.0%");
        assert_eq!(format_percent(1, 0), "0%");
        assert_eq!(format_elapsed(Duration::from_secs(75)), "01:15");
    }
}
