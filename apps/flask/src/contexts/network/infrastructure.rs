//! Adaptador do inspetor de network sobre `ext.dart.io.*` (SPEC-0004 seção 7).
use super::application::{HttpProfileUpdate, NetworkGateway};
use super::domain::{Headers, HttpEventMark, HttpRecord, Micros};
use crate::contexts::session::public::{VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::SessionId;
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::sync::Arc;

const ENABLE: &str = "ext.dart.io.httpEnableTimelineLogging";
const GET_PROFILE: &str = "ext.dart.io.getHttpProfile";
const GET_REQUEST: &str = "ext.dart.io.getHttpProfileRequest";
const CLEAR: &str = "ext.dart.io.clearHttpProfile";

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn headers(v: &Value) -> Option<Headers> {
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    Some(
        v.as_object()?
            .iter()
            .map(|(k, v)| (k.clone(), v.as_array().map_or_else(|| vec![text(v)], |a| a.iter().map(text).collect())))
            .collect(),
    )
}

fn bytes(v: &Value) -> Option<Vec<u8>> {
    Some(v.as_array()?.iter().filter_map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok())).collect())
}

/// Converts one `HttpProfileRequest` JSON (summary or detail) of `dart:io`
/// into the domain record.
pub fn parse_http_record(json: &Value) -> HttpRecord {
    let (request, response) = (&json["request"], &json["response"]);
    let text = |v: &Value| (!v.is_null()).then(|| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    let error = text(&request["error"]).or_else(|| text(&response["error"])).or_else(|| text(&json["error"]));
    // In dart:io the top-level `endTime` only marks the request as sent; the transaction ends with
    // the response, or there when the request failed before any response.
    let end_time = int(&response["endTime"]).or_else(|| int(&json["endTime"]).filter(|_| error.is_some()));
    HttpRecord {
        id: json["id"].as_str().map_or_else(|| json["id"].to_string(), str::to_string),
        method: json["method"].as_str().unwrap_or("").to_string(),
        uri: json["uri"].as_str().unwrap_or("").to_string(),
        start_time: int(&json["startTime"]).unwrap_or(0),
        end_time,
        status_code: int(&response["statusCode"]),
        request_headers: headers(&request["headers"]),
        response_headers: headers(&response["headers"]),
        request_body: bytes(&json["requestBody"]),
        response_body: bytes(&json["responseBody"]),
        error,
        events: json["events"].as_array().map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some(HttpEventMark {
                        name: e["event"].as_str().unwrap_or("").to_string(),
                        at: int(&e["timestamp"])?,
                    })
                })
                .collect()
        }),
        content_length: int(&response["contentLength"]),
    }
}

pub struct VmNetworkGateway {
    channels: Arc<dyn VmChannels>,
}

impl VmNetworkGateway {
    pub fn new(channels: Arc<dyn VmChannels>) -> Self {
        Self { channels }
    }

    fn channel(&self, id: &SessionId) -> Result<Arc<dyn VmChannel>, String> {
        self.channels.channel_of(id).ok_or_else(|| "Sessão desconectada.".to_string())
    }

    async fn call(&self, id: &SessionId, method: &str, params: Value) -> Result<Value, VmCallError> {
        let channel = self.channel(id).map_err(|_| VmCallError::Closed)?;
        channel.call(method, params.as_object().cloned().unwrap_or_else(Map::new)).await
    }
}

#[async_trait]
impl NetworkGateway for VmNetworkGateway {
    async fn is_available(&self, id: &SessionId, isolate_id: &str) -> Result<bool, String> {
        let iso = self.call(id, "getIsolate", json!({"isolateId": isolate_id})).await.map_err(|e| e.to_string())?;
        Ok(iso["extensionRPCs"].as_array().is_some_and(|a| a.iter().any(|v| v == GET_PROFILE)))
    }

    // Extension parameters are always strings.
    async fn enable_profiling(&self, id: &SessionId, isolate_id: &str) -> Result<(), String> {
        self.call(id, ENABLE, json!({"isolateId": isolate_id, "enabled": "true"}))
            .await
            .map(drop)
            .map_err(|e| e.to_string())
    }

    async fn fetch_updates(
        &self,
        id: &SessionId,
        isolate_id: &str,
        since: Micros,
    ) -> Result<HttpProfileUpdate, String> {
        let r = self
            .call(id, GET_PROFILE, json!({"isolateId": isolate_id, "updatedSince": since.to_string()}))
            .await
            .map_err(|e| e.to_string())?;
        Ok(HttpProfileUpdate {
            records: r["requests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|q| q.is_object())
                .map(parse_http_record)
                .collect(),
            timestamp: int(&r["timestamp"]).unwrap_or(since),
        })
    }

    async fn fetch_detail(
        &self,
        id: &SessionId,
        isolate_id: &str,
        http_id: &str,
    ) -> Result<Option<HttpRecord>, String> {
        match self.call(id, GET_REQUEST, json!({"isolateId": isolate_id, "id": http_id})).await {
            Ok(r) if r["type"] == "Error" => Ok(None),
            Ok(r) => Ok(Some(parse_http_record(&r))),
            Err(VmCallError::Rpc { .. }) => Ok(None), // the app dropped it
            Err(e) => Err(e.to_string()),
        }
    }

    async fn clear_profile(&self, id: &SessionId, isolate_id: &str) -> Result<(), String> {
        self.call(id, CLEAR, json!({"isolateId": isolate_id})).await.map(drop).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::{HttpTransaction, TransactionStatus};
    use super::*;

    #[test]
    fn parses_summary_and_detail_shapes() {
        let r = parse_http_record(&json!({
            "id": 7, "method": "GET", "uri": "http://h/p", "startTime": "100", "endTime": 120,
            "request": {"headers": {"accept": ["*/*"]}},
            "response": {"startTime": 200, "endTime": 250, "statusCode": 200, "contentLength": 3,
                "headers": {"content-type": "text/plain"}},
            "responseBody": [104, 105], "events": [{"event": "Connection established", "timestamp": 120}, {"event": "bad"}]
        }));
        assert_eq!((r.id.as_str(), r.start_time, r.end_time, r.status_code), ("7", 100, Some(250), Some(200)));
        assert_eq!(r.response_body.as_deref(), Some(b"hi".as_slice()));
        assert_eq!(r.events.as_ref().map(Vec::len), Some(1));
        assert_eq!(r.response_headers.unwrap()[0].1, ["text/plain"]);
        assert!(r.request_body.is_none() && r.error.is_none());
    }

    #[test]
    fn spec_0004_ca_05_a_sent_request_stays_pending_until_its_response_ends() {
        let sent = json!({"id": "1", "method": "GET", "uri": "http://h/p", "startTime": 100, "endTime": 110,
            "request": {"headers": {}}});
        let t0 = HttpTransaction::from_record(0, &parse_http_record(&sent), None, false);
        assert_eq!(t0.status, TransactionStatus::Pending);
        let mut headers_in = sent.clone();
        headers_in["response"] = json!({"startTime": 400, "statusCode": 200});
        let t1 = HttpTransaction::from_record(0, &parse_http_record(&headers_in), Some(&t0), false);
        assert_eq!(t1.status, TransactionStatus::Pending);
        let mut done = headers_in.clone();
        done["response"]["endTime"] = json!(1_300);
        let t2 = HttpTransaction::from_record(0, &parse_http_record(&done), Some(&t1), false);
        assert_eq!((t2.status, t2.status_code, t2.duration()), (TransactionStatus::Completed, Some(200), Some(1_200)));
    }

    #[test]
    fn spec_0004_ca_04_request_and_response_errors_fail_the_transaction() {
        let request_failed =
            json!({"id": "1", "startTime": 100, "endTime": 150, "request": {"error": "Failed host lookup"}});
        let r = parse_http_record(&request_failed);
        assert_eq!((r.end_time, r.error.as_deref()), (Some(150), Some("Failed host lookup")));
        let response_failed = json!({"id": "2", "startTime": 100, "endTime": 110, "request": {},
            "response": {"startTime": 200, "endTime": 300, "statusCode": 200, "error": "Connection closed"}});
        let r = parse_http_record(&response_failed);
        assert_eq!((r.end_time, r.error.as_deref()), (Some(300), Some("Connection closed")));
    }
}
