//! Painel de performance de frames (SPEC-0007 seção 8), no sistema visual do artefato de referência (ADR-0010).
use super::application::{FrameTrace, PerformanceService, PerformanceView};
use super::domain::{FrameTiming, Micros, Overlay, RefreshRate, TimelineTrace};
use crate::shared_kernel::{SessionId, theme};
use eframe::egui;
use std::sync::Arc;

pub const DEBUG_WARNING: &str = "Tempos em modo debug não representam produção. Use profile.";
pub const EMPTY: &str = "Nenhum frame ainda. Interaja com o app.";
const NO_SELECTION: &str = "Selecione um frame no gráfico para ver seus eventos de timeline.";
/// Frames shown at once; the rest (up to the 3 600 retained) are a horizontal scroll away.
const VISIBLE_FRAMES: usize = 300;
const CHART_HEIGHT: f32 = 230.0;
/// Timeline events longer than this are highlighted.
const LONG_EVENT: Micros = 1_000;
const ROW_HEIGHT: f32 = 22.0;
/// Width of the soft fade into the panel at each side of the plot (same as the memory chart).
const CHART_FADE: f32 = 28.0;

/// `6,1 ms`, with the decimal comma of the reference artifact.
pub fn format_ms(us: Micros) -> String {
    format!("{:.1} ms", us as f64 / 1000.0).replace('.', ",")
}

/// Frames per second the retained frames could sustain: each frame takes at least one budget,
/// or longer when build or raster overran it.
pub fn average_fps(frames: &[FrameTiming], rate: RefreshRate) -> Option<f64> {
    if frames.is_empty() {
        return None;
    }
    let budget = rate.frame_budget();
    let total: Micros = frames.iter().map(|f| f.build.max(f.raster).max(budget)).sum();
    Some((1_000_000.0 * frames.len() as f64 / total as f64).min(rate.hz()))
}

fn overlay_label(o: Overlay) -> &'static str {
    match o {
        Overlay::PerformanceOverlay => "Performance overlay",
        Overlay::DebugPaint => "Debug paint",
        Overlay::RepaintRainbow => "Repaint rainbow",
        Overlay::WidgetBuildCounts => "Contagem de builds",
    }
}

#[derive(Default)]
pub struct PerformancePanel {
    scroll: FrameScroll,
    /// The scroll position belongs to one session; another session starts live again.
    session: Option<SessionId>,
}

/// Which frames the chart shows, as the sequence number at its right edge.
/// Live, the edge eases toward the newest frame; once the user scrolls or picks a frame it stays put.
#[derive(Default)]
struct FrameScroll {
    head: f64,
    /// Frames per second; eased too, so batches of frames don't make the strip pulse.
    speed: f64,
    /// Right edge chosen by the user; `None` = following the newest frame.
    anchor: Option<f64>,
}

impl FrameScroll {
    /// How far behind the newest frame the edge rides, in seconds of scrolling.
    const LAG_S: f64 = 0.2;
    const SPEED_EASE_S: f64 = 0.3;

    fn advance(&mut self, newest: f64, dt: f64) -> f64 {
        let behind = newest - self.head;
        // A new session, a clear or a long gap: no slide across hundreds of frames.
        if !(0.0..=VISIBLE_FRAMES as f64).contains(&behind) || behind < 0.01 {
            (self.head, self.speed) = (newest, 0.0);
            return self.head;
        }
        let wanted = behind / Self::LAG_S;
        self.speed += (wanted - self.speed) * (1.0 - (-dt / Self::SPEED_EASE_S).exp());
        self.head = (self.head + self.speed.max(0.0) * dt).min(newest);
        self.head
    }

    fn live(&self) -> bool {
        self.anchor.is_none()
    }

    /// Right edge for this frame of the UI, kept inside the retained frames.
    fn right_edge(&mut self, oldest: f64, newest: f64, dt: f64) -> f64 {
        let head = self.advance(newest, dt);
        let lo = (oldest + VISIBLE_FRAMES as f64).min(newest);
        // Frames that left the history (cleared, or past the 3 600) pull the view forward;
        // pulled up to the newest frame, it follows again.
        self.anchor = self.anchor.map(|a| a.clamp(lo, newest)).filter(|a| *a < newest - 0.5);
        self.anchor.unwrap_or(head)
    }

    /// Moves the view by `frames` (positive = newer). Reaching the newest frame follows it again.
    fn pan(&mut self, frames: f64, oldest: f64, newest: f64) {
        let lo = (oldest + VISIBLE_FRAMES as f64).min(newest);
        let to = (self.anchor.unwrap_or(self.head) + frames).clamp(lo, newest);
        if to >= newest - 0.5 {
            self.anchor = None;
        } else {
            self.anchor = Some(to);
        }
    }

    /// Stops following, so the frame the user picked stays where they clicked it.
    fn pin(&mut self) {
        self.anchor.get_or_insert(self.head);
    }

    fn follow(&mut self) {
        self.anchor = None;
    }
}

/// Gridline step for a chart topped at `top` µs: a round number of ms, at most four lines.
fn tick_step(top: Micros) -> Micros {
    const STEPS_MS: [Micros; 10] = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1_000];
    STEPS_MS.iter().map(|ms| ms * 1_000).find(|step| top / step <= 4).unwrap_or(top.max(1))
}

impl PerformancePanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<PerformanceService>, id: &SessionId, debug: bool) {
        let view = svc.view(id);
        if self.session.as_ref() != Some(id) {
            (self.session, self.scroll) = (Some(id.clone()), FrameScroll::default());
        }
        theme::tool_bar(ui, "performance_bar", |ui| bar(ui, svc, id, &view, debug));
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                summary(ui, &view);
                theme::panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    chart_header(ui, &mut self.scroll, &view);
                    chart(ui, &mut self.scroll, svc, id, &view);
                });
                ui.columns(2, |cols| {
                    theme::panel().show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        events(ui, svc, id, &view);
                    });
                    theme::panel().show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        overlays(ui, svc, id, &view);
                    });
                });
            });
        });
    }
}

fn bar(ui: &mut egui::Ui, svc: &Arc<PerformanceService>, id: &SessionId, view: &PerformanceView, debug: bool) {
    if view.paused {
        if ui.add(theme::primary_button("Retomar", theme::Icon::Play)).clicked() {
            svc.set_paused(id, false);
        }
    } else if theme::icon_button(ui, theme::Icon::Pause, "Pausar").clicked() {
        svc.set_paused(id, true);
    }
    if ui
        .add_enabled(
            !view.frames.is_empty(),
            egui::Button::image_and_text(
                theme::Icon::Trash.image(14.0, theme::TEXT_SOFT),
                egui::RichText::new("Limpar").size(12.0),
            ),
        )
        .clicked()
    {
        svc.clear(id);
    }
    theme::tag(ui, format!("Display a {:.0} Hz", view.refresh_rate.hz()), theme::TAG_TEXT);
    if view.paused {
        theme::tag_on(ui, "Pausado: frames novos são descartados", theme::WARN, theme::WARN_BG);
    }
    if debug {
        theme::tag_on(ui, DEBUG_WARNING, theme::WARN, theme::WARN_BG);
    }
    if let Some(f) = &view.failure {
        theme::tag_on(ui, f, theme::RED, theme::ERR_BG);
    }
}

/// The four figures of the reference: FPS, jank, build and raster.
fn summary(ui: &mut egui::Ui, view: &PerformanceView) {
    let s = view.stats;
    let empty = s.count == 0;
    let fps =
        average_fps(&view.frames, view.refresh_rate).map_or("—".into(), |f| format!("{f:.1}").replace('.', ","));
    let ms = |v: Micros| if empty { "—".to_string() } else { format_ms(v) };
    let jank = if empty { "—".into() } else { s.jank_count.to_string() };
    let jank_note =
        if empty { String::new() } else { format!("de {} ({:.1}%)", s.count, s.jank_percent).replace('.', ",") };
    let jank_color = if s.jank_count > 0 { theme::RED } else { egui::Color32::WHITE };
    let cards: [(&str, String, String, egui::Color32); 4] = [
        ("FPS médio", fps, String::new(), egui::Color32::WHITE),
        ("Frames com jank", jank, jank_note, jank_color),
        (
            "Build (UI), média",
            ms(s.avg_build),
            if empty { String::new() } else { format!("p90 {}", format_ms(s.p90_build)) },
            egui::Color32::WHITE,
        ),
        (
            "Raster, média",
            ms(s.avg_raster),
            if empty { String::new() } else { format!("p90 {}", format_ms(s.p90_raster)) },
            egui::Color32::WHITE,
        ),
    ];
    ui.columns(4, |cols| {
        for (ui, (label, value, note, color)) in cols.iter_mut().zip(cards) {
            theme::panel().inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::small(label));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(value).size(22.0).strong().color(color));
                    ui.label(theme::muted(note));
                });
            });
        }
    });
}

fn chart_header(ui: &mut egui::Ui, scroll: &mut FrameScroll, view: &PerformanceView) {
    ui.horizontal(|ui| {
        ui.label(theme::title("Tempo por frame"));
        ui.add_space(8.0);
        for (label, color) in
            [("UI (build)", theme::BLUE), ("Raster", theme::PURPLE), ("Acima do orçamento", theme::RED)]
        {
            ui.spacing_mut().item_spacing.x = 6.0;
            theme::swatch(ui, color);
            ui.label(egui::RichText::new(label).size(12.0));
            ui.add_space(6.0);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !scroll.live() {
                if ui.add(theme::primary_button("Voltar ao vivo", theme::Icon::Play)).clicked() {
                    scroll.follow();
                }
                ui.label(theme::muted("Parado na rolagem"));
            } else {
                let budget = format_ms(view.refresh_rate.frame_budget());
                ui.label(theme::muted(format!("Linha de {budget} = {:.0} Hz", view.refresh_rate.hz())));
            }
        });
    });
}

fn chart(
    ui: &mut egui::Ui,
    scroll: &mut FrameScroll,
    svc: &Arc<PerformanceService>,
    id: &SessionId,
    view: &PerformanceView,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART_HEIGHT), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    if view.frames.is_empty() {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, EMPTY, egui::FontId::proportional(13.0), theme::MUTED);
        return;
    }
    let plot = egui::Rect::from_min_max(rect.min + egui::vec2(52.0, 8.0), rect.max - egui::vec2(0.0, 18.0));
    let slot = plot.width() / VISIBLE_FRAMES as f32;
    let (oldest, newest) = (view.first_seq as f64, (view.first_seq + view.frames.len() as u64) as f64);

    // Scrolling (wheel, trackpad or drag) moves the view and stops it following new frames;
    // a click anywhere picks the nearest frame.
    let resp = ui.interact(plot, ui.id().with("perf_plot"), egui::Sense::click_and_drag());
    if resp.hovered() {
        let d = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta)); // the page must not scroll too
        if d != egui::Vec2::ZERO {
            scroll.pan(-f64::from(d.x + d.y) / f64::from(slot), oldest, newest);
        }
    }
    if resp.dragged() {
        scroll.pan(-f64::from(resp.drag_delta().x) / f64::from(slot), oldest, newest);
    }
    let dt = f64::from(ui.input(|i| i.stable_dt).min(0.1));
    let right = scroll.right_edge(oldest, newest, dt);
    if scroll.live() && (!view.paused || right < newest) {
        ui.ctx().request_repaint(); // SPEC-0007 section 8: bars arrive in real time
    }
    let x_of = |i: usize| plot.right() - (right - (oldest + i as f64)) as f32 * slot;
    // Nearest retained frame under x: clicks left or right of the bars still pick one.
    let index_at = |x: f32| {
        let seq = (right - f64::from((plot.right() - x) / slot)).floor() - oldest;
        seq.clamp(0.0, (view.frames.len() - 1) as f64) as usize
    };

    let budget = view.refresh_rate.frame_budget();
    let shown_from = index_at(plot.left());
    let shown_to = index_at(plot.right()) + 1;
    let shown = &view.frames[shown_from..shown_to.min(view.frames.len())];
    let target = shown.iter().map(|f| f.build.max(f.raster)).max().unwrap_or(0).max(budget * 2) as f32 * 1.1;
    // Ease the scale so a new peak (or one scrolling out) doesn't snap every bar.
    let top = ui.ctx().animate_value_with_time(ui.id().with("perf_chart_top"), target, 0.25);
    let y = move |v: f32| plot.bottom() - (v / top).min(1.0) * plot.height();
    let step = tick_step(top as Micros);
    for k in 0..=(top as Micros / step) {
        let v = (k * step) as f32;
        painter.hline(plot.x_range(), y(v), egui::Stroke::new(1.0_f32, theme::BORDER));
        painter.text(
            egui::pos2(plot.left() - 6.0, y(v)),
            egui::Align2::RIGHT_CENTER,
            format!("{} ms", k * step / 1_000),
            egui::FontId::monospace(10.0),
            theme::MUTED,
        );
    }
    painter.text(
        egui::pos2(plot.left(), plot.bottom() + 4.0),
        egui::Align2::LEFT_TOP,
        format!("{} frames retidos. Role ou arraste para ver os anteriores; clique num frame para ver os detalhes.", view.frames.len()),
        egui::FontId::proportional(11.0),
        theme::MUTED,
    );

    let selected = view.selected.as_ref().map(|(n, _)| *n);
    let hovered = resp.hover_pos().filter(|_| !resp.dragged()).map(|p| index_at(p.x));
    let bars = painter.with_clip_rect(plot);
    let bar_w = (slot * 0.42).max(1.0);
    for (i, f) in view.frames.iter().enumerate().take(shown_to + 1).skip(shown_from.saturating_sub(1)) {
        let left = x_of(i);
        let column = egui::Rect::from_x_y_ranges(left..=left + slot, plot.y_range());
        if selected == Some(f.number) {
            bars.rect_filled(column, 0.0, theme::SELECTED);
        } else if hovered == Some(i) {
            bars.rect_filled(column, 0.0, theme::BORDER);
        }
        for (k, (v, color)) in [(f.build, theme::BLUE), (f.raster, theme::PURPLE)].into_iter().enumerate() {
            let color = if v > budget { theme::RED } else { color };
            let bx = left + slot * 0.08 + k as f32 * bar_w;
            bars.rect_filled(egui::Rect::from_x_y_ranges(bx..=bx + bar_w, y(v as f32)..=plot.bottom()), 0.0, color);
        }
    }
    bars.add(theme::edge_fade(plot.with_max_x(plot.left() + CHART_FADE), true));
    bars.add(theme::edge_fade(plot.with_min_x(plot.right() - CHART_FADE), false));
    // Budget line over the bars, with its value at the right end as in DevTools.
    let by = y(budget as f32);
    painter.extend(egui::Shape::dashed_line(
        &[egui::pos2(plot.left(), by), egui::pos2(plot.right(), by)],
        egui::Stroke::new(1.0_f32, theme::CHART_BLUE),
        6.0,
        6.0,
    ));
    painter.text(
        egui::pos2(plot.right() - 4.0, by - 3.0),
        egui::Align2::RIGHT_BOTTOM,
        format_ms(budget),
        egui::FontId::monospace(10.0),
        theme::CHART_BLUE,
    );

    if let Some(i) = hovered {
        resp.clone().on_hover_ui_at_pointer(|ui| frame_tooltip(ui, &view.frames[i], view.refresh_rate));
    }
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let n = view.frames[index_at(pos.x)].number;
        scroll.pin();
        if selected != Some(n) {
            let (svc, id) = (svc.clone(), id.clone());
            tokio::spawn(async move { svc.select_frame(&id, n).await });
        }
    }
}

fn frame_tooltip(ui: &mut egui::Ui, f: &FrameTiming, rate: RefreshRate) {
    ui.label(theme::title(format!("Frame {}", f.number)));
    egui::Grid::new("perf_tip").num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
        for (label, v) in [("Build", f.build), ("Raster", f.raster), ("Total", f.elapsed), ("Vsync", f.vsync_overhead)]
        {
            ui.label(theme::muted(label));
            ui.label(theme::mono(format_ms(v)));
            ui.end_row();
        }
    });
    if f.is_jank(rate) {
        ui.label(egui::RichText::new("Jank: passou do orçamento").size(12.0).color(theme::RED));
    }
    ui.label(theme::small("Clique para ver os detalhes do frame."));
}

fn events(ui: &mut egui::Ui, svc: &Arc<PerformanceService>, id: &SessionId, view: &PerformanceView) {
    let Some((number, trace)) = &view.selected else {
        ui.label(theme::title("Detalhes do frame"));
        ui.add_space(8.0);
        ui.label(theme::muted(NO_SELECTION));
        return;
    };
    let frame = view.frames.iter().find(|f| f.number == *number);
    ui.horizontal(|ui| {
        ui.label(theme::title(format!("Frame {number}")));
        if let Some(f) = frame {
            if f.is_jank(view.refresh_rate) {
                theme::tag_on(ui, "Jank", theme::RED, theme::ERR_BG);
            } else {
                theme::tag_on(ui, "Dentro do orçamento", theme::GREEN, theme::GREEN_BG);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::icon_button(ui, theme::Icon::Close, "Fechar").clicked() {
                svc.deselect(id);
            }
        });
    });
    if let Some(f) = frame {
        frame_figures(ui, f, view.refresh_rate);
    } else {
        ui.label(theme::muted("Este frame saiu do histórico."));
    }
    ui.add_space(4.0);
    ui.label(theme::small("Eventos de timeline"));
    match trace {
        FrameTrace::Loading => {
            ui.label(theme::muted("Buscando eventos de timeline…"));
        }
        FrameTrace::Failed(e) => {
            ui.label(egui::RichText::new(e).size(12.0).color(theme::RED));
        }
        FrameTrace::Ready(t) if t.events.is_empty() => {
            ui.label(theme::muted("Nenhum evento de timeline neste intervalo."));
        }
        FrameTrace::Ready(t) => trace_list(ui, t, frame.map_or(0, |f| f.start_time)),
    }
}

/// Build, raster, total and vsync of the frame; a phase over the budget is red.
fn frame_figures(ui: &mut egui::Ui, f: &FrameTiming, rate: RefreshRate) {
    let budget = rate.frame_budget();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        for (label, v, over) in [
            ("Build (UI)", f.build, f.build > budget),
            ("Raster", f.raster, f.raster > budget),
            ("Total", f.elapsed, false),
            ("Vsync overhead", f.vsync_overhead, false),
        ] {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(theme::small(label));
                let color = if over { theme::RED } else { egui::Color32::WHITE };
                ui.label(egui::RichText::new(format_ms(v)).size(16.0).strong().color(color));
            });
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(theme::small("Orçamento"));
            ui.label(egui::RichText::new(format_ms(budget)).size(16.0).color(theme::TEXT_SOFT));
        });
    });
}

fn trace_list(ui: &mut egui::Ui, t: &TimelineTrace, origin: Micros) {
    egui::ScrollArea::vertical().id_salt("perf_events").max_height(260.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (thread, events) in t.by_thread() {
            ui.add_space(8.0);
            ui.label(theme::small(thread));
            theme::header_line(ui);
            for e in events {
                let long = e.duration > LONG_EVENT;
                let r = ui.horizontal(|ui| {
                    let dur = theme::mono(format_ms(e.duration));
                    let dur = if long { dur.color(theme::WARN).strong() } else { dur.color(theme::TEXT_SOFT) };
                    ui.add_sized([72.0, ROW_HEIGHT], egui::Label::new(dur));
                    ui.add_sized(
                        [72.0, ROW_HEIGHT],
                        egui::Label::new(theme::mono(format!("+{}", format_ms(e.start - origin))).color(theme::MUTED)),
                    );
                    let name = egui::RichText::new(&e.name).size(12.0);
                    ui.add(egui::Label::new(if long { name.color(egui::Color32::WHITE) } else { name }).truncate());
                    ui.label(theme::small(&e.category));
                });
                theme::row_line(ui, r.response.rect.with_max_x(ui.max_rect().right()));
            }
        }
    });
}

fn overlays(ui: &mut egui::Ui, svc: &Arc<PerformanceService>, id: &SessionId, view: &PerformanceView) {
    ui.label(theme::title("Overlays de depuração"));
    ui.label(theme::muted("Desenhados no app em execução."));
    ui.add_space(4.0);
    for o in Overlay::ALL {
        let state = view.overlays.get(o);
        // SPEC-0007 CA-10: an extension the app did not register leaves its switch disabled.
        let clicked =
            ui.add_enabled_ui(state.is_some(), |ui| theme::switch(ui, state == Some(true), overlay_label(o))).inner;
        if state.is_none() {
            ui.label(theme::small("Indisponível neste app ou modo de build."));
        }
        if clicked && let Some(on) = state {
            let (svc, id) = (svc.clone(), id.clone());
            tokio::spawn(async move { svc.set_overlay(&id, o, !on).await });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(build: Micros, raster: Micros) -> FrameTiming {
        FrameTiming { number: 1, start_time: 0, elapsed: 0, build, raster, vsync_overhead: 0 }
    }

    #[test]
    fn scroll_moves_steadily_toward_new_frames_and_snaps_on_big_jumps() {
        let mut s = FrameScroll::default();
        assert_eq!(s.advance(5_000.0, 0.016), 5_000.0); // first sight: no slide from zero
        let mut last = 5_000.0;
        let mut steps = vec![];
        for tick in 0..60 {
            let newest = 5_000.0 + 6.0 * (tick / 6 + 1) as f64; // a batch of 6 frames every 100 ms
            let h = s.advance(newest, 1.0 / 60.0);
            assert!(h >= last && h <= newest);
            steps.push(h - last);
            last = h;
        }
        let late = &steps[30..];
        let (lo, hi) = late.iter().fold((f64::MAX, 0.0_f64), |(lo, hi), d| (lo.min(*d), hi.max(*d)));
        assert!(lo > 0.0 && hi / lo < 4.0, "uneven steps {late:?}");
        assert_eq!(s.advance(1.0, 0.016), 1.0); // another session
    }

    #[test]
    fn scrolling_back_stops_following_and_reaching_the_end_follows_again() {
        let mut s = FrameScroll::default();
        assert_eq!(s.right_edge(0.0, 1_000.0, 0.016), 1_000.0);
        s.pan(-100.0, 0.0, 1_000.0);
        assert!(!s.live());
        // New frames arrive: the view does not move.
        assert_eq!(s.right_edge(0.0, 1_200.0, 0.016), 900.0);
        // It cannot go past the oldest retained frame.
        s.pan(-10_000.0, 0.0, 1_200.0);
        assert_eq!(s.right_edge(0.0, 1_200.0, 0.016), VISIBLE_FRAMES as f64);
        s.pan(10_000.0, 0.0, 1_200.0);
        assert!(s.live());
    }

    #[test]
    fn picking_a_frame_pins_the_view_and_clearing_returns_to_live() {
        let mut s = FrameScroll::default();
        s.right_edge(0.0, 500.0, 0.016);
        s.pin();
        assert_eq!(s.right_edge(0.0, 800.0, 0.016), 500.0);
        // "Limpar", then 5 new frames: everything the view held is gone, so it follows again.
        s.right_edge(800.0, 805.0, 0.016);
        assert!(s.live());
    }

    #[test]
    fn ticks_are_round_milliseconds() {
        assert_eq!(tick_step(36_000), 10_000);
        assert_eq!(tick_step(3_500), 1_000);
        assert_eq!(tick_step(180_000), 50_000);
    }

    #[test]
    fn formats_milliseconds_with_comma() {
        assert_eq!(format_ms(6_120), "6,1 ms");
    }

    #[test]
    fn average_fps_is_capped_by_the_display_and_drops_with_slow_frames() {
        let rate = RefreshRate::DEFAULT;
        assert_eq!(average_fps(&[], rate), None);
        let fast = average_fps(&[frame(1_000, 1_000)], rate).unwrap();
        assert!((fast - 60.0).abs() < 0.01, "{fast}"); // budget is rounded to whole µs
        let fps = average_fps(&[frame(16_667, 0), frame(50_001, 0)], rate).unwrap();
        assert!((fps - 30.0).abs() < 0.01, "{fps}");
    }
}
