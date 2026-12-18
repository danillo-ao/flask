//! Painel do inspetor de network (SPEC-0004 seção 8).
use super::application::{NetworkAvailability, NetworkService, StatusClass};
use super::domain::{Headers, HttpBody, HttpTransaction, Micros, TransactionStatus, classify_body, render_body};
use crate::shared_kernel::SessionId;
use eframe::egui;
use std::sync::Arc;

pub const UNAVAILABLE: &str = "Network indisponível para este app";
pub const EMPTY: &str = "Aguardando requisições HTTP feitas com dart:io.";
pub const NO_MATCH: &str = "Nenhuma requisição corresponde.";
const UNSUPPORTED: &str = "Só aparecem requisições feitas com o HttpClient de dart:io (inclui http e dio). Clientes como cupertino_http e cronet_http, e a plataforma web, não passam por ele.";
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "DELETE", "PATCH"];
const ROW_HEIGHT: f32 = 22.0;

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

fn host_path(uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .and_then(|u| Some(format!("{}{}", u.host_str()?, u.path())))
        .unwrap_or_else(|| uri.to_string())
}

fn status_color(t: &HttpTransaction) -> egui::Color32 {
    match StatusClass::of(t) {
        Some(StatusClass::S2xx) => egui::Color32::LIGHT_GREEN,
        Some(StatusClass::S3xx) => egui::Color32::LIGHT_BLUE,
        Some(StatusClass::S4xx) => egui::Color32::YELLOW,
        Some(StatusClass::S5xx | StatusClass::Failed) => egui::Color32::LIGHT_RED,
        None => egui::Color32::GRAY,
    }
}

#[derive(Default)]
pub struct NetworkPanel {
    text: String,
    show_unsupported: bool,
}

impl NetworkPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: Option<&SessionId>) {
        let Some(id) = id else {
            ui.label(EMPTY);
            return;
        };
        let view = svc.view(id);
        if view.availability == NetworkAvailability::Unavailable {
            ui.label(UNAVAILABLE);
            self.unsupported(ui);
            return;
        }
        let mut filter = view.filter.clone();
        ui.horizontal_wrapped(|ui| {
            let label = if view.recording { "Pausar gravação" } else { "Retomar gravação" };
            if ui.button(label).clicked() {
                svc.set_recording(id, !view.recording);
            }
            if ui.button("Limpar").clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.clear(&id).await });
            }
            ui.add(egui::TextEdit::singleline(&mut self.text).hint_text("Filtrar URL").desired_width(160.0));
            filter.text.clone_from(&self.text);
            for m in METHODS {
                let mut on = filter.methods.contains(m);
                if ui.toggle_value(&mut on, m).changed() {
                    if on {
                        filter.methods.insert(m.to_string())
                    } else {
                        filter.methods.remove(m)
                    };
                }
            }
            for c in StatusClass::ALL {
                let mut on = filter.status_classes.contains(&c);
                if ui.toggle_value(&mut on, c.label()).changed() {
                    if on {
                        filter.status_classes.insert(c)
                    } else {
                        filter.status_classes.remove(&c)
                    };
                }
            }
            ui.weak(format!("{} de {}", view.transactions.len(), view.total_count));
        });
        if filter != view.filter {
            svc.set_filter(id, filter);
        }
        ui.separator();
        if let Some(t) = &view.selected {
            egui::SidePanel::right("net_detail")
                .resizable(true)
                .default_width(380.0)
                .show_inside(ui, |ui| self.detail(ui, svc, id, t));
        }
        if view.transactions.is_empty() {
            ui.label(if view.total_count == 0 { EMPTY } else { NO_MATCH });
            self.unsupported(ui);
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(
            ui,
            ROW_HEIGHT,
            view.transactions.len(),
            |ui, range| {
                for t in &view.transactions[range] {
                    ui.horizontal(|ui| {
                        ui.add_sized([56.0, ROW_HEIGHT], egui::Label::new(egui::RichText::new(&t.method).monospace()));
                        ui.add_sized(
                            [56.0, ROW_HEIGHT],
                            egui::Label::new(egui::RichText::new(status_label(t)).color(status_color(t))),
                        );
                        ui.add_sized([72.0, ROW_HEIGHT], egui::Label::new(format_duration(t.duration())));
                        ui.add_sized([72.0, ROW_HEIGHT], egui::Label::new(format_size(t.response_size())));
                        let selected = view.selected.as_ref().is_some_and(|s| s.key == t.key);
                        if ui.selectable_label(selected, host_path(&t.uri)).clicked() {
                            let (svc, id, key) = (svc.clone(), id.clone(), t.key.clone());
                            tokio::spawn(async move { svc.select(&id, Some(key)).await });
                        }
                    });
                }
            },
        );
    }

    fn unsupported(&mut self, ui: &mut egui::Ui) {
        if ui.button("Quais clientes não são suportados?").clicked() {
            self.show_unsupported = !self.show_unsupported;
        }
        if self.show_unsupported {
            ui.label(UNSUPPORTED);
        }
    }

    fn detail(&self, ui: &mut egui::Ui, svc: &Arc<NetworkService>, id: &SessionId, t: &HttpTransaction) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if ui.small_button("Fechar").clicked() {
                let (svc, id) = (svc.clone(), id.clone());
                tokio::spawn(async move { svc.select(&id, None).await });
            }
            egui::CollapsingHeader::new("Geral").default_open(true).show(ui, |ui| {
                ui.label(format!("URL: {}\nMétodo: {}\nStatus: {}", t.uri, t.method, status_label(t)));
                ui.label(format!(
                    "Duração: {}\nTamanho: {}",
                    format_duration(t.duration()),
                    format_size(t.response_size())
                ));
                if let Some(e) = &t.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                }
                if !t.detail_loaded && t.status != TransactionStatus::Pending {
                    ui.weak("Carregando…");
                }
            });
            headers(ui, "Cabeçalhos da requisição", Some(&t.request_headers));
            headers(ui, "Cabeçalhos da resposta", t.response_headers.as_ref());
            body(ui, "Corpo da requisição", t.request_body.as_ref(), Some(&t.request_headers));
            body(ui, "Corpo da resposta", t.response_body.as_ref(), t.response_headers.as_ref());
            egui::CollapsingHeader::new("Fases").show(ui, |ui| {
                if t.events.is_empty() {
                    ui.label("Sem fases registradas.");
                }
                for e in &t.events {
                    ui.label(format!("+{}  {}", format_duration(Some(e.at - t.start_time)), e.name));
                }
            });
        });
    }
}

fn headers(ui: &mut egui::Ui, title: &str, h: Option<&Headers>) {
    egui::CollapsingHeader::new(title).show(ui, |ui| match h {
        Some(h) if !h.is_empty() => {
            for (k, v) in h {
                ui.monospace(format!("{k}: {}", v.join(", ")));
            }
        }
        _ => {
            ui.label("Sem cabeçalhos.");
        }
    });
}

fn body(ui: &mut egui::Ui, title: &str, b: Option<&HttpBody>, h: Option<&Headers>) {
    egui::CollapsingHeader::new(title).show(ui, |ui| {
        let Some(b) = b.filter(|b| b.full_length > 0) else {
            ui.label("Sem corpo.");
            return;
        };
        let kind = classify_body(h);
        match render_body(b, kind) {
            Some(text) => {
                if b.truncated {
                    ui.weak(format!(
                        "Truncado em {} de {}.",
                        format_size(Some(b.bytes.len())),
                        format_size(Some(b.full_length))
                    ));
                }
                ui.monospace(text);
            }
            // shortcut: no image preview (needs egui's image loaders); show the size, add a preview if asked.
            None => {
                ui.label(format!("Binário ({}).", format_size(Some(b.full_length))));
            }
        }
    });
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
