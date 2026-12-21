//! Adaptador da auditoria de acessibilidade sobre o VM Service (SPEC-0012 seção 7).
use super::application::AccessibilityGateway;
use crate::contexts::session::public::{VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::SessionId;
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub const SEMANTICS_LIBRARY: &str = "package:flutter/src/semantics/binding.dart";
pub const ENSURE_SEMANTICS: &str = "SemanticsBinding.instance.ensureSemantics()";
pub const DUMP_EXTENSION: &str = "ext.flutter.debugDumpSemanticsTreeInTraversalOrder";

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

pub struct VmAccessibilityGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmAccessibilityGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels }
    }

    async fn call(&self, id: &SessionId, method: &str, params: Value) -> Result<Value, String> {
        let channel: Arc<dyn VmChannel> = self.channels.channel_of(id).ok_or("Sessão desconectada.")?;
        channel.call(method, obj(params)).await.map_err(message)
    }
}

#[async_trait]
impl AccessibilityGateway for VmAccessibilityGateway {
    async fn operating_system(&self, id: &SessionId) -> Result<String, String> {
        let vm = self.call(id, "getVM", json!({})).await?;
        Ok(vm["operatingSystem"].as_str().unwrap_or("").to_string())
    }

    async fn ensure_semantics(&self, id: &SessionId, isolate_id: &str) -> Result<String, String> {
        let isolate = self.call(id, "getIsolate", json!({"isolateId": isolate_id})).await?;
        let library = isolate["libraries"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|l| l["uri"] == SEMANTICS_LIBRARY)
            .and_then(|l| l["id"].as_str())
            .ok_or("Biblioteca de semântica do Flutter não encontrada.")?
            .to_string();
        let params = json!({"isolateId": isolate_id, "targetId": library, "expression": ENSURE_SEMANTICS,
            "disableBreakpoints": true});
        let r = self.call(id, "evaluate", params).await?;
        if r["type"] == "@Error" || r["type"] == "Sentinel" {
            return Err(r["message"]
                .as_str()
                .or(r["valueAsString"].as_str())
                .unwrap_or("Erro ao ligar a semântica.")
                .into());
        }
        r["id"].as_str().map(str::to_string).ok_or_else(|| "Resposta de evaluate sem id.".into())
    }

    async fn dispose_semantics(&self, id: &SessionId, isolate_id: &str, handle: &str) -> Result<(), String> {
        let params = json!({"isolateId": isolate_id, "targetId": handle, "selector": "dispose", "argumentIds": [],
            "disableBreakpoints": true});
        self.call(id, "invoke", params).await.map(|_| ())
    }

    async fn dump_semantics(&self, id: &SessionId, isolate_id: &str) -> Result<String, String> {
        let r = self.call(id, DUMP_EXTENSION, json!({"isolateId": isolate_id})).await?;
        Ok(r["data"].as_str().unwrap_or("").to_string())
    }
}
