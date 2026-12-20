//! Adaptador de performance de frames sobre o VM Service (SPEC-0007 seção 7).
use super::application::PerformanceGateway;
use super::domain::{FrameTiming, Micros, Overlay, TimelineTrace, TraceEvent};
use crate::contexts::session::public::{StreamEvent, VmChannel, VmChannels};
use crate::shared_kernel::SessionId;
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

pub const TIMELINE_STREAMS: [&str; 3] = ["Dart", "Embedder", "GC"];

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub fn extension_name(o: Overlay) -> &'static str {
    match o {
        Overlay::PerformanceOverlay => "ext.flutter.showPerformanceOverlay",
        Overlay::DebugPaint => "ext.flutter.debugPaint",
        Overlay::RepaintRainbow => "ext.flutter.repaintRainbow",
        Overlay::WidgetBuildCounts => "ext.flutter.profileWidgetBuilds",
    }
}

/// `extensionData` of a `Flutter.Frame` event.
pub fn parse_frame(data: &Value) -> Option<FrameTiming> {
    Some(FrameTiming {
        number: int(&data["number"])?,
        start_time: int(&data["startTime"])?,
        elapsed: int(&data["elapsed"])?,
        build: int(&data["build"])?,
        raster: int(&data["raster"])?,
        vsync_overhead: int(&data["vsyncOverhead"]).unwrap_or(0),
    })
}

/// Complete (`X`) and paired begin/end (`B`/`E`) events of a Chrome trace, with thread names
/// from the `thread_name` metadata, ordered by start.
pub fn parse_trace(r: &Value) -> TimelineTrace {
    let raw = r["traceEvents"].as_array().map(Vec::as_slice).unwrap_or_default();
    let threads: HashMap<i64, &str> = raw
        .iter()
        .filter(|e| e["ph"] == "M" && e["name"] == "thread_name")
        .filter_map(|e| Some((int(&e["tid"])?, e["args"]["name"].as_str()?)))
        .collect();
    let event = |e: &Value, start: Micros, duration: Micros| {
        let tid = int(&e["tid"]).unwrap_or(0);
        TraceEvent {
            name: e["name"].as_str().unwrap_or("").to_string(),
            category: e["cat"].as_str().unwrap_or("").to_string(),
            thread_name: threads.get(&tid).map_or_else(|| format!("Thread {tid}"), |n| n.to_string()),
            start,
            duration,
        }
    };
    let mut open: HashMap<i64, Vec<&Value>> = HashMap::new();
    let mut events = vec![];
    for e in raw {
        let (Some(ph), Some(ts)) = (e["ph"].as_str(), int(&e["ts"])) else { continue };
        match ph {
            "X" => events.push(event(e, ts, int(&e["dur"]).unwrap_or(0))),
            "B" => open.entry(int(&e["tid"]).unwrap_or(0)).or_default().push(e),
            "E" => {
                if let Some(b) = open.get_mut(&int(&e["tid"]).unwrap_or(0)).and_then(Vec::pop) {
                    let start = int(&b["ts"]).unwrap_or(ts);
                    events.push(event(b, start, ts - start));
                }
            }
            _ => {}
        }
    }
    events.sort_by_key(|e| e.start);
    TimelineTrace { events }
}

/// `{"enabled": "true"}` (Flutter answers with a string) or a boolean.
fn parse_enabled(r: &Value) -> Option<bool> {
    match &r["enabled"] {
        Value::Bool(b) => Some(*b),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub struct VmPerformanceGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmPerformanceGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels }
    }

    fn channel(&self, id: &SessionId) -> Result<Arc<dyn VmChannel>, String> {
        self.channels.channel_of(id).ok_or_else(|| "Sessão desconectada.".to_string())
    }

    async fn call(&self, id: &SessionId, method: &str, params: Value) -> Result<Value, String> {
        self.channel(id)?
            .call(method, params.as_object().cloned().unwrap_or_else(Map::new))
            .await
            .map_err(|e| e.to_string())
    }
}

#[async_trait]
impl PerformanceGateway for VmPerformanceGateway {
    async fn watch_frames(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<FrameTiming>, String> {
        let channel = self.channel(id)?;
        let mut events = channel.events(); // subscribe before listening: no event is missed
        channel.listen_stream("Extension").await.map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(StreamEvent { stream, event })
                        if stream == "Extension" && event["extensionKind"] == "Flutter.Frame" =>
                    {
                        if let Some(f) = parse_frame(&event["extensionData"])
                            && tx.send(f).is_err()
                        {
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

    async fn refresh_rate(&self, id: &SessionId) -> Result<f64, String> {
        let views = self.call(id, "_flutter.listViews", json!({})).await?;
        let view_id = views["views"][0]["id"].as_str().ok_or("Nenhuma view do Flutter.")?.to_string();
        let r = self.call(id, "_flutter.getDisplayRefreshRate", json!({"viewId": view_id})).await?;
        r["fps"].as_f64().ok_or_else(|| "Taxa de atualização inválida.".to_string())
    }

    async fn enable_timeline(&self, id: &SessionId) -> Result<(), String> {
        self.call(id, "setVMTimelineFlags", json!({"recordedStreams": TIMELINE_STREAMS})).await.map(|_| ())
    }

    async fn timeline(&self, id: &SessionId, origin: Micros, extent: Micros) -> Result<TimelineTrace, String> {
        let r = self.call(id, "getVMTimeline", json!({"timeOriginMicros": origin, "timeExtentMicros": extent})).await?;
        Ok(parse_trace(&r))
    }

    async fn overlay(
        &self,
        id: &SessionId,
        isolate_id: &str,
        overlay: Overlay,
        enabled: Option<bool>,
    ) -> Result<bool, String> {
        let mut params = json!({"isolateId": isolate_id});
        if let Some(on) = enabled {
            params["enabled"] = json!(on.to_string()); // service extension parameters are strings
        }
        let r = self.call(id, extension_name(overlay), params).await?;
        parse_enabled(&r).ok_or_else(|| "Resposta de overlay inválida.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frame_and_enabled() {
        let f = parse_frame(
            &json!({"number": 3, "startTime": 10, "elapsed": "20", "build": 5, "raster": 6, "vsyncOverhead": 1}),
        )
        .unwrap();
        assert_eq!((f.number, f.elapsed, f.vsync_overhead), (3, 20, 1));
        assert!(parse_frame(&json!({"number": 3})).is_none());
        assert_eq!(parse_enabled(&json!({"enabled": "true"})), Some(true));
        assert_eq!(parse_enabled(&json!({"enabled": false})), Some(false));
    }

    #[test]
    fn parses_complete_and_paired_events_with_thread_names() {
        let t = parse_trace(&json!({"traceEvents": [
            {"ph": "M", "name": "thread_name", "tid": 1, "args": {"name": "1.ui"}},
            {"ph": "B", "name": "Build", "cat": "Dart", "tid": 1, "ts": 100},
            {"ph": "X", "name": "Rasterize", "cat": "Embedder", "tid": 2, "ts": 50, "dur": 300},
            {"ph": "E", "tid": 1, "ts": 1600},
            {"ph": "i", "name": "ignored", "tid": 1, "ts": 10}
        ]}));
        let got: Vec<_> =
            t.events.iter().map(|e| (e.name.as_str(), e.thread_name.as_str(), e.start, e.duration)).collect();
        assert_eq!(got, [("Rasterize", "Thread 2", 50, 300), ("Build", "1.ui", 100, 1500)]);
    }
}
