//! Adaptador do Flutter inspector sobre o VM Service (SPEC-0009 seção 7).
use super::application::InspectorGateway;
use super::domain::{BoxConstraints, ObjectGroup, WidgetLayout, WidgetNode, WidgetPreview, WidgetProperty};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, SourceLocation};
use async_trait::async_trait;
use base64::Engine;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

/// A number the framework may send as JSON number or as text (`"390.0"`, `"Infinity"`).
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(), // Rust parses "Infinity" as f64::INFINITY
        _ => None,
    }
}

/// `{file, line, column}` with a `file:` URI.
pub fn parse_location(v: &Value) -> Option<SourceLocation> {
    Some(SourceLocation {
        uri: v["file"].as_str()?.to_string(),
        line: num(&v["line"])? as u32,
        column: num(&v["column"]).map(|c| c as u32),
    })
}

/// A diagnostics node of the inspector; `None` without a `valueId`.
pub fn parse_node(v: &Value) -> Option<WidgetNode> {
    let description = v["description"].as_str().unwrap_or("").to_string();
    let children: Vec<WidgetNode> = v["children"].as_array().into_iter().flatten().filter_map(parse_node).collect();
    Some(WidgetNode {
        value_id: v["valueId"].as_str()?.to_string(),
        widget_runtime_type: v["widgetRuntimeType"].as_str().map_or_else(|| description.clone(), str::to_string),
        description,
        creation_location: parse_location(&v["creationLocation"]),
        created_by_local_project: v["createdByLocalProject"].as_bool().unwrap_or(false),
        has_children: v["hasChildren"].as_bool().unwrap_or(!children.is_empty()),
        children,
    })
}

pub fn parse_properties(v: &Value) -> Vec<WidgetProperty> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            Some(WidgetProperty {
                name: p["name"].as_str()?.to_string(),
                description: p["description"].as_str().unwrap_or("").to_string(),
                level: p["level"].as_str().unwrap_or("info").to_string(),
            })
        })
        .collect()
}

/// `getLayoutExplorerNode`; `None` when the widget has no size (no render object).
pub fn parse_layout(v: &Value) -> Option<WidgetLayout> {
    let c = &v["constraints"];
    let constraints = || {
        Some(BoxConstraints {
            min_width: num(&c["minWidth"])?,
            max_width: num(&c["maxWidth"])?,
            min_height: num(&c["minHeight"])?,
            max_height: num(&c["maxHeight"])?,
        })
    };
    Some(WidgetLayout {
        width: num(&v["size"]["width"])?,
        height: num(&v["size"]["height"])?,
        constraints: constraints(),
        flex_factor: num(&v["flexFactor"]),
        flex_fit: v["flexFit"].as_str().map(str::to_string),
    })
}

pub struct VmInspectorGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmInspectorGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels }
    }

    fn channel(&self, id: &SessionId) -> Result<Arc<dyn VmChannel>, String> {
        self.channels.channel_of(id).ok_or_else(|| "Sessão desconectada.".to_string())
    }

    /// Calls an extension on the isolate; parameters are strings. Returns the `result` field.
    async fn ext(
        &self,
        id: &SessionId,
        isolate_id: &str,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<Value, VmCallError> {
        let mut p = Map::new();
        p.insert("isolateId".into(), json!(isolate_id));
        for (k, v) in params {
            p.insert((*k).into(), json!(v));
        }
        let channel = self.channels.channel_of(id).ok_or(VmCallError::Closed)?;
        let mut r = channel.call(method, p).await?;
        Ok(r.get_mut("result").map(Value::take).unwrap_or(Value::Null))
    }

    async fn call(
        &self,
        id: &SessionId,
        isolate_id: &str,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<Value, String> {
        self.ext(id, isolate_id, method, params).await.map_err(|e| e.to_string())
    }
}

const INVALID_TREE: &str = "Resposta da árvore de widgets inválida.";

#[async_trait]
impl InspectorGateway for VmInspectorGateway {
    async fn root_tree(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        summary_only: bool,
    ) -> Result<WidgetNode, String> {
        let g = group.0.as_str();
        let summary = if summary_only { "true" } else { "false" };
        let params = [("groupName", g), ("isSummaryTree", summary), ("withPreviews", "false"), ("fullDetails", "true")];
        let r = match self.ext(id, isolate_id, "ext.flutter.inspector.getRootWidgetTree", &params).await {
            Ok(r) => r,
            // CA-02: older frameworks only have the summary and full root extensions.
            Err(VmCallError::Rpc { .. }) => {
                let older = if summary_only {
                    "ext.flutter.inspector.getRootWidgetSummaryTree"
                } else {
                    "ext.flutter.inspector.getRootWidget"
                };
                self.call(id, isolate_id, older, &[("objectGroup", g)]).await?
            }
            Err(e) => return Err(e.to_string()),
        };
        parse_node(&r).ok_or_else(|| INVALID_TREE.to_string())
    }

    async fn children(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Vec<WidgetNode>, String> {
        let params = [("objectGroup", group.0.as_str()), ("arg", value_id), ("subtreeDepth", "2")];
        let r = self.call(id, isolate_id, "ext.flutter.inspector.getDetailsSubtree", &params).await?;
        Ok(parse_node(&r).map(|n| n.children).unwrap_or_default())
    }

    async fn properties(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Vec<WidgetProperty>, String> {
        let params = [("objectGroup", group.0.as_str()), ("arg", value_id)];
        Ok(parse_properties(&self.call(id, isolate_id, "ext.flutter.inspector.getProperties", &params).await?))
    }

    async fn layout(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Option<WidgetLayout>, String> {
        let params = [("groupName", group.0.as_str()), ("id", value_id), ("subtreeDepth", "1")];
        Ok(parse_layout(&self.call(id, isolate_id, "ext.flutter.inspector.getLayoutExplorerNode", &params).await?))
    }

    async fn screenshot(&self, id: &SessionId, isolate_id: &str, value_id: &str) -> Result<WidgetPreview, String> {
        let params = [
            ("id", value_id),
            ("width", "400"),
            ("height", "400"),
            ("margin", "0"),
            ("maxPixelRatio", "2"),
            ("debugPaint", "false"),
        ];
        let r = self.call(id, isolate_id, "ext.flutter.inspector.screenshot", &params).await?;
        let text = r.as_str().ok_or("O framework não devolveu imagem.")?;
        let png = base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| "Prévia inválida.".to_string())?;
        Ok(WidgetPreview(png.into()))
    }

    async fn set_selection(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<(), String> {
        let params = [("objectGroup", group.0.as_str()), ("arg", value_id)];
        self.call(id, isolate_id, "ext.flutter.inspector.setSelectionById", &params).await.map(|_| ())
    }

    async fn selected_widget(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
    ) -> Result<Option<WidgetNode>, String> {
        // No `arg`: the framework casts it to a DiagnosticsNode, and a valueId is an Element,
        // so passing one throws a TypeError in the app (and newer Flutter ignores it anyway).
        let params = [("objectGroup", group.0.as_str())];
        Ok(parse_node(&self.call(id, isolate_id, "ext.flutter.inspector.getSelectedSummaryWidget", &params).await?))
    }

    async fn set_select_mode(&self, id: &SessionId, isolate_id: &str, enabled: bool) -> Result<(), String> {
        let on = if enabled { "true" } else { "false" };
        self.call(id, isolate_id, "ext.flutter.inspector.show", &[("enabled", on)]).await.map(|_| ())
    }

    async fn dispose_group(&self, id: &SessionId, isolate_id: &str, group: &ObjectGroup) -> Result<(), String> {
        let params = [("objectGroup", group.0.as_str())];
        self.call(id, isolate_id, "ext.flutter.inspector.disposeGroup", &params).await.map(|_| ())
    }

    async fn watch_inspect(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<()>, String> {
        let channel = self.channel(id)?;
        let mut events = channel.events(); // subscribe before listening: no event is missed
        channel.listen_stream("Debug").await.map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    // Pauses and the other Debug events belong to the IDE.
                    Ok(StreamEvent { stream, event }) if stream == "Debug" && event["kind"] == "Inspect" => {
                        if tx.send(()).is_err() {
                            return;
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0009_ca_06_infinite_max_height_is_unbounded_not_a_parse_error() {
        let l = parse_layout(&json!({
            "size": {"width": "390.0", "height": "120.5"},
            "constraints": {"type": "BoxConstraints", "minWidth": 0, "maxWidth": 390, "minHeight": 0, "maxHeight": "Infinity"},
            "flexFactor": null
        }))
        .unwrap();
        let c = l.constraints.unwrap();
        assert_eq!((l.width, l.height, c.max_width), (390.0, 120.5, 390.0));
        assert!(c.max_height.is_infinite());
        assert_eq!(l.flex_factor, None);
        assert!(parse_layout(&json!({"size": null})).is_none());
    }

    #[test]
    fn parses_nodes_with_location_and_properties() {
        let n = parse_node(&json!({
            "valueId": "inspector-1", "description": "MaterialApp", "widgetRuntimeType": "MaterialApp",
            "createdByLocalProject": true,
            "creationLocation": {"file": "file:///p/lib/main.dart", "line": 12, "column": 5},
            "children": [{"valueId": "inspector-2", "description": "Text \"hi\"", "widgetRuntimeType": "Text"}, {"description": "no id"}]
        }))
        .unwrap();
        assert_eq!(
            n.creation_location,
            Some(SourceLocation { uri: "file:///p/lib/main.dart".into(), line: 12, column: Some(5) })
        );
        assert!(n.created_by_local_project && n.has_children);
        assert_eq!(n.children.len(), 1);
        assert!(!n.children[0].created_by_local_project);
        let p =
            parse_properties(&json!([{"name": "padding", "description": "EdgeInsets.all(16.0)", "level": "info"}, {}]));
        assert_eq!(
            p,
            [WidgetProperty {
                name: "padding".into(),
                description: "EdgeInsets.all(16.0)".into(),
                level: "info".into()
            }]
        );
    }
}
