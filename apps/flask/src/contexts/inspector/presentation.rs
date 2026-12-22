//! Painel do Flutter inspector (SPEC-0009 seção 8), no sistema visual do artefato de referência (ADR-0010):
//! árvore à esquerda, prévia no centro, detalhes à direita.
use super::application::{Fetch, InspectorService, InspectorView};
use super::domain::{WidgetDetails, WidgetLayout, WidgetNode, WidgetPreview, visible_ids};
use crate::shared_kernel::{SessionId, SourceLocation, theme};
use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;

pub const PROFILE_ONLY: &str = "O inspector só funciona em modo debug.";
pub const LOADING: &str = "Lendo a árvore de widgets…";
pub const SHOW_PREVIEW: &str = "Mostrar prévia";
pub const PREVIEW_UNAVAILABLE: &str = "Prévia indisponível para este widget.";
const NO_SELECTION: &str = "Selecione um widget na árvore ou ligue \"Selecionar widget no app\".";
const SIDE_WIDTH: f32 = 320.0;
const TREE_ROW: f32 = 24.0;
const INDENT: f32 = 16.0;

/// `390`, `120,5` or `∞`, with the decimal comma of the reference artifact.
pub fn format_extent(v: f64) -> String {
    if v.is_infinite() {
        "∞".into()
    } else if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}").replace('.', ",")
    }
}

/// `main.dart:12`: the file name and line of a creation location.
pub fn location_label(loc: &SourceLocation) -> String {
    let file = loc.uri.rsplit('/').next().unwrap_or(&loc.uri);
    format!("{file}:{}", loc.line)
}

#[derive(Default)]
pub struct InspectorPanel {
    search: String,
    collapsed: HashSet<String>,
    /// Image cache key of the preview on screen, forgotten when it changes.
    preview_uri: Option<String>,
    session: Option<SessionId>,
}

struct Row<'a> {
    node: &'a WidgetNode,
    depth: usize,
}

impl InspectorPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, svc: &Arc<InspectorService>, id: &SessionId, debug: bool) {
        if self.session.as_ref() != Some(id) {
            (self.session, self.collapsed) = (Some(id.clone()), HashSet::new());
        }
        let view = svc.view(id);
        if !debug {
            theme::empty_card(ui, theme::Icon::Smartphone, PROFILE_ONLY, "Rode o app com flutter run em modo debug.");
            return;
        }
        theme::tool_bar(ui, "inspector_bar", |ui| self.bar(ui, svc, id, &view));
        let Some(root) = view.root.clone() else {
            if let Some(e) = &view.failure {
                failure(ui, svc, id, e);
            } else {
                theme::empty_state(ui, LOADING, "");
            }
            return;
        };
        let selected = view.selected_id.as_deref().and_then(|s| root.find(s));
        egui::SidePanel::left("inspector_tree")
            .exact_width(SIDE_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::BG))
            .show_inside(ui, |ui| self.tree(ui, svc, id, &root, &view));
        egui::SidePanel::right("inspector_details")
            .exact_width(SIDE_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(14)))
            .show_inside(ui, |ui| details(ui, svc, id, selected, &view));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(egui::Margin::same(16)))
            .show_inside(ui, |ui| self.preview(ui, svc, id, selected, &view));
    }

    fn bar(&mut self, ui: &mut egui::Ui, svc: &Arc<InspectorService>, id: &SessionId, view: &InspectorView) {
        ui.allocate_ui(egui::vec2(220.0, theme::ROW_HEIGHT), |ui| {
            if theme::switch(ui, view.select_mode, "Selecionar widget no app") {
                let on = !view.select_mode; // CA-07
                spawn(svc, id, move |s, id| async move { s.set_select_mode(&id, on).await });
            }
        });
        ui.add_space(12.0);
        // SPEC-0033: same switches as the performance screen; Performance applies them.
        ui.allocate_ui(egui::vec2(150.0, theme::ROW_HEIGHT), |ui| {
            ui.add_enabled_ui(view.debug_paint.is_some(), |ui| {
                let on = view.debug_paint == Some(true);
                if theme::switch(ui, on, "Mostrar bordas") {
                    svc.set_debug_paint(id, !on);
                }
            });
        });
        ui.add_space(12.0);
        ui.allocate_ui(egui::vec2(150.0, theme::ROW_HEIGHT), |ui| {
            if theme::switch(ui, view.rebuild_counting, "Contar rebuilds") {
                svc.set_rebuild_counting(id, !view.rebuild_counting);
            }
        });
        ui.add_space(12.0);
        ui.allocate_ui(egui::vec2(160.0, theme::ROW_HEIGHT), |ui| {
            if theme::switch(ui, view.summary_only, "Só meus widgets") {
                let on = !view.summary_only;
                spawn(svc, id, move |s, id| async move { s.set_summary_only(&id, on).await });
            }
        });
        ui.add_space(12.0);
        let refresh = ui.add_enabled(!view.loading, egui::Button::new(egui::RichText::new("Atualizar").size(12.0)));
        if refresh.clicked() {
            spawn(svc, id, |s, id| async move { s.load(&id).await });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::search_field(ui, &mut self.search, "Buscar por tipo ou descrição", 260.0);
            if view.loading {
                ui.spinner();
            }
        });
    }

    fn tree(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<InspectorService>,
        id: &SessionId,
        root: &WidgetNode,
        view: &InspectorView,
    ) {
        egui::TopBottomPanel::top("inspector_tree_head")
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::tag(ui, "Árvore de widgets", theme::TAG_TEXT);
                    ui.label(theme::small(format!("{} widgets", root.count())));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let parents = root.parent_ids();
                        let all_open = parents.iter().all(|p| !self.collapsed.contains(p));
                        let label = if all_open { "Recolher tudo" } else { "Expandir tudo" };
                        if ui.add(egui::Button::new(theme::small(label)).frame(false)).clicked() {
                            self.collapsed = if all_open { parents } else { HashSet::new() };
                        }
                    });
                });
            });
        // CA-12: the filter works on the loaded tree only, ignoring collapsed nodes.
        let query = self.search.trim();
        let filter = (!query.is_empty()).then(|| visible_ids(root, query));
        let mut rows = vec![];
        flatten(root, 0, &self.collapsed, filter.as_ref(), &mut rows);
        if rows.is_empty() {
            theme::empty_state(ui, "Nenhum widget encontrado.", "Mude a busca.");
            return;
        }
        egui::ScrollArea::both().auto_shrink([false; 2]).show_rows(ui, TREE_ROW, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &rows[range] {
                self.tree_row(ui, svc, id, row, view, filter.is_some());
            }
        });
    }

    fn tree_row(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<InspectorService>,
        id: &SessionId,
        row: &Row<'_>,
        view: &InspectorView,
        filtering: bool,
    ) {
        let n = row.node;
        let extra = n.description.strip_prefix(n.widget_runtime_type.as_str()).unwrap_or(&n.description).trim();
        // Deep rows widen the list, so the horizontal scroll reaches their text instead of cutting it.
        let label = format!("{} {extra}", n.widget_runtime_type);
        let text_width = ui.painter().layout_no_wrap(label, egui::FontId::monospace(12.0), theme::TEXT).size().x;
        let indent = 28.0 + row.depth as f32 * INDENT;
        let width = ui.available_width().max(SIDE_WIDTH).max(indent + text_width + 18.0);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(width, TREE_ROW), egui::Sense::click());
        let on = view.selected_id.as_deref() == Some(n.value_id.as_str());
        let fill = if on {
            theme::SELECTED
        } else if r.hovered() {
            theme::SURFACE
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect.shrink2(egui::vec2(6.0, 1.0)), 4.0, fill);
        if r.has_focus() {
            let focus = egui::Stroke::new(1.5_f32, theme::BLUE);
            ui.painter().rect_stroke(rect.shrink2(egui::vec2(6.0, 1.0)), 4.0, focus, egui::StrokeKind::Inside);
        }
        let x = rect.left() + 12.0 + row.depth as f32 * INDENT;
        let chevron = egui::Rect::from_center_size(egui::pos2(x + 6.0, rect.center().y), egui::vec2(16.0, TREE_ROW));
        let open = filtering || !self.collapsed.contains(&n.value_id);
        if n.has_children {
            let icon = if open { theme::Icon::ChevronDown } else { theme::Icon::ChevronRight };
            icon.image(12.0, theme::MUTED)
                .paint_at(ui, egui::Rect::from_center_size(chevron.center(), egui::vec2(12.0, 12.0)));
        }
        // Widgets from the project stand out; SDK and package widgets stay muted.
        let color = if on {
            egui::Color32::WHITE
        } else if n.created_by_local_project {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let mono = egui::FontId::monospace(12.0);
        let end = ui.painter().text(
            egui::pos2(x + 16.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &n.widget_runtime_type,
            mono.clone(),
            color,
        );
        if !extra.is_empty() {
            let pos = egui::pos2(end.right() + 6.0, rect.center().y);
            ui.painter().text(pos, egui::Align2::LEFT_CENTER, extra, mono, theme::MUTED);
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &n.description));
        let toggled = n.has_children && r.clicked() && r.interact_pointer_pos().is_some_and(|p| chevron.contains(p));
        if toggled && !filtering {
            if open {
                self.collapsed.insert(n.value_id.clone());
            } else {
                self.collapsed.remove(&n.value_id);
                if n.children.is_empty() {
                    let value_id = n.value_id.clone();
                    spawn(svc, id, move |s, id| async move { s.expand(&id, &value_id).await });
                }
            }
        } else if r.double_clicked() {
            svc.open_in_editor(id, &n.value_id); // CA-09
        } else if r.clicked() && !on {
            let value_id = n.value_id.clone();
            spawn(svc, id, move |s, id| async move { s.select(&id, &value_id).await });
        }
        if let Some(loc) = &n.creation_location {
            r.on_hover_text(format!("{} · duplo clique abre no VS Code", location_label(loc)));
        }
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        svc: &Arc<InspectorService>,
        id: &SessionId,
        selected: Option<&WidgetNode>,
        view: &InspectorView,
    ) {
        let Some(node) = selected else {
            self.forget_preview(ui, None);
            theme::empty_state(ui, "Nenhum widget selecionado", NO_SELECTION);
            return;
        };
        ui.label(theme::muted(format!("Pré-visualização · {}", node.widget_runtime_type)));
        // The preview may arrive after the details: it fades in (0,14 s, the theme's animation time)
        // instead of popping. Opacity only, so it is safe under reduced motion.
        let fade_id = egui::Id::new(("inspector_preview", view.generation, &node.value_id));
        match &view.preview {
            Some(Fetch::Ready(WidgetPreview(png))) => {
                let uri = format!("bytes://inspector/{}/{}.png", view.generation, node.value_id);
                self.forget_preview(ui, Some(&uri));
                let t = ui.ctx().animate_bool_with_time(fade_id, true, 0.14);
                ui.centered_and_justified(|ui| {
                    ui.multiply_opacity(t);
                    let image = egui::Image::from_bytes(uri, egui::load::Bytes::Shared(png.clone()));
                    ui.add(image.shrink_to_fit()); // never upscaled: a blurry preview misleads
                });
            }
            Some(Fetch::Failed(e)) => {
                ui.ctx().animate_bool_with_time(fade_id, false, 0.14);
                theme::empty_state(ui, PREVIEW_UNAVAILABLE, e);
            }
            // SPEC-0020: the screenshot only on request; it can trip a framework assertion in the app.
            None => {
                self.forget_preview(ui, None);
                ui.ctx().animate_bool_with_time(fade_id, false, 0.14);
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() / 2.0 - 14.0).max(12.0));
                    if theme::icon_button(ui, theme::Icon::Smartphone, SHOW_PREVIEW).clicked() {
                        spawn(svc, id, |s, id| async move { s.show_preview(&id).await });
                    }
                });
            }
            Some(Fetch::Loading) => {
                ui.ctx().animate_bool_with_time(fade_id, false, 0.14);
                ui.centered_and_justified(|ui| ui.spinner());
            }
        }
    }

    fn forget_preview(&mut self, ui: &egui::Ui, keep: Option<&str>) {
        if self.preview_uri.as_deref() != keep {
            if let Some(old) = self.preview_uri.take() {
                ui.ctx().forget_image(&old);
            }
            self.preview_uri = keep.map(str::to_string);
        }
    }
}

fn spawn<F, Fut>(svc: &Arc<InspectorService>, id: &SessionId, f: F)
where
    F: FnOnce(Arc<InspectorService>, SessionId) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::spawn(f(svc.clone(), id.clone()));
}

fn flatten<'a>(
    n: &'a WidgetNode,
    depth: usize,
    collapsed: &HashSet<String>,
    filter: Option<&HashSet<String>>,
    out: &mut Vec<Row<'a>>,
) {
    if filter.is_some_and(|f| !f.contains(&n.value_id)) {
        return;
    }
    out.push(Row { node: n, depth });
    if filter.is_none() && collapsed.contains(&n.value_id) {
        return;
    }
    for c in &n.children {
        flatten(c, depth + 1, collapsed, filter, out);
    }
}

fn failure(ui: &mut egui::Ui, svc: &Arc<InspectorService>, id: &SessionId, e: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 56.0).max(12.0));
        ui.add(theme::Icon::Alert.image(32.0, theme::RED));
        ui.add_space(6.0);
        ui.label(theme::title("Não foi possível ler a árvore de widgets"));
        ui.label(theme::muted(e));
        ui.add_space(8.0);
        if ui.button("Atualizar").clicked() {
            spawn(svc, id, |s, id| async move { s.load(&id).await });
        }
    });
}

fn details(
    ui: &mut egui::Ui,
    svc: &Arc<InspectorService>,
    id: &SessionId,
    node: Option<&WidgetNode>,
    view: &InspectorView,
) {
    let Some(node) = node else {
        theme::empty_state(ui, "Detalhes", "As propriedades e o layout do widget selecionado aparecem aqui.");
        return;
    };
    ui.spacing_mut().item_spacing.y = 10.0;
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::title(&node.widget_runtime_type));
        if let Some(loc) = &node.creation_location {
            theme::tag(ui, location_label(loc), theme::TAG_TEXT);
        }
    });
    if let Some(line) = rebuild_line(node, view) {
        let color = if view.rebuild_counting { theme::TEXT_SOFT } else { theme::MUTED };
        ui.label(theme::small(line).color(color));
    }
    if let Some(loc) = &node.creation_location {
        egui::TopBottomPanel::bottom("inspector_open")
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: 10, ..Default::default() }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                let label = format!("Abrir no VS Code ({})", location_label(loc));
                let b = egui::Button::image_and_text(
                    theme::Icon::OpenExternal.image(14.0, theme::TEXT_SOFT),
                    egui::RichText::new(label).size(12.0),
                );
                if ui.add_sized([ui.available_width(), theme::CONTROL_HEIGHT], b).clicked() {
                    svc.open_in_editor(id, &node.value_id);
                }
            });
    }
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| match &view.details {
        Some(Fetch::Ready(d)) => details_body(ui, d),
        Some(Fetch::Failed(e)) => {
            ui.label(egui::RichText::new(e).color(theme::RED).size(12.0));
        }
        _ => {
            ui.spinner();
        }
    });
}

/// SPEC-0033 line of the details; none for a widget without creation location.
pub fn rebuild_line(node: &WidgetNode, view: &InspectorView) -> Option<String> {
    node.creation_location.as_ref()?;
    Some(match (view.rebuild_counting, view.rebuild_count) {
        (true, n) => format!("rebuilds · {} desde que a contagem foi zerada", n.unwrap_or(0)),
        (false, _) => "ligue Contar rebuilds".into(),
    })
}

fn details_body(ui: &mut egui::Ui, d: &WidgetDetails) {
    if let Some(l) = &d.layout {
        layout_box(ui, l);
    }
    ui.label(theme::title("Propriedades"));
    if d.properties.is_empty() {
        ui.label(theme::muted("Sem propriedades."));
    }
    egui::Grid::new("inspector_props").num_columns(2).spacing([10.0, 6.0]).min_col_width(96.0).show(ui, |ui| {
        for p in &d.properties {
            ui.label(theme::muted(&p.name));
            let color = if p.level == "hidden" || p.level == "fine" { theme::MUTED } else { theme::TEXT };
            ui.add(egui::Label::new(theme::mono(&p.description).color(color)).wrap());
            ui.end_row();
        }
    });
}

/// Size inside the constraint box, as the artifact's layout explorer.
fn layout_box(ui: &mut egui::Ui, l: &WidgetLayout) {
    ui.label(theme::title("Layout"));
    theme::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            if let Some(c) = &l.constraints {
                let w = format!("w {}..{}", format_extent(c.min_width), format_extent(c.max_width));
                let h = format!("h {}..{}", format_extent(c.min_height), format_extent(c.max_height));
                ui.label(egui::RichText::new(format!("{w}   {h}")).monospace().size(11.0).color(theme::BLUE));
            }
            let (rect, _) = ui.allocate_exact_size(egui::vec2(140.0, 72.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 4.0, theme::SELECTED);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} × {}", format_extent(l.width), format_extent(l.height)),
                egui::FontId::monospace(12.0),
                egui::Color32::WHITE,
            );
            if let Some(f) = l.flex_factor {
                let fit = l.flex_fit.as_deref().unwrap_or("");
                ui.label(theme::small(format!("flex {} {fit}", format_extent(f))));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_extents_and_locations() {
        assert_eq!(
            (format_extent(390.0), format_extent(120.5), format_extent(f64::INFINITY)),
            ("390".into(), "120,5".into(), "∞".into())
        );
        let loc = SourceLocation { uri: "file:///p/lib/main.dart".into(), line: 12, column: Some(5) };
        assert_eq!(location_label(&loc), "main.dart:12");
    }

    fn node(location: bool) -> WidgetNode {
        WidgetNode {
            value_id: "a".into(),
            widget_runtime_type: "ProdutoCard".into(),
            description: "ProdutoCard".into(),
            creation_location: location.then(|| SourceLocation {
                uri: "file:///p/lib/produto_card.dart".into(),
                line: 42,
                column: Some(12),
            }),
            created_by_local_project: true,
            has_children: false,
            children: vec![],
        }
    }

    #[test]
    fn spec_0033_ca_04_and_06_rebuild_line_follows_the_counting() {
        let on = InspectorView { rebuild_counting: true, rebuild_count: Some(24), ..Default::default() };
        assert_eq!(rebuild_line(&node(true), &on).as_deref(), Some("rebuilds · 24 desde que a contagem foi zerada"));
        let off = InspectorView { rebuild_count: Some(24), ..Default::default() };
        assert_eq!(rebuild_line(&node(true), &off).as_deref(), Some("ligue Contar rebuilds"));
        assert_eq!(rebuild_line(&node(false), &on), None);
    }

    #[test]
    fn spec_0033_ca_03_expand_all_opens_every_loaded_parent() {
        let mut root = node(false);
        let mut child = node(false);
        child.value_id = "b".into();
        child.children = vec![WidgetNode { value_id: "c".into(), ..node(false) }];
        root.children = vec![child];
        assert_eq!(root.parent_ids(), ["a".to_string(), "b".to_string()].into());
        let t = std::time::Instant::now();
        let big = (0..5_000).fold(node(false), |c, i| WidgetNode {
            value_id: format!("n{i}"),
            children: vec![c],
            ..node(false)
        });
        assert_eq!(big.parent_ids().len(), 5_000);
        assert!(t.elapsed() < std::time::Duration::from_millis(100));
    }
}
