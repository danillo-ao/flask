//! Adaptador do monitor de memória sobre o VM Service (SPEC-0006 seção 7).
use super::application::{HeapUsage, MemoryGateway};
use super::domain::{ClassStats, GcEvent, GcSpace};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, now_ms};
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
}
