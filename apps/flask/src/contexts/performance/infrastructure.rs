//! Adaptadores de performance sobre o VM Service (SPEC-0007 e SPEC-0010 seção 7) e o arquivo de exportação.
use super::application::{ExportFile, FlutterEvent, PerformanceGateway, Toggle};
use super::domain::{
    FrameTiming, Micros, Overlay, RebuildLocation, RebuiltWidgets, TimelineTrace, TraceEvent, TracingOption,
};
use crate::contexts::session::public::{StreamEvent, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, SourceLocation};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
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

pub fn tracing_extension_name(o: TracingOption) -> &'static str {
    match o {
        TracingOption::WidgetBuilds => "ext.flutter.profileWidgetBuilds",
        TracingOption::UserWidgetBuilds => "ext.flutter.profileUserWidgetBuilds",
        TracingOption::Layouts => "ext.flutter.profileRenderObjectLayouts",
        TracingOption::Paints => "ext.flutter.profileRenderObjectPaints",
    }
}

pub const TRACK_REBUILDS: &str = "ext.flutter.inspector.trackRebuildDirtyWidgets";

/// `extensionData` of a `Flutter.RebuiltWidgets` event: `events` is a flat `[id, count, …]` list;
/// `newLocations` maps each file to a flat `[id, line, column, …]` list; `locations`, when present,
/// maps each file to `{ids, lines, columns, names}`.
pub fn parse_rebuilt_widgets(data: &Value) -> RebuiltWidgets {
    let flat = |v: &Value| v.as_array().map(|a| a.iter().filter_map(int).collect::<Vec<_>>()).unwrap_or_default();
    let counts = flat(&data["events"])
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|&[id, n]| Some((id, u64::try_from(n).ok()?))) // never a negative count
        .collect();
    let location = |file: &str, id: i64, line: i64, column: i64, name: Option<&str>| {
        Some(RebuildLocation {
            id,
            location: SourceLocation {
                uri: file.to_string(),
                line: u32::try_from(line).ok()?,
                column: u32::try_from(column).ok(),
            },
            widget_name: name.map(str::to_string),
        })
    };
    let mut new_locations = vec![];
    for (file, ids) in data["newLocations"].as_object().into_iter().flatten() {
        for &[id, line, column] in flat(ids).as_chunks::<3>().0 {
            new_locations.extend(location(file, id, line, column, None));
        }
    }
    for (file, l) in data["locations"].as_object().into_iter().flatten() {
        let (ids, lines, columns) = (flat(&l["ids"]), flat(&l["lines"]), flat(&l["columns"]));
        let names = l["names"].as_array();
        for (i, ((&id, &line), &column)) in ids.iter().zip(&lines).zip(&columns).enumerate() {
            let name = names.and_then(|n| n.get(i)).and_then(Value::as_str);
            new_locations.retain(|x: &RebuildLocation| x.id != id);
            new_locations.extend(location(file, id, line, column, name));
        }
    }
    RebuiltWidgets { counts, new_locations }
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
    async fn watch_events(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<FlutterEvent>, String> {
        let channel = self.channel(id)?;
        let mut events = channel.events(); // subscribe before listening: no event is missed
        channel.listen_stream("Extension").await.map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(StreamEvent { stream, event }) if stream == "Extension" => {
                        let data = &event["extensionData"];
                        let e = match event["extensionKind"].as_str() {
                            Some("Flutter.Frame") => parse_frame(data).map(FlutterEvent::Frame),
                            Some("Flutter.RebuiltWidgets") => Some(FlutterEvent::Rebuilds(parse_rebuilt_widgets(data))),
                            _ => None,
                        };
                        if let Some(e) = e
                            && tx.send(e).is_err()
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

    async fn timeline_export(&self, id: &SessionId, origin: Micros, extent: Micros) -> Result<Vec<u8>, String> {
        let r = self.call(id, "getVMTimeline", json!({"timeOriginMicros": origin, "timeExtentMicros": extent})).await?;
        // Only the Chrome trace part: what Perfetto opens (SPEC-0010 section 5).
        serde_json::to_vec(&json!({"traceEvents": r["traceEvents"]})).map_err(|e| e.to_string())
    }

    async fn toggle(
        &self,
        id: &SessionId,
        isolate_id: &str,
        extension: Toggle,
        enabled: Option<bool>,
    ) -> Result<bool, String> {
        let mut params = json!({"isolateId": isolate_id});
        if let Some(on) = enabled {
            params["enabled"] = json!(on.to_string()); // service extension parameters are strings
        }
        let name = match extension {
            Toggle::Overlay(o) => extension_name(o),
            Toggle::Tracing(o) => tracing_extension_name(o),
            Toggle::TrackRebuilds => TRACK_REBUILDS,
        };
        let r = self.call(id, name, params).await?;
        parse_enabled(&r).ok_or_else(|| format!("Resposta inválida de {name}."))
    }
}

/// Writes the whole file or nothing: a sibling temporary file renamed over the target (SPEC-0010 CA-09).
pub struct AtomicFile;

impl ExportFile for AtomicFile {
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        write_atomically(path, |f| f.write_all(bytes)).map_err(|e| e.to_string())
    }
}

pub fn write_atomically(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("caminho sem nome de arquivo"))?;
    let tmp = path.with_file_name(format!(".{}.flask-tmp", name.to_string_lossy()));
    let result = std::fs::File::create(&tmp).and_then(|mut f| {
        write(&mut f)?;
        f.sync_all()
    });
    let result = result.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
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

    #[test]
    fn spec_0010_ca_03_parses_rebuilt_widgets_events_and_new_locations() {
        let r = parse_rebuilt_widgets(&json!({
            "events": [1, 3, 2, 1],
            "newLocations": {"file:///p/lib/a.dart": [1, 10, 4, 2, 20, 8]}
        }));
        assert_eq!(r.counts, [(1, 3), (2, 1)]);
        let l = r.new_locations.iter().find(|l| l.id == 2).unwrap();
        assert_eq!(
            (l.location.uri.as_str(), l.location.line, l.location.column),
            ("file:///p/lib/a.dart", 20, Some(8))
        );
    }

    #[test]
    fn rebuilt_widgets_locations_bring_names() {
        let r = parse_rebuilt_widgets(&json!({
            "events": [5, -1, 7, 2],
            "locations": {"file:///p/lib/b.dart": {"ids": [7], "lines": [3], "columns": [9], "names": ["Counter"]}}
        }));
        assert_eq!(r.counts, [(7, 2)]); // a negative count is dropped
        assert_eq!(r.new_locations[0].widget_name.as_deref(), Some("Counter"));
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("flask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn spec_0010_ca_09_failure_mid_write_keeps_the_previous_file() {
        let dir = temp_dir("export-fail");
        let target = dir.join("trace.json");
        std::fs::write(&target, "old").unwrap();
        let r = write_atomically(&target, |f| {
            f.write_all(b"{\"traceEvents\": [")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "temporary file left behind");
        // A new target that fails is never created.
        let fresh = dir.join("new.json");
        assert!(write_atomically(&fresh, |_| Err(std::io::Error::other("x"))).is_err());
        assert!(!fresh.exists());
        AtomicFile.write(&fresh, b"ok").unwrap();
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "ok");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
