//! Agregado NetworkCapture e regras do inspetor de network (SPEC-0004 seção 5).
use crate::shared_kernel::SessionId;
use std::collections::HashMap;
use std::sync::Arc;

pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_TRANSACTIONS: usize = 2000;

/// Microseconds on the VM clock.
pub type Micros = i64;
/// Header name to its values, in the order the VM reported them.
pub type Headers = Vec<(String, Vec<String>)>;

/// Body of a request or response, capped at [`MAX_BODY_BYTES`]. Value object.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpBody {
    pub bytes: Vec<u8>,
    pub truncated: bool,
    /// Length before truncation.
    pub full_length: usize,
}

impl HttpBody {
    pub fn capped(raw: &[u8]) -> Self {
        let truncated = raw.len() > MAX_BODY_BYTES;
        Self { bytes: raw[..raw.len().min(MAX_BODY_BYTES)].to_vec(), truncated, full_length: raw.len() }
    }
}

/// One phase mark of a transaction (`events` of the VM profile).
#[derive(Clone, Debug, PartialEq)]
pub struct HttpEventMark {
    pub name: String,
    pub at: Micros,
}

/// What the VM reported about a transaction at one moment. Every field but
/// the identity may be absent while the transaction is still running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpRecord {
    pub id: String,
    pub method: String,
    pub uri: String,
    pub start_time: Micros,
    pub end_time: Option<Micros>,
    pub status_code: Option<i64>,
    pub request_headers: Option<Headers>,
    pub response_headers: Option<Headers>,
    pub request_body: Option<Vec<u8>>,
    pub response_body: Option<Vec<u8>>,
    pub error: Option<String>,
    pub events: Option<Vec<HttpEventMark>>,
    /// `content-length` the response announced; `None` or negative: unknown.
    pub content_length: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionStatus {
    Pending,
    Completed,
    Failed,
}

/// Glossary: Transação HTTP. Immutable; an update builds a new value that
/// replaces the old one.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpTransaction {
    /// Unique in the capture: the VM id is only unique per isolate, and a hot
    /// restart starts a new epoch.
    pub key: String,
    pub epoch: u32,
    pub id: String,
    pub method: String,
    pub uri: String,
    pub start_time: Micros,
    pub end_time: Option<Micros>,
    pub status: TransactionStatus,
    pub status_code: Option<i64>,
    pub request_headers: Headers,
    pub response_headers: Option<Headers>,
    pub request_body: Option<HttpBody>,
    pub response_body: Option<HttpBody>,
    pub error: Option<String>,
    pub events: Vec<HttpEventMark>,
    pub content_length: Option<i64>,
    /// Headers and bodies of the finished transaction were fetched.
    pub detail_loaded: bool,
}

impl HttpTransaction {
    /// Builds a transaction from `r`, keeping what `previous` knew and `r` does
    /// not say. Invariants are enforced here: `end_time >= start_time`, a
    /// `Completed` one has a status code, a `Failed` one has an error.
    pub fn from_record(epoch: u32, r: &HttpRecord, previous: Option<&Self>, detailed: bool) -> Self {
        let end = r.end_time.or(previous.and_then(|p| p.end_time));
        let code = r.status_code.or(previous.and_then(|p| p.status_code));
        let mut error = r.error.clone().or_else(|| previous.and_then(|p| p.error.clone()));
        let status = if error.is_some() {
            TransactionStatus::Failed
        } else if end.is_some() && code.is_some() {
            TransactionStatus::Completed
        } else if end.is_some() {
            error = Some("Sem resposta.".into());
            TransactionStatus::Failed
        } else {
            TransactionStatus::Pending
        };
        let body = |new: &Option<Vec<u8>>, old: Option<&HttpBody>| {
            new.as_deref().map(HttpBody::capped).or_else(|| old.cloned())
        };
        Self {
            key: format!("{epoch}/{}", r.id),
            epoch,
            id: r.id.clone(),
            method: r.method.clone(),
            uri: r.uri.clone(),
            start_time: r.start_time,
            end_time: end.map(|e| e.max(r.start_time)),
            status,
            status_code: code,
            request_headers: r
                .request_headers
                .clone()
                .or_else(|| previous.map(|p| p.request_headers.clone()))
                .unwrap_or_default(),
            response_headers: r.response_headers.clone().or_else(|| previous.and_then(|p| p.response_headers.clone())),
            request_body: body(&r.request_body, previous.and_then(|p| p.request_body.as_ref())),
            response_body: body(&r.response_body, previous.and_then(|p| p.response_body.as_ref())),
            error,
            events: r.events.clone().or_else(|| previous.map(|p| p.events.clone())).unwrap_or_default(),
            content_length: r.content_length.or(previous.and_then(|p| p.content_length)),
            detail_loaded: (detailed || previous.is_some_and(|p| p.detail_loaded))
                && status != TransactionStatus::Pending,
        }
    }

    pub fn duration(&self) -> Option<Micros> {
        self.end_time.map(|e| e - self.start_time)
    }

    /// Body length when known, else the announced `content-length`.
    pub fn response_size(&self) -> Option<usize> {
        self.response_body
            .as_ref()
            .map(|b| b.full_length)
            .or_else(|| self.content_length.and_then(|c| usize::try_from(c).ok()))
    }
}

/// Events published by Network.
#[derive(Clone, Debug)]
pub enum NetworkEvent {
    RecordingStarted { session_id: SessionId },
    RecordingPaused { session_id: SessionId },
    TransactionUpserted { session_id: SessionId, transaction: Arc<HttpTransaction> },
    CaptureCleared { session_id: SessionId },
}

/// Aggregate: the transactions of one session, oldest `start_time` first.
/// Starts paused; `start` turns the recording on.
pub struct NetworkCapture {
    session_id: SessionId,
    capacity: usize,
    list: Vec<Arc<HttpTransaction>>,
    by_key: HashMap<String, Arc<HttpTransaction>>,
    recording: bool,
    last_update: Micros,
}

impl NetworkCapture {
    pub fn new(session_id: SessionId) -> Self {
        Self::with_capacity(session_id, MAX_TRANSACTIONS)
    }

    pub fn with_capacity(session_id: SessionId, capacity: usize) -> Self {
        Self { session_id, capacity, list: vec![], by_key: HashMap::new(), recording: false, last_update: 0 }
    }

    pub fn recording(&self) -> bool {
        self.recording
    }
    pub fn last_update(&self) -> Micros {
        self.last_update
    }
    pub fn transactions(&self) -> &[Arc<HttpTransaction>] {
        &self.list
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn get(&self, key: &str) -> Option<&Arc<HttpTransaction>> {
        self.by_key.get(key)
    }

    /// `None` when nothing changed.
    pub fn start(&mut self) -> Option<NetworkEvent> {
        if self.recording {
            return None;
        }
        self.recording = true;
        Some(NetworkEvent::RecordingStarted { session_id: self.session_id.clone() })
    }

    pub fn pause(&mut self) -> Option<NetworkEvent> {
        if !self.recording {
            return None;
        }
        self.recording = false;
        Some(NetworkEvent::RecordingPaused { session_id: self.session_id.clone() })
    }

    pub fn mark_updated(&mut self, timestamp: Micros) {
        self.last_update = timestamp;
    }

    /// Creates the transaction or replaces its fields; never duplicates.
    pub fn upsert(&mut self, epoch: u32, record: &HttpRecord, detailed: bool) -> NetworkEvent {
        let key = format!("{epoch}/{}", record.id);
        let previous = self.by_key.get(&key).cloned();
        let t = Arc::new(HttpTransaction::from_record(epoch, record, previous.as_deref(), detailed));
        self.by_key.insert(key.clone(), t.clone());
        if previous.is_some() {
            if let Some(slot) = self.list.iter_mut().rev().find(|x| x.key == key) {
                *slot = t.clone();
            }
        } else {
            let i = self.list.iter().rposition(|x| x.start_time <= t.start_time).map_or(0, |p| p + 1);
            self.list.insert(i, t.clone());
            if self.list.len() > self.capacity {
                let oldest = self.list.remove(0);
                self.by_key.remove(&oldest.key);
            }
        }
        NetworkEvent::TransactionUpserted { session_id: self.session_id.clone(), transaction: t }
    }

    pub fn clear(&mut self) -> NetworkEvent {
        self.list.clear();
        self.by_key.clear();
        NetworkEvent::CaptureCleared { session_id: self.session_id.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Json,
    Text,
    Image,
    Binary,
}

/// Decides how a body is shown, from its `content-type` (SPEC-0004 section 5).
pub fn classify_body(headers: Option<&Headers>) -> BodyKind {
    let ty = content_type(headers);
    if ty.contains("json") {
        BodyKind::Json
    } else if ty.starts_with("image/") {
        BodyKind::Image
    } else if ty.starts_with("text/")
        || ty.contains("xml")
        || ty.contains("javascript")
        || ty.contains("x-www-form-urlencoded")
    {
        BodyKind::Text
    } else {
        BodyKind::Binary
    }
}

/// Text to display; `None` for images and binaries. Invalid JSON falls back to the raw text.
pub fn render_body(body: &HttpBody, kind: BodyKind) -> Option<String> {
    if matches!(kind, BodyKind::Image | BodyKind::Binary) {
        return None;
    }
    let text = String::from_utf8_lossy(&body.bytes).into_owned();
    if kind != BodyKind::Json || body.truncated {
        return Some(text);
    }
    Some(
        serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or(text),
    )
}

fn content_type(headers: Option<&Headers>) -> String {
    headers
        .and_then(|h| h.iter().find(|(k, v)| k.eq_ignore_ascii_case("content-type") && !v.is_empty()))
        .map(|(_, v)| v[0].to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, start: Micros) -> HttpRecord {
        HttpRecord {
            id: id.into(),
            method: "GET".into(),
            uri: "http://a/b".into(),
            start_time: start,
            ..Default::default()
        }
    }

    #[test]
    fn status_follows_what_the_vm_reported() {
        let t = |r: &HttpRecord| HttpTransaction::from_record(0, r, None, false);
        assert_eq!(t(&rec("1", 0)).status, TransactionStatus::Pending);
        let done = HttpRecord { end_time: Some(5), status_code: Some(200), ..rec("1", 0) };
        assert_eq!(t(&done).status, TransactionStatus::Completed);
        let no_response = HttpRecord { end_time: Some(5), ..rec("1", 0) };
        let failed = t(&no_response);
        assert_eq!((failed.status, failed.error.as_deref()), (TransactionStatus::Failed, Some("Sem resposta.")));
    }

    #[test]
    fn update_keeps_what_the_new_record_does_not_say() {
        let first = HttpRecord { request_body: Some(b"abc".to_vec()), ..rec("1", 10) };
        let a = HttpTransaction::from_record(0, &first, None, false);
        let later = HttpRecord { end_time: Some(5), status_code: Some(204), ..rec("1", 10) };
        let b = HttpTransaction::from_record(0, &later, Some(&a), true);
        assert_eq!(b.request_body.as_ref().unwrap().bytes, b"abc");
        assert_eq!(b.end_time, Some(10)); // never before start
        assert!(b.detail_loaded);
    }

    #[test]
    fn bodies_are_capped() {
        let b = HttpBody::capped(&vec![0; MAX_BODY_BYTES + 1]);
        assert_eq!((b.bytes.len(), b.truncated, b.full_length), (MAX_BODY_BYTES, true, MAX_BODY_BYTES + 1));
    }

    #[test]
    fn capture_orders_by_start_never_duplicates_and_drops_oldest() {
        let mut c = NetworkCapture::with_capacity(SessionId("s".into()), 2);
        c.upsert(0, &rec("b", 20), false);
        c.upsert(0, &rec("a", 10), false);
        c.upsert(0, &rec("b", 20), false);
        assert_eq!(c.transactions().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        c.upsert(0, &rec("c", 30), false);
        assert!(c.get("0/a").is_none() && c.len() == 2);
        c.upsert(1, &rec("c", 30), false); // same VM id after a hot restart is another transaction
        assert!(c.get("1/c").is_some());
    }

    #[test]
    fn recording_toggles_report_changes_only() {
        let mut c = NetworkCapture::new(SessionId("s".into()));
        assert!(c.pause().is_none() && c.start().is_some() && c.start().is_none());
        assert!(c.pause().is_some());
    }

    #[test]
    fn body_kinds_and_rendering() {
        let h = |v: &str| -> Headers { vec![("Content-Type".into(), vec![v.into()])] };
        assert_eq!(classify_body(Some(&h("application/json; charset=utf-8"))), BodyKind::Json);
        assert_eq!(classify_body(Some(&h("image/png"))), BodyKind::Image);
        assert_eq!(classify_body(Some(&h("text/html"))), BodyKind::Text);
        assert_eq!(classify_body(None), BodyKind::Binary);
        let body = HttpBody::capped(br#"{"a":1}"#);
        assert_eq!(render_body(&body, BodyKind::Json).unwrap(), "{\n  \"a\": 1\n}");
        assert_eq!(render_body(&HttpBody::capped(b"{oops"), BodyKind::Json).unwrap(), "{oops");
        assert!(render_body(&body, BodyKind::Binary).is_none());
    }

    #[test]
    fn spec_0004_ca_06_a_3_mib_body_is_kept_as_1_mib_and_marked_truncated() {
        let b = HttpBody::capped(&vec![7; 3 * 1024 * 1024]);
        assert_eq!((b.bytes.len(), b.truncated), (1024 * 1024, true));
    }

    #[test]
    fn spec_0004_ca_07_2001_transactions_leave_2000_and_drop_the_oldest() {
        let mut c = NetworkCapture::new(SessionId("s".into()));
        for i in 0..=MAX_TRANSACTIONS {
            c.upsert(0, &rec(&i.to_string(), i as i64), false);
        }
        assert_eq!(c.len(), 2000);
        assert!(c.get("0/0").is_none() && c.get("0/1").is_some());
    }
}
