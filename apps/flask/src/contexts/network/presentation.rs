//! Painel do inspetor de network (SPEC-0004 seção 8).
use super::application::{NetworkAvailability, NetworkFilter, NetworkService, NetworkView, StatusClass};
use super::domain::{Headers, HttpBody, HttpTransaction, Micros, TransactionStatus, classify_body, render_body};
use crate::shared_kernel::{SessionId, theme};
use chrono::TimeZone;
use eframe::egui;
use std::sync::Arc;

pub const UNAVAILABLE: &str = "Network indisponível para este app";
pub const EMPTY: &str = "Aguardando requisições HTTP feitas com dart:io.";
pub const NO_MATCH: &str = "Nenhuma requisição corresponde.";
const UNSUPPORTED: &str = "Só aparecem requisições feitas com o HttpClient de dart:io (inclui http e dio). Clientes como cupertino_http e cronet_http, e a plataforma web, não passam por ele.";
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "DELETE", "PATCH"];
const DETAIL_TABS: [&str; 6] = [
    "Geral",
    "Cabeçalhos da requisição",
    "Corpo da requisição",
    "Cabeçalhos da resposta",
    "Corpo da resposta",
    "Fases",
];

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

const SLOW: Micros = 1_000_000;

#[derive(Default)]
pub struct NetworkPanel {
    text: String,
    show_unsupported: bool,
    tab: usize,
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
            ui.add_space(4.0);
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
            .column(Column::exact(80.0))
            .column(Column::exact(80.0))
            .column(Column::exact(72.0))
            .header(32.0, |mut h| {
                for t in ["Método", "URL", "Status", "Tamanho", "Tempo", "Hora"] {
                    h.col(|ui| head(ui, t));
                }
            })
            .body(|body| {
                body.rows(theme::ROW_HEIGHT, rows.len(), |mut row| {
                    let t = &rows[row.index()];
                    row.set_selected(selected == Some(t.key.as_str()));
                    let slow = t.duration().is_some_and(|d| d > SLOW);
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
                    1 => headers(ui, Some(&t.request_headers)),
                    2 => body(ui, t.request_body.as_ref(), Some(&t.request_headers)),
                    3 => headers(ui, t.response_headers.as_ref()),
                    4 => body(ui, t.response_body.as_ref(), t.response_headers.as_ref()),
                    _ => phases(ui, t),
                });
            });
        });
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

fn headers(ui: &mut egui::Ui, h: Option<&Headers>) {
    match h {
        Some(h) if !h.is_empty() => {
            egui::Grid::new("net_headers").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                for (k, v) in h {
                    ui.label(theme::mono(k).color(theme::BLUE));
                    ui.label(theme::mono(v.join(", ")));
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
}
