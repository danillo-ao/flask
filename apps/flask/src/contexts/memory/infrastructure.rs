//! Adaptador do monitor de memória sobre o VM Service (SPEC-0006 seção 7).
use super::application::{HeapUsage, MemoryGateway};
use super::domain::{ClassStats, GcEvent, GcSpace, RETAINING_PATH_LIMIT, RetainingElement, RetainingPath};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, SourceLocation, now_ms};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub fn parse_heap_usage(r: &Value) -> Option<HeapUsage> {
    Some(HeapUsage {
        usage: int(&r["heapUsage"])?,
        capacity: int(&r["heapCapacity"])?,
        external: int(&r["externalUsage"]).unwrap_or(0),
    })
}

pub fn parse_allocation_profile(r: &Value) -> Vec<ClassStats> {
    r["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let class = &m["classRef"];
            Some(ClassStats {
                class_id: class["id"].as_str().unwrap_or("").to_string(),
                class_name: class["name"].as_str()?.to_string(),
                library_uri: class["library"]["uri"].as_str().unwrap_or("").to_string(),
                instances: int(&m["instancesCurrent"]).unwrap_or(0),
                bytes: int(&m["bytesCurrent"]).unwrap_or(0),
            })
        })
        .collect()
}

pub fn parse_gc_event(e: &Value) -> GcEvent {
    let reason = e["reason"].as_str().map(str::to_string);
    let scavenge = e["gcType"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("scavenge"))
        || reason.as_deref().is_some_and(|r| r.contains("new"));
    GcEvent {
        timestamp: int(&e["timestamp"]).unwrap_or_else(now_ms),
        space: if scavenge { GcSpace::New } else { GcSpace::Old },
        reason,
    }
}

/// Each retention call gives up after this long (SPEC-0032 section 7).
const RETENTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// `getRetainingPath` to a [`RetainingPath`]; instance ids are not kept.
pub fn parse_retaining_path(r: &Value) -> RetainingPath {
    let elements: Vec<RetainingElement> = r["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            let class = &e["value"]["class"];
            let field = match &e["parentField"] {
                Value::String(s) => Some(s.clone()),
                f => f["name"].as_str().map(str::to_string), // older VMs send a FieldRef
            };
            let key = &e["parentMapKey"];
            RetainingElement {
                class_name: class["name"].as_str().unwrap_or("?").to_string(),
                library_uri: class["library"]["uri"].as_str().unwrap_or("").to_string(),
                class_id: class["id"].as_str().map(str::to_string),
                parent_field: field,
                parent_list_index: int(&e["parentListIndex"]),
                parent_map_key: key["valueAsString"]
                    .as_str()
                    .or_else(|| key["class"]["name"].as_str())
                    .map(str::to_string),
            }
        })
        .collect();
    let length = int(&r["length"]).and_then(|l| usize::try_from(l).ok()).unwrap_or(elements.len());
    let class_name = elements.first().map(|e| e.class_name.clone()).unwrap_or_default();
    RetainingPath::new(class_name, elements, r["gcRootType"].as_str().unwrap_or("?").to_string(), length)
}

/// A class's `location` from `getObject`; `None` without a line.
pub fn parse_class_location(r: &Value) -> Option<SourceLocation> {
    let l = &r["location"];
    Some(SourceLocation {
        uri: l["script"]["uri"].as_str()?.to_string(),
        line: u32::try_from(int(&l["line"])?).ok()?,
        column: int(&l["column"]).and_then(|c| u32::try_from(c).ok()),
    })
}

pub struct VmMemoryGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmMemoryGateway {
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
            .map_err(|e: VmCallError| e.to_string())
    }
}

#[async_trait]
impl MemoryGateway for VmMemoryGateway {
    async fn heap_usage(&self, id: &SessionId, isolate_id: &str) -> Result<HeapUsage, String> {
        let r = self.call(id, "getMemoryUsage", json!({"isolateId": isolate_id})).await?;
        parse_heap_usage(&r).ok_or_else(|| "Resposta de memória inválida.".to_string())
    }

    async fn rss(&self, id: &SessionId) -> Result<i64, String> {
        let r = self.call(id, "getProcessMemoryUsage", json!({})).await?;
        int(&r["root"]["size"]).ok_or_else(|| "RSS indisponível.".to_string())
    }

    async fn allocation_profile(&self, id: &SessionId, isolate_id: &str, gc: bool) -> Result<Vec<ClassStats>, String> {
        let mut params = json!({"isolateId": isolate_id});
        if gc {
            params["gc"] = json!(true);
        }
        Ok(parse_allocation_profile(&self.call(id, "getAllocationProfile", params).await?))
    }

    async fn sample_instance(
        &self,
        id: &SessionId,
        isolate_id: &str,
        class_id: &str,
    ) -> Result<Option<String>, String> {
        let params = json!({"isolateId": isolate_id, "objectId": class_id, "limit": 1});
        let r = timed(self.call(id, "getInstances", params)).await?;
        if int(&r["totalCount"]).unwrap_or(0) == 0 {
            return Ok(None);
        }
        Ok(r["instances"][0]["id"].as_str().map(str::to_string))
    }

    async fn retaining_path(&self, id: &SessionId, isolate_id: &str, target_id: &str) -> Result<RetainingPath, String> {
        let params = json!({"isolateId": isolate_id, "targetId": target_id, "limit": RETAINING_PATH_LIMIT});
        Ok(parse_retaining_path(&timed(self.call(id, "getRetainingPath", params)).await?))
    }

    async fn class_location(
        &self,
        id: &SessionId,
        isolate_id: &str,
        class_id: &str,
    ) -> Result<Option<SourceLocation>, String> {
        let r = timed(self.call(id, "getObject", json!({"isolateId": isolate_id, "objectId": class_id}))).await?;
        Ok(parse_class_location(&r))
    }

    async fn watch_gc(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<GcEvent>, String> {
        let channel = self.channel(id)?;
        let mut events = channel.events(); // subscribe before listening: no event is missed
        channel.listen_stream("GC").await.map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(StreamEvent { stream, event }) if stream == "GC" => {
                        if tx.send(parse_gc_event(&event)).is_err() {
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

async fn timed(call: impl std::future::Future<Output = Result<Value, String>>) -> Result<Value, String> {
    tokio::time::timeout(RETENTION_TIMEOUT, call).await.unwrap_or_else(|_| Err("Tempo esgotado.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usage_profile_and_gc() {
        let u = parse_heap_usage(&json!({"heapUsage": 10, "heapCapacity": "20", "externalUsage": 3})).unwrap();
        assert_eq!((u.usage, u.capacity, u.external), (10, 20, 3));
        let c = parse_allocation_profile(&json!({"members": [
            {"classRef": {"name": "Foo", "library": {"uri": "package:app/a.dart"}}, "instancesCurrent": 4, "bytesCurrent": 64},
            {"bytesCurrent": 1}]}));
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].class_name.as_str(), c[0].instances, c[0].bytes), ("Foo", 4, 64));
        assert_eq!(parse_gc_event(&json!({"timestamp": 5, "gcType": "Scavenge"})).space, GcSpace::New);
        assert_eq!(parse_gc_event(&json!({"timestamp": 5, "reason": "old space"})).space, GcSpace::Old);
    }

    #[test]
    fn spec_0032_parses_the_retaining_path() {
        let r = json!({"type": "RetainingPath", "length": 30, "gcRootType": "isolate_object_store", "elements": [
            {"value": {"type": "@Instance", "id": "objects/1", "class": {"id": "classes/9", "name": "Uint8List", "library": {"uri": "dart:typed_data"}}}},
            {"value": {"type": "@Instance", "id": "objects/2", "class": {"id": "classes/3", "name": "_Map"}},
             "parentMapKey": {"type": "@Instance", "class": {"name": "String"}, "valueAsString": "key"}},
            {"value": {"type": "@Instance", "id": "objects/3", "class": {"id": "classes/7", "name": "ImageCache"}}, "parentField": "_cache"},
            {"value": {"type": "@Instance", "class": {"name": "_List"}}, "parentListIndex": 2},
            {"value": {"type": "@Instance", "class": {"name": "Old"}}, "parentField": {"type": "@Field", "name": "f"}}]});
        let p = parse_retaining_path(&r);
        assert!(p.truncated);
        assert_eq!((p.class_name.as_str(), p.gc_root_type.as_str()), ("Uint8List", "isolate_object_store"));
        let labels: Vec<_> = p.elements.iter().map(RetainingElement::label).collect();
        assert_eq!(labels, ["Uint8List", "_Map[key]", "ImageCache._cache", "_List[2]", "Old.f"]);
        assert_eq!(p.elements[2].class_id.as_deref(), Some("classes/7"));
        assert_eq!(p.first_retainer(), "ImageCache");
        let loc = parse_class_location(
            &json!({"location": {"script": {"uri": "package:app/a.dart"}, "line": 4, "column": 7}}),
        );
        assert_eq!(loc, Some(SourceLocation { uri: "package:app/a.dart".into(), line: 4, column: Some(7) }));
        assert_eq!(parse_class_location(&json!({"location": {"script": {"uri": "dart:core"}, "tokenPos": 3}})), None);
    }
}
