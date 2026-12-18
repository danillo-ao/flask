//! Adaptador do CPU profiler sobre o VM Service (SPEC-0005 seção 7).
use super::application::CpuGateway;
use super::domain::{CpuProfile, CpuSample, Micros, ProfileFunction, SamplingPeriod};
use crate::contexts::session::public::{VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, SourceLocation};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::sync::Arc;

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Converts a VM `CpuSamples` answer into the domain profile. Stacks keep the
/// VM order (top frame first); indices outside `functions` are dropped.
pub fn parse_cpu_samples(r: &Value) -> CpuProfile {
    let functions: Vec<ProfileFunction> = r["functions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            let func = &f["function"];
            let loc = &func["location"];
            ProfileFunction {
                name: func["name"].as_str().unwrap_or("?").to_string(),
                kind: func["_kind"].as_str().or_else(|| func["kind"].as_str()).unwrap_or("").to_string(),
                resolved_url: f["resolvedUrl"].as_str().unwrap_or("").to_string(),
                // `line` is only present when the VM resolved the token position.
                location: loc["script"]["uri"].as_str().zip(int(&loc["line"])).and_then(|(uri, line)| {
                    Some(SourceLocation {
                        uri: uri.to_string(),
                        line: u32::try_from(line).ok()?,
                        column: int(&loc["column"]).and_then(|c| u32::try_from(c).ok()),
                    })
                }),
            }
        })
        .collect();
    let samples = r["samples"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| CpuSample {
            timestamp: int(&s["timestamp"]).unwrap_or(0),
            stack: s["stack"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| i.as_u64().map(|i| i as usize).filter(|i| *i < functions.len()))
                .collect(),
        })
        .collect();
    CpuProfile {
        functions,
        samples,
        sample_period: int(&r["samplePeriod"]).unwrap_or(0),
        time_origin: int(&r["timeOriginMicros"]).unwrap_or(0),
        time_extent: int(&r["timeExtentMicros"]).unwrap_or(0),
    }
}

pub struct VmCpuGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmCpuGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels }
    }

    async fn call(&self, id: &SessionId, method: &str, params: Value) -> Result<Value, String> {
        let channel: Arc<dyn VmChannel> = self.channels.channel_of(id).ok_or("Sessão desconectada.")?;
        channel
            .call(method, params.as_object().cloned().unwrap_or_else(Map::new))
            .await
            .map_err(|e: VmCallError| e.to_string())
    }
}

#[async_trait]
impl CpuGateway for VmCpuGateway {
    async fn profiler_enabled(&self, id: &SessionId) -> Result<bool, String> {
        let r = self.call(id, "getFlagList", json!({})).await?;
        Ok(r["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|f| f["name"] == "profiler")
            .is_some_and(|f| f["valueAsString"] == "true"))
    }

    // VM parameters are always strings.
    async fn enable_profiler(&self, id: &SessionId) -> Result<(), String> {
        self.call(id, "setFlag", json!({"name": "profiler", "value": "true"})).await.map(drop)
    }

    async fn start(&self, id: &SessionId, isolate_id: &str, period: SamplingPeriod) -> Result<Micros, String> {
        self.call(id, "setFlag", json!({"name": "profile_period", "value": period.micros().to_string()})).await?;
        self.call(id, "clearCpuSamples", json!({"isolateId": isolate_id})).await?;
        self.now(id).await
    }

    async fn now(&self, id: &SessionId) -> Result<Micros, String> {
        let r = self.call(id, "getVMTimelineMicros", json!({})).await?;
        int(&r["timestamp"]).ok_or_else(|| "Relógio da VM indisponível.".to_string())
    }

    async fn fetch_samples(
        &self,
        id: &SessionId,
        isolate_id: &str,
        origin: Micros,
        extent: Micros,
    ) -> Result<CpuProfile, String> {
        let r = self
            .call(
                id,
                "getCpuSamples",
                json!({"isolateId": isolate_id, "timeOriginMicros": origin, "timeExtentMicros": extent}),
            )
            .await?;
        Ok(parse_cpu_samples(&r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_functions_locations_and_stacks() {
        let p = parse_cpu_samples(&json!({
            "samplePeriod": 250, "timeOriginMicros": 10, "timeExtentMicros": 90,
            "functions": [
                {"resolvedUrl": "package:app/a.dart", "function": {"name": "heavy", "_kind": "RegularFunction",
                    "location": {"script": {"uri": "package:app/a.dart"}, "line": 12, "column": 3}}},
                {"resolvedUrl": "dart:core", "function": {"name": "main", "location": {"script": {"uri": "x"}}}}
            ],
            "samples": [{"timestamp": "20", "stack": [0, 1, 9]}]
        }));
        assert_eq!((p.sample_period, p.time_origin, p.time_extent), (250, 10, 90));
        assert_eq!(
            p.functions[0].location,
            Some(SourceLocation { uri: "package:app/a.dart".into(), line: 12, column: Some(3) })
        );
        assert!(p.functions[1].location.is_none()); // no line: nothing to open
        assert_eq!(p.samples[0].stack, [0, 1]);
        assert_eq!(p.samples[0].timestamp, 20);
    }
}
