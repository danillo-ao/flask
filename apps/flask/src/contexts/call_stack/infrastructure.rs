//! Adaptador do call stack sobre o VM Service (SPEC-0017 seção 7): stream `Debug`, `getStack`
//! e `getObject`. Nenhum método da lista proibida da SPEC-0002 é chamado.
use super::application::{CallStackGateway, DebugSignal, ObjectPage, PAGE, StackError};
use super::domain::{CallStack, FrameKind, PauseReason, StackFrameView, Variable, choose_frames};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{IsolateRef, SessionId, SourceLocation};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc};

pub const STACK_LIMIT: u64 = 200;
/// `getStack` on a running isolate (SPEC-0017 section 7).
const ISOLATE_MUST_BE_PAUSED: i64 = 106;

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn message(e: VmCallError) -> String {
    match e {
        VmCallError::Rpc { message, details, .. } => details.unwrap_or(message),
        e => e.to_string(),
    }
}

fn isolate_of(v: &Value) -> Option<IsolateRef> {
    Some(IsolateRef { id: v["id"].as_str()?.to_string(), name: v["name"].as_str().unwrap_or("isolate").to_string() })
}

/// Short text of an `InstanceRef` (or `Sentinel`).
pub fn display_of(r: &Value) -> String {
    let kind = r["kind"].as_str().unwrap_or("");
    let class = r["class"]["name"].as_str().unwrap_or("");
    let text = r["valueAsString"].as_str();
    match kind {
        "Null" => "null".into(),
        "String" => {
            let t = text.unwrap_or_default();
            format!("\"{t}{}\"", if r["valueAsStringIsTruncated"] == true { "…" } else { "" })
        }
        _ if r["type"] == "Sentinel" => text.unwrap_or("<sentinel>").into(),
        _ => match (text, r["length"].as_u64()) {
            (Some(t), _) => t.into(),
            (None, Some(n)) => format!("{class} ({n})"),
            (None, None) => class.to_string(),
        },
    }
}

/// A variable; expandable unless the value is a primitive or a sentinel.
pub fn variable_of(name: impl Into<String>, r: &Value) -> Variable {
    let kind = r["kind"].as_str().unwrap_or("").to_string();
    let primitive = matches!(kind.as_str(), "Null" | "Bool" | "Int" | "Double" | "String");
    let object_id = r["id"].as_str().filter(|_| !primitive && r["type"] != "Sentinel").map(str::to_string);
    Variable { name: name.into(), display: display_of(r), object_id, kind }
}

/// `[line, tokenPos, column, tokenPos, column, …]` rows to line and column.
pub fn position_of(token_pos_table: &Value, token_pos: i64) -> Option<(u32, u32)> {
    token_pos_table.as_array()?.iter().find_map(|row| {
        let row = row.as_array()?;
        let line = row.first()?.as_u64()?;
        row[1..]
            .chunks(2)
            .find(|c| c[0].as_i64() == Some(token_pos))
            .map(|c| (line as u32, c.get(1).and_then(Value::as_u64).unwrap_or(1) as u32))
    })
}

/// Frames of one `getStack` answer; `lines` resolves `(scriptId, tokenPos)` when `line` is missing.
pub fn frames_of(
    frames: &Value,
    app_prefix: &str,
    mut lines: impl FnMut(&str, i64) -> Option<(u32, u32)>,
) -> Vec<StackFrameView> {
    let Some(frames) = frames.as_array() else { return vec![] };
    frames
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let kind = FrameKind::from_vm(f["kind"].as_str().unwrap_or(""));
            let name = f["code"]["name"].as_str().or(f["function"]["name"].as_str()).unwrap_or("<anônima>");
            let loc = &f["location"];
            let uri = loc["script"]["uri"].as_str().unwrap_or("");
            let position = match (loc["line"].as_u64(), loc["column"].as_u64()) {
                (Some(l), c) => Some((l as u32, c.unwrap_or(1) as u32)),
                (None, _) => loc["script"]["id"].as_str().zip(loc["tokenPos"].as_i64()).and_then(|(s, t)| lines(s, t)),
            };
            let location = position.filter(|_| !uri.is_empty()).map(|(line, column)| SourceLocation {
                uri: uri.to_string(),
                line,
                column: Some(column),
            });
            let vars = f["vars"].as_array().map(Vec::as_slice).unwrap_or_default();
            StackFrameView {
                index,
                kind,
                function_name: name.to_string(),
                local: !app_prefix.is_empty() && uri.starts_with(app_prefix),
                location,
                variables: vars.iter().map(|v| variable_of(v["name"].as_str().unwrap_or("?"), &v["value"])).collect(),
            }
        })
        .collect()
}

/// Fields, elements or associations of a `getObject` answer.
pub fn page_of(o: &Value, offset: usize) -> ObjectPage {
    let total = o["length"].as_u64().map(|n| n as usize);
    let children = if let Some(elements) = o["elements"].as_array() {
        elements.iter().enumerate().map(|(i, e)| variable_of(format!("[{}]", offset + i), e)).collect()
    } else if let Some(assoc) = o["associations"].as_array() {
        assoc.iter().map(|a| variable_of(display_of(&a["key"]), &a["value"])).collect()
    } else {
        let fields = o["fields"].as_array().map(Vec::as_slice).unwrap_or_default();
        fields
            .iter()
            .map(|f| {
                let name =
                    f["decl"]["name"].as_str().map(str::to_string).or_else(|| f["name"].as_str().map(str::to_string));
                let name = name.or_else(|| f["name"].as_i64().map(|i| format!("${i}"))).unwrap_or_default();
                variable_of(name, &f["value"])
            })
            .collect()
    };
    ObjectPage { children, total }
}

/// The `package:<name>/` (or `file:`) prefix of the app's own code, from the root library.
pub fn app_prefix(root_lib_uri: &str) -> String {
    match root_lib_uri.strip_prefix("package:").and_then(|r| r.split_once('/')) {
        Some((package, _)) => format!("package:{package}/"),
        None if root_lib_uri.starts_with("file:") => "file:".into(),
        None => String::new(),
    }
}

pub struct VmCallStackGateway {
    channels: Arc<dyn VmChannels>,
    /// Token position tables and app prefixes, by isolate and script (CA-06).
    cache: Mutex<HashMap<(String, String), Value>>,
}

impl VmCallStackGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels, cache: Mutex::default() }
    }

    fn channel(&self, id: &SessionId) -> Result<Arc<dyn VmChannel>, String> {
        self.channels.channel_of(id).ok_or_else(|| "Sessão desconectada.".to_string())
    }

    async fn cached(&self, channel: &dyn VmChannel, isolate_id: &str, key: &str, method: &str, params: Value) -> Value {
        let k = (isolate_id.to_string(), key.to_string());
        if let Some(v) = self.cache.lock().expect("cache poisoned").get(&k) {
            return v.clone();
        }
        let Ok(v) = channel.call(method, obj(params)).await else { return Value::Null }; // retried next time
        self.cache.lock().expect("cache poisoned").insert(k, v.clone());
        v
    }
}

async fn watch_session(channel: Arc<dyn VmChannel>, tx: mpsc::UnboundedSender<DebugSignal>) {
    let mut events = channel.events(); // subscribe before listening: no event is missed
    let _ = channel.listen_stream("Debug").await;
    // CA-08: isolates already paused when the session connects.
    if let Ok(vm) = channel.call("getVM", Map::new()).await {
        for iso in vm["isolates"].as_array().into_iter().flatten().filter_map(isolate_of) {
            let Ok(full) = channel.call("getIsolate", obj(json!({"isolateId": iso.id}))).await else { continue };
            if let Some(signal) = signal_of(&full["pauseEvent"], Some(iso)) {
                let _ = tx.send(signal);
            }
        }
    }
    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(StreamEvent { stream, event }) if stream == "Debug" => {
                    if let Some(signal) = signal_of(&event, None) && tx.send(signal).is_err() {
                        return;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            },
            () = tx.closed() => return,
        }
    }
}

/// A `Debug` event or `pauseEvent` as a pause or a resume.
pub fn signal_of(event: &Value, isolate: Option<IsolateRef>) -> Option<DebugSignal> {
    let kind = event["kind"].as_str()?;
    let isolate = isolate.or_else(|| isolate_of(&event["isolate"]))?;
    if kind == "Resume" {
        return Some(DebugSignal::Resumed { isolate_id: isolate.id });
    }
    let reason = PauseReason::from_event_kind(kind)?;
    let exception = event.get("exception").filter(|e| e.is_object()).map(|e| variable_of("exceção", e));
    Some(DebugSignal::Paused { isolate, reason, exception })
}

#[async_trait]
impl CallStackGateway for VmCallStackGateway {
    fn watch(&self, id: &SessionId) -> mpsc::UnboundedReceiver<DebugSignal> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(channel) = self.channel(id) {
            tokio::spawn(watch_session(channel, tx));
        }
        rx
    }

    async fn stack(&self, id: &SessionId, isolate_id: &str) -> Result<CallStack, StackError> {
        let channel = self.channel(id).map_err(StackError::Failed)?;
        let r = channel.call("getStack", obj(json!({"isolateId": isolate_id, "limit": STACK_LIMIT}))).await;
        let stack = match r {
            Ok(s) => s,
            Err(VmCallError::Rpc { code: ISOLATE_MUST_BE_PAUSED, .. }) => return Err(StackError::NotPaused),
            Err(e) => return Err(StackError::Failed(message(e))),
        };
        let isolate =
            self.cached(channel.as_ref(), isolate_id, "", "getIsolate", json!({"isolateId": isolate_id})).await;
        let prefix = app_prefix(isolate["rootLib"]["uri"].as_str().unwrap_or(""));
        // Scripts whose lines are missing, fetched once each before resolving.
        let mut scripts: Vec<String> = [&stack["frames"], &stack["asyncCausalFrames"]]
            .into_iter()
            .filter_map(Value::as_array)
            .flatten()
            .filter(|f| f["location"]["line"].is_null())
            .filter_map(|f| f["location"]["script"]["id"].as_str().map(str::to_string))
            .collect();
        scripts.sort();
        scripts.dedup();
        let mut tables = HashMap::new();
        for script in scripts {
            let params = json!({"isolateId": isolate_id, "objectId": script});
            let s = self.cached(channel.as_ref(), isolate_id, &script, "getObject", params).await;
            tables.insert(script, s["tokenPosTable"].clone());
        }
        let mut lines = |script: &str, pos: i64| tables.get(script).and_then(|t| position_of(t, pos));
        let frames = frames_of(&stack["frames"], &prefix, &mut lines);
        let causal =
            stack["asyncCausalFrames"].is_array().then(|| frames_of(&stack["asyncCausalFrames"], &prefix, &mut lines));
        Ok(CallStack { frames: choose_frames(frames, causal), truncated: stack["truncated"] == true })
    }

    async fn expand(
        &self,
        id: &SessionId,
        isolate_id: &str,
        object_id: &str,
        offset: usize,
    ) -> Result<ObjectPage, String> {
        let channel = self.channel(id)?;
        let params = json!({"isolateId": isolate_id, "objectId": object_id, "offset": offset, "count": PAGE});
        let o = channel.call("getObject", obj(params)).await.map_err(message)?;
        if o["type"] == "Sentinel" || o["type"] == "@Error" {
            return Err(o["valueAsString"].as_str().or(o["message"].as_str()).unwrap_or("Objeto expirado").to_string());
        }
        Ok(page_of(&o, offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0017_ca_03_suspension_marker_becomes_a_frame_view() {
        let frames = json!([
            {"kind": "AsyncCausal", "code": {"name": "load"}, "location": {"script": {"uri": "package:sample_app/main.dart", "id": "s1"}, "line": 42, "column": 7}},
            {"kind": "AsyncSuspensionMarker"},
            {"kind": "AsyncCausal", "function": {"name": "main"}, "location": {"script": {"uri": "dart:async", "id": "s2"}, "line": 3}}
        ]);
        let v = frames_of(&frames, "package:sample_app/", |_, _| None);
        assert_eq!(v[1].kind, FrameKind::AsyncSuspensionMarker);
        assert_eq!((v[0].local, v[2].local), (true, false));
        assert_eq!(
            v[0].location,
            Some(SourceLocation { uri: "package:sample_app/main.dart".into(), line: 42, column: Some(7) })
        );
    }

    #[test]
    fn spec_0017_ca_06_line_from_token_pos_table() {
        let table = json!([[10, 100, 3, 120, 9], [11, 140, 5]]);
        assert_eq!(position_of(&table, 120), Some((10, 9)));
        assert_eq!(position_of(&table, 140), Some((11, 5)));
        assert_eq!(position_of(&table, 999), None);
    }

    #[test]
    fn values_and_pages() {
        assert_eq!(display_of(&json!({"kind": "String", "valueAsString": "oi"})), "\"oi\"");
        assert_eq!(
            display_of(&json!({"kind": "List", "class": {"name": "_GrowableList"}, "length": 250})),
            "_GrowableList (250)"
        );
        let list = json!({"kind": "List", "length": 250, "elements": [{"kind": "Int", "valueAsString": "1"}]});
        let page = page_of(&list, 100);
        assert_eq!((page.children[0].name.as_str(), page.total), ("[100]", Some(250)));
        let inst = json!({"fields": [{"decl": {"name": "count"}, "value": {"kind": "Int", "valueAsString": "3"}}]});
        assert_eq!(page_of(&inst, 0).children[0].display, "3");
        assert_eq!(app_prefix("package:sample_app/main.dart"), "package:sample_app/");
    }
}
