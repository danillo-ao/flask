//! Painel do inspetor de network (SPEC-0004 seção 8).
use super::application::{HarExport, NetworkAvailability, NetworkFilter, NetworkService, NetworkView, StatusClass};
use super::domain::{
    CaptureSummary, Headers, HttpBody, HttpTransaction, Micros, TransactionStatus, classify_body, is_sensitive_header,
    mask_header, render_body, to_curl,
};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;

pub const UNAVAILABLE: &str = "Network indisponível para este app";
pub const EMPTY: &str = "Aguardando requisições HTTP feitas com dart:io.";
pub const NO_MATCH: &str = "Nenhuma requisição corresponde.";
const UNSUPPORTED: &str = "Só aparecem requisições feitas com o HttpClient de dart:io (inclui http e dio). Clientes como cupertino_http e cronet_http, e a plataforma web, não passam por ele.";
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "DELETE", "PATCH"];
const DETAIL_TABS: [&str; 7] = [
    "Geral",
    "Cabeçalhos da requisição",
    "Corpo da requisição",
    "Cabeçalhos da resposta",
    "Corpo da resposta",
    "Fases",
    "cURL",
];
/// "Copiado" stays this long on the cURL button.
const COPIED_FOR: f64 = 2.0;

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

fn host_path(uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .and_then(|u| Some(format!("{}{}", u.host_str()?, u.path())))
        .unwrap_or_else(|| uri.to_string())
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
}

impl NetworkPanel {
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
            egui::TopBottomPanel::bottom("net_detail")
                .resizable(true)
                .default_height(300.0)
                .min_height(160.0)
                .frame(theme::bar(theme::BG, egui::Margin::ZERO))
                .show_inside(ui, |ui| self.detail(ui, svc, id, t));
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
            self.table(ui, svc, id, &view.transactions, view.selected.as_ref().map(|s| s.key.as_str()));
        });
    }

    fn table(
        &self,
        ui: &mut egui::Ui,
        svc: &Arc<NetworkService>,
        id: &SessionId,
        rows: &[Arc<HttpTransaction>],
        selected: Option<&str>,
    ) {
        use egui_extras::{Column, TableBuilder};
        let head = |ui: &mut egui::Ui, h: &str| {
            ui.label(theme::small(h));
        };
        ui.style_mut().interaction.selectable_labels = false; // text selection would swallow the row click
        TableBuilder::new(ui)
            .striped(false)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(64.0))
            .column(Column::remainder().clip(true))
            .column(Column::exact(64.0))
            .column(Column::exact(140.0).clip(true))
            .column(Column::exact(80.0))
            .column(Column::exact(80.0))
            .column(Column::exact(72.0))
            .header(32.0, |mut h| {
                for t in ["Método", "URL", "Status", "Tipo", "Tamanho", "Tempo", "Hora"] {
                    h.col(|ui| head(ui, t));
                }
            })
            .body(|body| {
                body.rows(theme::ROW_HEIGHT, rows.len(), |mut row| {
                    let t = &rows[row.index()];
                    row.set_selected(selected == Some(t.key.as_str()));
                    let slow = t.is_slow();
                    row.col(|ui| {
                        ui.label(theme::mono(&t.method).color(method_color(&t.method)));
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(theme::mono(host_path(&t.uri))).truncate());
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
            ui.horizontal(|ui| {
                if let Some(i) = theme::tabs(ui, &DETAIL_TABS, self.tab) {
                    self.tab = i;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = egui::Button::image(theme::Icon::Close.image(14.0, theme::TEXT_SOFT)).frame(false);
                    if ui.add(close).on_hover_text("Fechar").clicked() {
                        let (svc, id) = (svc.clone(), id.clone());
                        tokio::spawn(async move { svc.select(&id, None).await });
                    }
                });
            });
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
            ui.label(theme::mono(v));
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
            egui::Grid::new("net_headers").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                for (k, v) in h {
                    let value = v.join(", ");
                    ui.label(theme::mono(k).color(theme::BLUE));
                    if is_sensitive_header(k) {
                        let id = format!("{side}:{}", k.to_lowercase());
                        let shown = revealed.is_shown(tx, &id);
                        ui.label(theme::mono(if shown { value } else { mask_header(k, &value) }));
                        // shortcut: text toggle until the Hugeicons "view"/"view-off" icons are added to assets/icons.
                        let label = if shown { "Ocultar" } else { "Mostrar" };
                        if ui.add(egui::Button::new(theme::small(label)).frame(false)).clicked() {
                            revealed.toggle(tx, &id);
                        }
                    } else {
                        ui.label(theme::mono(value));
                        ui.label("");
                    }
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

    #[test]
    fn formats() {
        assert_eq!(format_duration(None), "…");
        assert_eq!(format_duration(Some(12_345)), "12 ms");
        assert_eq!(format_duration(Some(1_500_000)), "1.50 s");
        assert_eq!(format_size(None), "—");
        assert_eq!(format_size(Some(512)), "512 B");
        assert_eq!(format_size(Some(2048)), "2.0 KB");
        assert_eq!(host_path("http://api.test/v1/x?q=1"), "api.test/v1/x");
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
