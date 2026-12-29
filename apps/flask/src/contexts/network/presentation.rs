//! Painel do inspetor de network (SPEC-0004 seção 8).
use super::application::{HarExport, NetworkAvailability, NetworkFilter, NetworkService, NetworkView, StatusClass};
use super::domain::{
    CaptureSummary, Headers, HttpBody, HttpTransaction, Micros, TransactionStatus, classify_body, group_by_base_url,
    is_sensitive_header, mask_header, render_body, to_curl,
};
use crate::shared_kernel::{Preferences, SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;

pub const UNAVAILABLE: &str = "Network indisponível para este app";
pub const EMPTY: &str = "Aguardando requisições HTTP feitas com dart:io.";
pub const NO_MATCH: &str = "Nenhuma requisição corresponde.";
pub const NO_BASE_URL: &str = "Sem base URL";
const UNSUPPORTED: &str = "Só aparecem requisições feitas com o HttpClient de dart:io (inclui http e dio). Clientes como cupertino_http e cronet_http, e a plataforma web, não passam por ele.";
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "DELETE", "PATCH"];
const COLUMNS: [&str; 7] = ["Método", "URL", "Status", "Tipo", "Tamanho", "Tempo", "Hora"];
const METHOD_WIDTH: f32 = 64.0;
/// Fixed in English, the names every HTTP inspector uses (SPEC-0037).
const DETAIL_TABS: [&str; 7] =
    ["General", "Request Headers", "Request Body", "Response Headers", "Response Body", "Timing", "cURL"];
/// "Copiado" stays this long on the cURL button.
const COPIED_FOR: f64 = 2.0;
/// Room the table keeps under a bottom detail panel: summary line, header and a couple of rows.
/// Placement toggles and "Fechar" at the top right of the detail panel.
const CONTROLS_WIDTH: f32 = 112.0;
const TABLE_FLOOR: f32 = 140.0;
const DETAIL_MIN_HEIGHT: f32 = 160.0;
/// Room the table keeps beside a right detail panel: its fixed columns plus some URL.
// Fixed columns (500) plus gaps, with about 160 left for the URL.
const TABLE_MIN_WIDTH: f32 = 720.0;
const DETAIL_MIN_WIDTH: f32 = 320.0;

/// Where the transaction details sit (SPEC-0034): a choice of this screen, not of the domain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailPlacement {
    #[default]
    Bottom,
    Right,
}

impl DetailPlacement {
    const SECTION: &str = "network";
    const KEY: &str = "detail_placement";

    fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Right => "right",
        }
    }

    /// Anything but "right" (missing, unknown, unreadable) is the default, below the table.
    fn parse(value: Option<&str>) -> Self {
        if value == Some("right") { Self::Right } else { Self::Bottom }
    }
}

/// One line of the table: a transaction, or a base URL group's header when grouped (SPEC-0036).
#[derive(Clone, Debug, PartialEq)]
pub enum TableLine {
    Group { base_url: Option<String>, count: usize, collapsed: bool },
    Transaction(Arc<HttpTransaction>),
}

/// The visible transactions as table lines; a collapsed group keeps only its header.
pub fn table_lines(
    transactions: &[Arc<HttpTransaction>],
    grouped: bool,
    collapsed: &HashSet<Option<String>>,
) -> Vec<TableLine> {
    if !grouped {
        return transactions.iter().cloned().map(TableLine::Transaction).collect();
    }
    let mut lines = vec![];
    for g in group_by_base_url(transactions) {
        let folded = collapsed.contains(&g.base_url);
        lines.push(TableLine::Group { base_url: g.base_url, count: g.transactions.len(), collapsed: folded });
        if !folded {
            lines.extend(g.transactions.into_iter().map(TableLine::Transaction));
        }
    }
    lines
}

/// Tallest the bottom detail panel may grow in an area `available` high, so the table never ends up under it.
pub fn detail_max_height(available: f32) -> f32 {
    (available - TABLE_FLOOR).max(DETAIL_MIN_HEIGHT)
}

/// Text next to "Exportar HAR" (SPEC-0027).
pub fn har_status(e: &HarExport) -> String {
    match e {
        HarExport::Running { done, total } => format!("Exportando {done} de {total}…"),
        HarExport::Done { path, .. } => format!("HAR gravado em {}", path.display()),
        HarExport::Failed(reason) => format!("Falha ao exportar HAR: {reason}"),
    }
}

pub fn format_duration(d: Option<Micros>) -> String {
    match d {
        None => "…".into(),
        Some(d) if d < 1_000_000 => format!("{} ms", d / 1000),
        Some(d) => format!("{:.2} s", d as f64 / 1_000_000.0),
    }
}

pub fn format_size(bytes: Option<usize>) -> String {
    match bytes {
        None => "—".into(),
        Some(b) if b < 1024 => format!("{b} B"),
        Some(b) if b < 1024 * 1024 => format!("{:.1} KB", b as f64 / 1024.0),
        Some(b) => format!("{:.1} MB", b as f64 / 1024.0 / 1024.0),
    }
}

/// "Tempo total 14,2 s · 1,6 MB transferidos" (SPEC-0028).
pub fn summary_line(s: &CaptureSummary) -> String {
    let elapsed = match s.elapsed {
        None => "—".into(),
        Some(d) if d < 1_000_000 => format!("{} ms", d / 1000),
        Some(d) => format!("{:.1} s", d as f64 / 1_000_000.0).replace('.', ","),
    };
    let bytes = format_size(Some(usize::try_from(s.bytes).unwrap_or(usize::MAX))).replace('.', ",");
    format!("Tempo total {elapsed} · {bytes} transferidos")
}

/// Sensitive headers the user chose to show; forgotten when the selected
/// transaction changes (SPEC-0028 CA-07).
#[derive(Default)]
pub struct Revealed {
    transaction: String,
    headers: HashSet<String>,
}

impl Revealed {
    fn follow(&mut self, transaction: &str) {
        if self.transaction != transaction {
            self.transaction = transaction.to_string();
            self.headers.clear();
        }
    }
    pub fn is_shown(&mut self, transaction: &str, header: &str) -> bool {
        self.follow(transaction);
        self.headers.contains(header)
    }
    pub fn toggle(&mut self, transaction: &str, header: &str) {
        self.follow(transaction);
        if !self.headers.remove(header) {
            self.headers.insert(header.to_string());
        }
    }
}

pub fn status_label(t: &HttpTransaction) -> String {
    match t.status {
        TransactionStatus::Failed => "falhou".into(),
        TransactionStatus::Pending => "…".into(),
        TransactionStatus::Completed => t.status_code.map_or_else(String::new, |c| c.to_string()),
    }
}

/// Wall-clock `HH:MM:SS` of a VM timestamp (microseconds since the epoch).
fn format_clock(us: Micros) -> String {
    chrono::Local.timestamp_micros(us).single().map_or_else(|| "--:--:--".into(), |t| t.format("%H:%M:%S").to_string())
}

/// Host and path of the URL column, cut to `max` characters from the left: the end of the path is what tells
/// the requests to one host apart. An unparsable URI is all path. Without `with_host` (grouped by base URL,
/// SPEC-0036) the host is left out, as the group's header shows it.
fn url_tail(uri: &str, max: usize, with_host: bool) -> (String, String) {
    let (host, path) = url::Url::parse(uri)
        .ok()
        .and_then(|u| Some((u.host_str()?.to_string(), u.path().to_string())))
        .unwrap_or_else(|| (String::new(), uri.to_string()));
    let host = if with_host { host } else { String::new() };
    let (h, p) = (host.chars().count(), path.chars().count());
    if h + p <= max {
        return (host, path);
    }
    let drop = h + p + 1 - max; // one character goes to the ellipsis
    if drop < h {
        (format!("…{}", host.chars().skip(drop).collect::<String>()), path)
    } else {
        ("…".into(), path.chars().skip(drop - h).collect())
    }
}

fn status_color(t: &HttpTransaction) -> egui::Color32 {
    match StatusClass::of(t) {
        Some(StatusClass::S2xx) => theme::GREEN,
        Some(StatusClass::S3xx) => theme::BLUE,
        Some(StatusClass::S4xx) => theme::WARN,
        Some(StatusClass::S5xx | StatusClass::Failed) => theme::RED,
        None => theme::MUTED,
    }
}

fn method_color(m: &str) -> egui::Color32 {
    match m {
        "GET" => theme::GREEN,
        "POST" => theme::BLUE,
        _ => theme::WARN,
    }
}

#[derive(Default)]
pub struct NetworkPanel {
    text: String,
    show_unsupported: bool,
    tab: usize,
    /// When "Copiar" was clicked (egui time), for the 2 s "Copiado".
    copied_at: Option<f64>,
    revealed: Revealed,
    /// "Agrupar por base URL" and the groups folded by the user, by base URL (SPEC-0036).
    grouped: bool,
    collapsed: HashSet<Option<String>>,
    placement: DetailPlacement,
    /// Where the placement is kept between launches; `None` keeps it for this run only.
    prefs: Option<Preferences>,
    /// Why the last placement chosen was not saved, if it was not (SPEC-0041).
    unsaved: Option<String>,
}

impl NetworkPanel {
    pub fn new(prefs: Option<Preferences>) -> Self {
        let saved = prefs.as_ref().and_then(|p| p.get(DetailPlacement::SECTION, DetailPlacement::KEY));
        Self { placement: DetailPlacement::parse(saved.as_deref()), prefs, ..Self::default() }
    }

    /// Moves the details at once; the selection, the open tab and revealed headers stay as they are.
    /// A failed write only means the choice is not kept for the next launch (SPEC-0034 CA-07).
    pub fn set_placement(&mut self, placement: DetailPlacement) {
        self.placement = placement;
        let set = |p: &Preferences| p.set(DetailPlacement::SECTION, DetailPlacement::KEY, placement.as_str()).err();
        self.unsaved = self.prefs.as_ref().and_then(set);
    }

    pub fn placement(&self) -> DetailPlacement {
        self.placement
    }

    /// Why the last placement chosen was not saved, if it was not.
    pub fn unsaved(&self) -> Option<&str> {
        self.unsaved.as_deref()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: Option<&SessionId>) {
        let Some(id) = id else {
            theme::empty_state(ui, EMPTY, "");
            return;
        };
        let view = svc.view(id);
        if view.availability == NetworkAvailability::Unavailable {
            theme::empty_state(ui, UNAVAILABLE, "");
            self.unsupported(ui);
            return;
        }
        let mut filter = view.filter.clone();
        theme::tool_bar(ui, "net_filters", |ui| {
            // Right group first, so the filters wrap in the width left over instead of running under it.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                theme::search_field(ui, &mut self.text, "Filtrar URL", 220.0);
                filter.text.clone_from(&self.text);
                ui.label(theme::muted(format!("{} de {}", view.transactions.len(), view.total_count)));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                    Self::filters(ui, svc, id, &view, &mut filter);
                    // Sized to its label, as the console's "Agrupar por logger": a bare switch takes the whole row.
                    ui.add_space(4.0);
                    ui.allocate_ui(egui::vec2(186.0, theme::ROW_HEIGHT), |ui| {
                        if theme::switch(ui, self.grouped, "Agrupar por base URL") {
                            self.grouped = !self.grouped;
                        }
                    });
                });
            });
        });
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        self.after_filters(ui, svc, id, &view);
    }

    fn filters(
        ui: &mut egui::Ui,
        svc: &Arc<NetworkService>,
        id: &SessionId,
        view: &NetworkView,
        filter: &mut NetworkFilter,
    ) {
        {
            let label = if view.recording { "Pausar gravação" } else { "Retomar gravação" };
            let icon = if view.recording { theme::Icon::Pause } else { theme::Icon::Play };
            if ui.add(theme::primary_button(label, icon)).clicked() {
                svc.set_recording(id, !view.recording);
            }
            if theme::icon_button(ui, theme::Icon::Trash, "Limpar").clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.clear(&id).await });
            }
            let running = matches!(view.har_export, Some(HarExport::Running { .. }));
            let export = egui::Button::new(egui::RichText::new("Exportar HAR").size(12.0));
            if ui.add_enabled(!view.transactions.is_empty() && !running, export).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("flask-requisicoes.har")
                    .add_filter("HAR", &["har"])
                    .save_file()
            {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.export_har(&id, path).await });
            }
            if let Some(e) = &view.har_export {
                let color = if matches!(e, HarExport::Failed(_)) { theme::RED } else { theme::MUTED };
                ui.label(theme::small(har_status(e)).color(color));
            }
            ui.add_space(4.0);
            let all = !filter.only_errors && !filter.only_slow;
            if theme::chip(ui, format!("Todas {}", view.summary.total), all) {
                (filter.only_errors, filter.only_slow) = (false, false);
            }
            for m in METHODS {
                let on = filter.methods.contains(m);
                if theme::chip(ui, m, on) {
                    if on {
                        filter.methods.remove(m)
                    } else {
                        filter.methods.insert(m.to_string())
                    };
                }
            }
            if theme::chip(ui, format!("Erros {}", view.summary.errors), filter.only_errors) {
                filter.only_errors = !filter.only_errors;
            }
            if theme::chip(ui, format!("Lentas >1 s {}", view.summary.slow), filter.only_slow) {
                filter.only_slow = !filter.only_slow;
            }
            for c in StatusClass::ALL {
                let on = filter.status_classes.contains(&c);
                if theme::chip(ui, c.label(), on) {
                    if on {
                        filter.status_classes.remove(&c)
                    } else {
                        filter.status_classes.insert(c)
                    };
                }
            }
        }
    }

    fn after_filters(&mut self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: &SessionId, view: &NetworkView) {
        if let Some(t) = &view.selected {
            let frame = theme::bar(theme::BG, egui::Margin::ZERO);
            match self.placement {
                // The table keeps its header and a few rows however far the panel is dragged.
                DetailPlacement::Bottom => {
                    egui::TopBottomPanel::bottom("net_detail")
                        .resizable(true)
                        .default_height(300.0)
                        .min_height(DETAIL_MIN_HEIGHT)
                        .max_height(detail_max_height(ui.available_height()))
                        .frame(frame)
                        .show_inside(ui, |ui| self.detail(ui, svc, id, t));
                }
                DetailPlacement::Right => {
                    egui::SidePanel::right("net_detail_side")
                        .resizable(true)
                        .default_width(400.0)
                        .min_width(DETAIL_MIN_WIDTH)
                        .max_width((ui.available_width() - TABLE_MIN_WIDTH).max(DETAIL_MIN_WIDTH))
                        .frame(frame)
                        .show_inside(ui, |ui| self.detail(ui, svc, id, t));
                }
            }
        }
        if view.transactions.is_empty() {
            theme::empty_state_with(
                ui,
                Some(theme::Icon::Network),
                if view.total_count == 0 { EMPTY } else { NO_MATCH },
                "",
            );
            ui.vertical_centered(|ui| self.unsupported(ui));
            return;
        }
        egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 4 }).show(ui, |ui| {
            ui.label(theme::small(summary_line(&view.summary)).color(theme::MUTED));
        });
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
            let lines = table_lines(&view.transactions, self.grouped, &self.collapsed);
            let selected = view.selected.as_ref().map(|s| s.key.as_str());
            if let Some(base_url) = self.table(ui, svc, id, &lines, selected)
                && !self.collapsed.remove(&base_url)
            {
                self.collapsed.insert(base_url);
            }
        });
    }

    /// Returns the base URL of the group header clicked this frame, to fold or unfold.
    fn table(
        &self,
        ui: &mut egui::Ui,
        svc: &Arc<NetworkService>,
        id: &SessionId,
        lines: &[TableLine],
        selected: Option<&str>,
    ) -> Option<Option<String>> {
        let mut toggled = None;
        let head = |ui: &mut egui::Ui, h: &str| {
            ui.label(theme::small(h));
        };
        let (table, width) = table_layout(ui);
        table
            .header(32.0, |mut h| {
                for t in COLUMNS {
                    h.col(|ui| head(ui, t));
                }
            })
            .body(|body| {
                body.rows(theme::ROW_HEIGHT, lines.len(), |mut row| {
                    let t = match &lines[row.index()] {
                        TableLine::Transaction(t) => t,
                        TableLine::Group { base_url, count, collapsed } => {
                            if group_header(&mut row, width, base_url.as_deref(), *count, *collapsed) {
                                toggled = Some(base_url.clone());
                            }
                            return;
                        }
                    };
                    row.set_selected(selected == Some(t.key.as_str()));
                    let slow = t.is_slow();
                    row.col(|ui| {
                        ui.label(theme::mono(&t.method).color(method_color(&t.method)));
                    });
                    row.col(|ui| {
                        let glyph = ui.fonts(|f| f.glyph_width(&egui::FontId::monospace(12.0), '0'));
                        let (host, path) = url_tail(&t.uri, (ui.available_width() / glyph) as usize, !self.grouped);
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(theme::mono(host).color(theme::TEXT_SOFT));
                        ui.label(theme::mono(path));
                    });
                    row.col(|ui| {
                        ui.label(theme::mono(status_label(t)).color(status_color(t)));
                    });
                    row.col(|ui| {
                        let ty = t.mime_type().unwrap_or_else(|| "—".into());
                        ui.add(egui::Label::new(theme::mono(ty).color(theme::TEXT_SOFT)).truncate());
                    });
                    row.col(|ui| {
                        ui.label(theme::mono(format_size(t.response_size())));
                    });
                    row.col(|ui| {
                        let color = if slow { theme::WARN } else { theme::TEXT };
                        ui.label(theme::mono(format_duration(t.duration())).color(color));
                    });
                    row.col(|ui| {
                        ui.label(theme::mono(format_clock(t.start_time)).color(theme::MUTED));
                    });
                    if row.response().clicked() {
                        let (svc, id, key) = (svc.clone(), id.clone(), t.key.clone());
                        tokio::spawn(async move { svc.select(&id, Some(key)).await });
                    }
                });
            });
        toggled
    }

    fn unsupported(&mut self, ui: &mut egui::Ui) {
        if ui.button("Quais clientes não são suportados?").clicked() {
            self.show_unsupported = !self.show_unsupported;
        }
        if self.show_unsupported {
            ui.label(theme::muted(UNSUPPORTED));
        }
    }

    fn detail(&mut self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: &SessionId, t: &HttpTransaction) {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 0)).show(ui, |ui| {
            // The buttons sit at the end of the first tab row; the tabs wrap under them when the panel is narrow.
            let at = egui::pos2(ui.max_rect().right() - CONTROLS_WIDTH, ui.cursor().top());
            let controls = egui::Rect::from_min_size(at, egui::vec2(CONTROLS_WIDTH, 36.0));
            self.detail_controls(&mut ui.new_child(egui::UiBuilder::new().max_rect(controls)), svc, id);
            if let Some(i) = theme::tabs_beside(ui, &DETAIL_TABS, self.tab, CONTROLS_WIDTH + 16.0) {
                self.tab = i;
            }
        });
        theme::header_line(ui);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
            theme::panel().show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::both().auto_shrink([false; 2]).show(ui, |ui| match self.tab {
                    0 => general(ui, t),
                    1 => headers(ui, Some(&t.request_headers), &mut self.revealed, &t.key, "req"),
                    2 => body(ui, t.request_body.as_ref(), Some(&t.request_headers)),
                    3 => headers(ui, t.response_headers.as_ref(), &mut self.revealed, &t.key, "resp"),
                    4 => body(ui, t.response_body.as_ref(), t.response_headers.as_ref()),
                    5 => phases(ui, t),
                    _ => self.curl(ui, t),
                });
            });
        });
    }
}

impl NetworkPanel {
    /// Placement choice (SPEC-0034) and "Fechar", right-aligned on a tab-high row.
    fn detail_controls(&mut self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: &SessionId) {
        let size = egui::vec2(CONTROLS_WIDTH, 36.0);
        ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let close = egui::Button::image(theme::Icon::Close.image(14.0, theme::TEXT_SOFT))
                .frame(false)
                .min_size(egui::vec2(28.0, 28.0));
            if ui.add(close).on_hover_text("Fechar").clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.select(&id, None).await });
            }
            ui.add_space(8.0);
            for (placement, icon, hint) in [
                (DetailPlacement::Right, theme::Icon::LayoutRight, "Detalhes à direita"),
                (DetailPlacement::Bottom, theme::Icon::LayoutBottom, "Detalhes embaixo"),
            ] {
                let on = self.placement == placement;
                if theme::icon_toggle(ui, icon, hint, on).clicked() && !on {
                    self.set_placement(placement);
                }
            }
        });
    }

    fn curl(&mut self, ui: &mut egui::Ui, t: &HttpTransaction) {
        let cmd = to_curl(t);
        let now = ui.input(|i| i.time);
        let copied = self.copied_at.is_some_and(|at| now - at < COPIED_FOR);
        let (label, icon) = if copied { ("Copiado", theme::Icon::Check) } else { ("Copiar", theme::Icon::Layers) };
        if theme::icon_button(ui, icon, label).clicked() {
            ui.ctx().copy_text(cmd.clone());
            self.copied_at = Some(now);
        }
        if copied {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        ui.add_space(6.0);
        ui.add(egui::Label::new(theme::mono(cmd)).wrap());
    }
}

/// The requests table's columns for the current width, and that width: a group header spans all of it.
fn table_layout(ui: &mut egui::Ui) -> (egui_extras::TableBuilder<'_>, f32) {
    use egui_extras::{Column, TableBuilder};
    ui.style_mut().interaction.selectable_labels = false; // text selection would swallow the row click
    let width = ui.available_rect_before_wrap().width() - ui.spacing().scroll.allocated_width(); // as egui_extras
    // egui_extras keeps each column at least as wide as the widest content it once held, and a truncated URL
    // always fills its column, so the URL column would never shrink after the area does (detail panel on the
    // right, narrower window) and the table would run under the panel. No column here is resizable or
    // automatic, so dropping the stored widths every frame just lays the columns out from the current width.
    let table = TableBuilder::new(ui);
    table.reset();
    let table = table
        // The default 200 pt floor made the table spill under the detail panel when less room was left.
        .min_scrolled_height(0.0)
        .max_scroll_height(f32::INFINITY)
        .striped(false)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        // Unclipped (`exact` clips): a group header paints its band and text from this cell across the row.
        .column(Column::exact(METHOD_WIDTH).clip(false))
        .column(Column::remainder().at_least(40.0).clip(true))
        .column(Column::exact(64.0))
        .column(Column::exact(140.0).clip(true))
        .column(Column::exact(80.0))
        .column(Column::exact(80.0))
        .column(Column::exact(72.0));
    (table, width)
}

/// Header line of a base URL group (SPEC-0036, SPEC-0038), drawn over the whole row by `group_band`. Returns true
/// when clicked (fold or unfold).
fn group_header(
    row: &mut egui_extras::TableRow<'_, '_>,
    width: f32,
    base_url: Option<&str>,
    count: usize,
    collapsed: bool,
) -> bool {
    // No hover fill: the later cells would paint it over the text running across them, and the console's group
    // header does not light up either.
    row.set_hovered(false);
    row.col(|ui| group_band(ui, width, base_url, count, collapsed));
    for _ in 1..COLUMNS.len() {
        row.col(|_| {});
    }
    row.response().on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Paints a group header from the Método cell across a row `width` wide: the surface band and its top line, the fold
/// arrow, then the server icon and the base URL from the URL column on, the URL cut before its count ever is. The Método column is not clipped,
/// and the text goes in a child `Ui` so the cell keeps its size.
fn group_band(ui: &mut egui::Ui, width: f32, base_url: Option<&str>, count: usize, collapsed: bool) {
    let cell = ui.max_rect();
    let gap = ui.spacing().item_spacing;
    let row = egui::Rect::from_min_size(cell.min, egui::vec2(width, cell.height()));
    let band = row.expand2(0.5 * gap); // the same gapless rect egui_extras fills for a selected row
    ui.painter().rect_filled(band, 0.0, theme::SURFACE);
    ui.painter().hline(band.x_range(), band.top(), ui.visuals().widgets.noninteractive.bg_stroke);
    let icon = if collapsed { theme::Icon::ChevronRight } else { theme::Icon::ChevronDown };
    ui.add(icon.image(12.0, theme::TEXT_SOFT));

    let text = egui::Rect::from_min_max(egui::pos2(cell.left() + METHOD_WIDTH + gap.x, cell.top()), row.max);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(layout));
    ui.spacing_mut().item_spacing.x = 8.0;
    ui.add(theme::Icon::ServerStack.image(14.0, theme::TEXT_SOFT));
    let count = egui::WidgetText::from(theme::small(count.to_string())).into_galley(
        &ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let room = (ui.available_width() - count.size().x - ui.spacing().item_spacing.x).max(0.0);
    let name = match base_url {
        Some(b) => theme::mono(b).color(theme::TEXT),
        None => theme::small(NO_BASE_URL).color(theme::TEXT_SOFT),
    };
    ui.allocate_ui(egui::vec2(room, cell.height()), |ui| ui.add(egui::Label::new(name).truncate()));
    ui.label(count);
}

fn general(ui: &mut egui::Ui, t: &HttpTransaction) {
    egui::Grid::new("net_general").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        let size = format_size(t.response_size());
        let rows = [
            ("URL", t.uri.clone()),
            ("Método", t.method.clone()),
            ("Status", status_label(t)),
            ("Duração", format_duration(t.duration())),
            ("Tamanho", size),
            ("Hora", format_clock(t.start_time)),
        ];
        for (k, v) in rows {
            ui.label(theme::muted(k));
            ui.add(egui::Label::new(theme::mono(v)).wrap()); // last column: wraps at the panel edge
            ui.end_row();
        }
    });
    if let Some(e) = &t.error {
        ui.add_space(6.0);
        ui.label(theme::mono(e).color(theme::RED));
    }
    if !t.detail_loaded && t.status != TransactionStatus::Pending {
        ui.label(theme::muted("Carregando…"));
    }
}

fn phases(ui: &mut egui::Ui, t: &HttpTransaction) {
    if t.events.is_empty() {
        ui.label(theme::muted("Sem fases registradas."));
    }
    egui::Grid::new("net_phases").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        for e in &t.events {
            ui.label(theme::mono(format!("+{}", format_duration(Some(e.at - t.start_time)))).color(theme::MUTED));
            ui.label(theme::mono(&e.name));
            ui.end_row();
        }
    });
}

fn headers(ui: &mut egui::Ui, h: Option<&Headers>, revealed: &mut Revealed, tx: &str, side: &str) {
    match h {
        Some(h) if !h.is_empty() => {
            egui::Grid::new("net_headers").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                for (k, v) in h {
                    let value = v.join(", ");
                    ui.label(theme::mono(k).color(theme::BLUE));
                    // The value is the grid's last column so it wraps at the panel edge; the reveal toggle sits at
                    // its right end.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let shown_value = if is_sensitive_header(k) {
                            let id = format!("{side}:{}", k.to_lowercase());
                            let shown = revealed.is_shown(tx, &id);
                            // shortcut: text toggle until the Hugeicons "view"/"view-off" icons are added to assets/icons.
                            let label = if shown { "Ocultar" } else { "Mostrar" };
                            if ui.add(egui::Button::new(theme::small(label)).frame(false)).clicked() {
                                revealed.toggle(tx, &id);
                            }
                            if shown { value } else { mask_header(k, &value) }
                        } else {
                            value
                        };
                        ui.vertical(|ui| ui.add(egui::Label::new(theme::mono(shown_value)).wrap()));
                    });
                    ui.end_row();
                }
            });
        }
        _ => {
            ui.label(theme::muted("Sem cabeçalhos."));
        }
    }
}

fn body(ui: &mut egui::Ui, b: Option<&HttpBody>, h: Option<&Headers>) {
    let Some(b) = b.filter(|b| b.full_length > 0) else {
        ui.label(theme::muted("Sem corpo."));
        return;
    };
    match render_body(b, classify_body(h)) {
        Some(text) => {
            if b.truncated {
                ui.label(theme::muted(format!(
                    "Truncado em {} de {}.",
                    format_size(Some(b.bytes.len())),
                    format_size(Some(b.full_length))
                )));
            }
            ui.label(theme::mono(text));
        }
        // shortcut: no image preview (needs egui's image loaders); show the size, add a preview if asked.
        None => {
            ui.label(theme::muted(format!("Binário ({}).", format_size(Some(b.full_length)))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh `preferences.json` path in its own temp folder; `content` is written first when given.
    fn prefs_with(name: &str, content: Option<&str>) -> (Preferences, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flask-prefs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        if let Some(c) = content {
            std::fs::write(&path, c).unwrap();
        }
        (Preferences::new(path.clone()), path)
    }

    #[test]
    fn spec_0037_ca_01_detail_tabs_are_named_in_english() {
        let names =
            ["General", "Request Headers", "Request Body", "Response Headers", "Response Body", "Timing", "cURL"];
        assert_eq!(DETAIL_TABS, names);
    }

    #[test]
    fn spec_0034_ca_01_without_preferences_the_details_sit_below() {
        let (prefs, _) = prefs_with("ca01", None);
        assert_eq!(NetworkPanel::new(Some(prefs)).placement, DetailPlacement::Bottom);
        assert_eq!(NetworkPanel::new(None).placement, DetailPlacement::Bottom);
    }

    #[test]
    fn spec_0034_ca_02_saved_right_opens_on_the_right() {
        let (prefs, _) = prefs_with("ca02", Some(r#"{"network": {"detail_placement": "right"}}"#));
        assert_eq!(NetworkPanel::new(Some(prefs)).placement, DetailPlacement::Right);
    }

    #[test]
    fn spec_0034_ca_03_invalid_json_or_unknown_value_falls_back_to_below() {
        for (name, content) in [("ca03a", "{not json"), ("ca03b", r#"{"network": {"detail_placement": "left"}}"#)] {
            let (prefs, _) = prefs_with(name, Some(content));
            assert_eq!(NetworkPanel::new(Some(prefs)).placement, DetailPlacement::Bottom, "{content}");
        }
    }

    #[test]
    fn spec_0034_ca_04_choosing_right_is_saved_and_other_fields_stay() {
        let (prefs, path) = prefs_with("ca04", Some(r#"{"console": {"x": "1"}, "network": {"other": "y"}}"#));
        let mut panel = NetworkPanel::new(Some(prefs));
        panel.set_placement(DetailPlacement::Right);
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["network"]["detail_placement"], "right");
        assert_eq!(saved["network"]["other"], "y");
        assert_eq!(saved["console"]["x"], "1");
        assert_eq!(NetworkPanel::new(Some(Preferences::new(path))).placement, DetailPlacement::Right);
    }

    #[test]
    fn spec_0034_ca_05_moving_the_details_keeps_the_open_tab_and_revealed_headers() {
        let mut panel = NetworkPanel { tab: 4, ..NetworkPanel::default() };
        panel.revealed.toggle("0/1", "resp:set-cookie");
        panel.set_placement(DetailPlacement::Right);
        assert_eq!((panel.placement, panel.tab), (DetailPlacement::Right, 4));
        assert!(panel.revealed.is_shown("0/1", "resp:set-cookie"));
    }

    #[test]
    fn spec_0034_ca_06_bottom_panel_leaves_the_table_header_and_a_row() {
        // From the smallest window Flask allows to a tall one.
        for h in [420.0, 600.0, 900.0, 1400.0] {
            assert!(h - detail_max_height(h) >= 32.0 + theme::ROW_HEIGHT, "area {h}");
        }
    }

    #[test]
    fn spec_0034_ca_07_a_failed_write_still_moves_the_details() {
        let prefs = Preferences::new("/dev/null/flask/preferences.json".into());
        let mut panel = NetworkPanel::new(Some(prefs));
        panel.set_placement(DetailPlacement::Right);
        assert_eq!(panel.placement, DetailPlacement::Right);
    }

    #[test]
    fn formats() {
        assert_eq!(format_duration(None), "…");
        assert_eq!(format_duration(Some(12_345)), "12 ms");
        assert_eq!(format_duration(Some(1_500_000)), "1.50 s");
        assert_eq!(format_size(None), "—");
        assert_eq!(format_size(Some(512)), "512 B");
        assert_eq!(format_size(Some(2048)), "2.0 KB");
        assert_eq!(url_tail("http://api.test/v1/x?q=1", 40, true), ("api.test".into(), "/v1/x".into()));
    }

    #[test]
    fn url_column_cuts_from_the_left_to_keep_the_end_of_the_path() {
        let u = "https://api.financee.grunkle.com.br/categories";
        assert_eq!(url_tail(u, 24, true), ("…unkle.com.br".into(), "/categories".into()));
        let u = "https://fpxihazvajjedyjtxhe.supabase.co/rest/v1/use-terms-versions";
        assert_eq!(url_tail(u, 24, true), ("…".into(), "t/v1/use-terms-versions".into()));
        assert_eq!(url_tail(u, 0, true), ("…".into(), String::new()));
    }

    #[test]
    fn spec_0036_ca_07_grouped_url_column_shows_only_the_path() {
        let u = "https://api.exemplo.com/v1/pedidos";
        assert_eq!(url_tail(u, 40, false), (String::new(), "/v1/pedidos".into()));
        assert_eq!(url_tail(u, 40, true), ("api.exemplo.com".into(), "/v1/pedidos".into()));
        assert_eq!(url_tail(u, 6, false), ("…".into(), "didos".into()));
    }

    fn at(uri: &str, start: Micros, code: i64) -> Arc<HttpTransaction> {
        let r = crate::contexts::network::domain::HttpRecord {
            id: format!("{start}"),
            method: "GET".into(),
            uri: uri.into(),
            start_time: start,
            end_time: Some(start + 1),
            status_code: Some(code),
            ..Default::default()
        };
        Arc::new(HttpTransaction::from_record(0, &r, None, true))
    }

    fn headers(lines: &[TableLine]) -> Vec<(Option<&str>, usize)> {
        lines
            .iter()
            .filter_map(|l| match l {
                TableLine::Group { base_url, count, .. } => Some((base_url.as_deref(), *count)),
                TableLine::Transaction(_) => None,
            })
            .collect()
    }

    #[test]
    fn spec_0036_ca_05_groups_hold_only_the_visible_transactions() {
        let capture = [
            at("https://api.exemplo.com/a", 1, 500),
            at("https://cdn.exemplo.com/x.webp", 2, 200),
            at("https://api.exemplo.com/b", 3, 200),
            at("https://api.exemplo.com/c", 4, 404),
        ];
        let filter = NetworkFilter { only_errors: true, ..Default::default() };
        let visible: Vec<_> = capture.iter().filter(|t| filter.matches(t)).cloned().collect();
        let lines = table_lines(&visible, true, &HashSet::new());
        assert_eq!(headers(&lines), [(Some("https://api.exemplo.com"), 2)]);
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn spec_0036_ca_06_a_collapsed_group_hides_its_transactions_and_keeps_counting() {
        let mut visible = vec![at("https://api.exemplo.com/a", 1, 200), at("https://cdn.exemplo.com/x.webp", 2, 200)];
        let collapsed = HashSet::from([Some("https://api.exemplo.com".to_string())]);
        let shown = |lines: &[TableLine]| -> Vec<String> {
            lines
                .iter()
                .filter_map(|l| match l {
                    TableLine::Transaction(t) => Some(t.uri.clone()),
                    TableLine::Group { .. } => None,
                })
                .collect()
        };
        let lines = table_lines(&visible, true, &collapsed);
        assert_eq!(headers(&lines), [(Some("https://api.exemplo.com"), 1), (Some("https://cdn.exemplo.com"), 1)]);
        assert_eq!(shown(&lines), ["https://cdn.exemplo.com/x.webp"]);
        assert!(matches!(lines[0], TableLine::Group { collapsed: true, .. }));

        visible.push(at("https://api.exemplo.com/b", 3, 200));
        let lines = table_lines(&visible, true, &collapsed);
        assert_eq!(headers(&lines)[0], (Some("https://api.exemplo.com"), 2));
        assert_eq!(shown(&lines), ["https://cdn.exemplo.com/x.webp"]);
    }

    #[test]
    fn spec_0036_ungrouped_table_is_the_plain_list() {
        let visible = vec![at("https://b.test/1", 1, 200), at("https://a.test/2", 2, 200)];
        let lines = table_lines(&visible, false, &HashSet::from([Some("https://b.test".to_string())]));
        assert_eq!(lines, visible.into_iter().map(TableLine::Transaction).collect::<Vec<_>>());
    }

    /// Lays out the requests table `width` wide with the app's theme and fonts, puts one group header in it, and
    /// returns the painted shapes with their clip rects, and the row width the header got.
    fn header_shapes(
        width: f32,
        base_url: &str,
        count: usize,
        collapsed: bool,
    ) -> (Vec<egui::epaint::ClippedShape>, f32) {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 200.0));
        let mut row_width = 0.0;
        let mut frame = |ctx: &egui::Context| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let (table, w) = table_layout(ui);
                row_width = w;
                table.body(|mut body| {
                    body.row(theme::ROW_HEIGHT, |mut row| {
                        group_header(&mut row, w, Some(base_url), count, collapsed);
                    });
                });
            });
        };
        // The theme's fonts load on the frame after `apply`.
        let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, &mut frame);
        let out = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, &mut frame);
        (out.shapes, row_width)
    }

    /// Where the painted text `text` lands, whether it was cut with "…", and whether all of it shows.
    fn painted(shapes: &[egui::epaint::ClippedShape], text: &str) -> (egui::Rect, bool, bool) {
        shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    let at = t.galley.rect.translate(t.pos.to_vec2());
                    Some((at, t.galley.elided, c.clip_rect.contains_rect(at)))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{text:?} not painted"))
    }

    const LONG_BASE_URL: &str = "https://fpxihazvajjedyjtxhe.supabase.co";

    #[test]
    fn spec_0038_ca_01_group_header_is_a_surface_band_across_the_table() {
        for width in [240.0, 720.0, 1400.0] {
            let (shapes, row) = header_shapes(width, "https://api.exemplo.com", 2, false);
            let band = shapes
                .iter()
                .find_map(|c| match &c.shape {
                    egui::Shape::Rect(r) if r.fill == theme::SURFACE => Some(r.rect.intersect(c.clip_rect)),
                    _ => None,
                })
                .expect("no surface band");
            assert!(band.left() <= 0.0 && band.right() >= row, "{band:?} shows less than the {row} pt row");
            assert!(band.height() >= theme::ROW_HEIGHT);
        }
    }

    #[test]
    fn spec_0038_ca_02_long_base_url_runs_over_the_empty_columns() {
        let (shapes, row) = header_shapes(720.0, LONG_BASE_URL, 3, false);
        let (url, cut, shown) = painted(&shapes, LONG_BASE_URL);
        let fixed: f32 = METHOD_WIDTH + 64.0 + 140.0 + 80.0 + 80.0 + 72.0;
        let url_column = row - fixed - 6.0 * 8.0;
        assert!(url.width() > url_column, "the base URL fits the URL column; the case proves nothing");
        assert!(!cut && shown);
        let (n, _, n_shown) = painted(&shapes, "3");
        assert!(n_shown && n.left() >= url.right());
    }

    #[test]
    fn spec_0038_ca_03_narrow_table_cuts_the_base_url_and_keeps_the_count() {
        let (shapes, row) = header_shapes(240.0, LONG_BASE_URL, 3, false);
        let (url, cut, shown) = painted(&shapes, LONG_BASE_URL);
        assert!(cut && shown);
        let (n, n_cut, n_shown) = painted(&shapes, "3");
        assert!(!n_cut && n_shown);
        assert!(n.left() >= url.right() && n.right() <= row, "count at {n:?}, URL ends at {}", url.right());
    }

    #[test]
    fn spec_0038_ca_04_server_icon_sits_between_the_arrow_and_the_base_url() {
        for collapsed in [false, true] {
            let (shapes, _) = header_shapes(720.0, "https://api.exemplo.com", 2, collapsed);
            let (url, _, _) = painted(&shapes, "https://api.exemplo.com");
            let icons: Vec<egui::Rect> = shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    // An image is a rect filled with its texture.
                    egui::Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
                        Some(r.rect.intersect(c.clip_rect))
                    }
                    _ => None,
                })
                .filter(|r| r.is_positive())
                .collect();
            let [arrow, server] = icons[..] else { panic!("expected the arrow and the server icon, got {icons:?}") };
            assert!(arrow.right() <= METHOD_WIDTH, "arrow at {arrow:?}");
            assert!(
                server.left() >= METHOD_WIDTH && server.right() <= url.left(),
                "server icon at {server:?}, URL at {url:?}"
            );
        }
    }

    #[test]
    fn spec_0028_ca_04_summary_line() {
        let s = CaptureSummary { elapsed: Some(14_200_000), bytes: 1_677_722, ..Default::default() };
        assert_eq!(summary_line(&s), "Tempo total 14,2 s · 1,6 MB transferidos");
        assert_eq!(summary_line(&CaptureSummary::default()), "Tempo total — · 0 B transferidos");
    }

    #[test]
    fn spec_0028_ca_07_revealed_header_hides_again_on_another_transaction() {
        let mut r = Revealed::default();
        assert!(!r.is_shown("0/1", "req:authorization"));
        r.toggle("0/1", "req:authorization");
        assert!(r.is_shown("0/1", "req:authorization"));
        assert!(!r.is_shown("0/2", "req:authorization"));
        assert!(!r.is_shown("0/1", "req:authorization"));
    }

    #[test]
    fn spec_0027_har_status_texts() {
        assert_eq!(har_status(&HarExport::Running { done: 2, total: 5 }), "Exportando 2 de 5…");
        let done = HarExport::Done { path: "/tmp/a.har".into(), count: 5 };
        assert_eq!(har_status(&done), "HAR gravado em /tmp/a.har");
    }
}
