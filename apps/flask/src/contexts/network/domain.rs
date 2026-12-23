//! Agregado NetworkCapture e regras do inspetor de network (SPEC-0004 seção 5).
use crate::shared_kernel::SessionId;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_TRANSACTIONS: usize = 2000;
/// Glossary (SPEC-0022): a transaction is slow when it lasted more than this.
pub const SLOW_AFTER: Micros = 1_000_000;
/// Stands in for the hidden part of a sensitive header (SPEC-0028).
pub const MASK: &str = "••••••";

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

    /// Glossary: Requisição com erro (SPEC-0028).
    pub fn is_error(&self) -> bool {
        match self.status {
            TransactionStatus::Failed => true,
            TransactionStatus::Completed => self.status_code.is_some_and(|c| c >= 400),
            TransactionStatus::Pending => false,
        }
    }

    /// Glossary: Requisição lenta (SPEC-0022).
    pub fn is_slow(&self) -> bool {
        self.duration().is_some_and(|d| d > SLOW_AFTER)
    }

    /// Response `content-type` without parameters; `None` without one.
    pub fn mime_type(&self) -> Option<String> {
        let ty = content_type(self.response_headers.as_ref());
        let ty = ty.split(';').next().unwrap_or_default().trim();
        (!ty.is_empty()).then(|| ty.to_string())
    }

    /// Glossary: Base URL (SPEC-0036). The parser lowercases the host and drops the scheme's default port.
    pub fn base_url(&self) -> Option<String> {
        let u = url::Url::parse(&self.uri).ok()?;
        let host = u.host_str()?;
        Some(match u.port() {
            Some(port) => format!("{}://{host}:{port}", u.scheme()),
            None => format!("{}://{host}", u.scheme()),
        })
    }
}

/// Transactions sharing a base URL; `base_url` is `None` for those without one (SPEC-0036).
#[derive(Clone, Debug, PartialEq)]
pub struct TransactionGroup {
    pub base_url: Option<String>,
    /// In the order given.
    pub transactions: Vec<Arc<HttpTransaction>>,
}

/// Groups by base URL in alphabetical order, so groups keep their place as requests arrive; the group
/// without a base URL comes last.
pub fn group_by_base_url(transactions: &[Arc<HttpTransaction>]) -> Vec<TransactionGroup> {
    let mut groups: BTreeMap<(bool, String), TransactionGroup> = BTreeMap::new();
    for t in transactions {
        let base_url = t.base_url();
        groups
            .entry((base_url.is_none(), base_url.clone().unwrap_or_default()))
            .or_insert_with(|| TransactionGroup { base_url, transactions: vec![] })
            .transactions
            .push(t.clone());
    }
    groups.into_values().collect()
}

/// Glossary: Cabeçalho sensível (SPEC-0028).
pub fn is_sensitive_header(name: &str) -> bool {
    ["authorization", "proxy-authorization", "cookie", "set-cookie", "x-api-key"]
        .iter()
        .any(|h| name.eq_ignore_ascii_case(h))
}

/// Value to show for a header: sensitive ones keep only their auth scheme.
pub fn mask_header(name: &str, value: &str) -> String {
    if !is_sensitive_header(name) {
        return value.to_string();
    }
    match value.split_once(' ') {
        Some((scheme, _)) if ["bearer", "basic", "digest"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) => {
            format!("{scheme} {MASK}")
        }
        _ => MASK.into(),
    }
}

/// Counts over every recorded transaction, kept up to date by each upsert.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureCounts {
    pub errors: usize,
    pub slow: usize,
}

impl CaptureCounts {
    fn add(&mut self, t: &HttpTransaction) {
        self.errors += usize::from(t.is_error());
        self.slow += usize::from(t.is_slow());
    }
    fn remove(&mut self, t: &HttpTransaction) {
        self.errors -= usize::from(t.is_error());
        self.slow -= usize::from(t.is_slow());
    }
}

/// Value object (SPEC-0028): counts over the whole capture, time and bytes
/// over the visible transactions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureSummary {
    pub total: usize,
    pub errors: usize,
    pub slow: usize,
    /// From the earliest start to the latest end of the visible finished ones.
    pub elapsed: Option<Micros>,
    pub bytes: u64,
}

impl CaptureSummary {
    pub fn new(capture: &NetworkCapture, visible: &[Arc<HttpTransaction>]) -> Self {
        let finished = || visible.iter().filter_map(|t| Some((t.start_time, t.end_time?)));
        let start = finished().map(|(s, _)| s).min();
        let end = finished().map(|(_, e)| e).max();
        Self {
            total: capture.len(),
            errors: capture.counts.errors,
            slow: capture.counts.slow,
            elapsed: start.zip(end).map(|(s, e)| e - s),
            bytes: visible.iter().map(|t| t.response_size().unwrap_or(0) as u64).sum(),
        }
    }
}

/// Events published by Network.
#[derive(Clone, Debug)]
pub enum NetworkEvent {
    RecordingStarted {
        session_id: SessionId,
    },
    RecordingPaused {
        session_id: SessionId,
    },
    TransactionUpserted {
        session_id: SessionId,
        transaction: Arc<HttpTransaction>,
    },
    CaptureCleared {
        session_id: SessionId,
    },
    /// SPEC-0027.
    HarExported {
        session_id: SessionId,
        path: std::path::PathBuf,
        count: usize,
    },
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
    counts: CaptureCounts,
}

impl NetworkCapture {
    pub fn new(session_id: SessionId) -> Self {
        Self::with_capacity(session_id, MAX_TRANSACTIONS)
    }

    pub fn with_capacity(session_id: SessionId, capacity: usize) -> Self {
        Self {
            session_id,
            capacity,
            list: vec![],
            by_key: HashMap::new(),
            recording: false,
            last_update: 0,
            counts: CaptureCounts::default(),
        }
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
    pub fn counts(&self) -> CaptureCounts {
        self.counts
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
        if let Some(p) = &previous {
            self.counts.remove(p);
        }
        self.counts.add(&t);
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
                self.counts.remove(&oldest);
            }
        }
        NetworkEvent::TransactionUpserted { session_id: self.session_id.clone(), transaction: t }
    }

    pub fn clear(&mut self) -> NetworkEvent {
        self.list.clear();
        self.by_key.clear();
        self.counts = CaptureCounts::default();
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

// --- SPEC-0027: HAR 1.2 and cURL ---

/// Base64 (RFC 4648, padded) for HAR binary bodies.
fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n =
            (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { char::from(A[(n >> (18 - 6 * i)) as usize & 63]) } else { '=' });
        }
    }
    out
}

/// `2024-07-30T15:34:06.123Z` from microseconds since the Unix epoch (VM clock).
fn iso8601(micros: Micros) -> String {
    crate::shared_kernel::time::iso8601(micros.div_euclid(1000), 0)
}

fn har_headers(h: &Headers) -> serde_json::Value {
    h.iter().flat_map(|(k, vs)| vs.iter().map(move |v| serde_json::json!({"name": k, "value": v}))).collect()
}

/// `text` (UTF-8) or base64 with `encoding`; a truncated body says so and keeps the full size.
fn har_body(body: Option<&HttpBody>, mime: String, content: bool) -> serde_json::Value {
    let mut o = serde_json::json!({"mimeType": mime});
    let Some(b) = body else {
        if content {
            o["size"] = 0.into();
        }
        return o;
    };
    match std::str::from_utf8(&b.bytes) {
        Ok(t) => o["text"] = t.into(),
        Err(_) => {
            o["text"] = base64(&b.bytes).into();
            o["encoding"] = "base64".into();
        }
    }
    if content {
        o["size"] = b.full_length.into();
    }
    if b.truncated {
        o["comment"] = "truncated".into();
    }
    o
}

/// HAR 1.2 document: one entry per transaction, in `start_time` order.
pub fn to_har(transactions: &[Arc<HttpTransaction>], creator_version: &str) -> serde_json::Value {
    let mut sorted: Vec<&HttpTransaction> = transactions.iter().map(AsRef::as_ref).collect();
    sorted.sort_by_key(|t| t.start_time);
    let entries: Vec<serde_json::Value> = sorted
        .into_iter()
        .map(|t| {
            let time =
                t.duration().filter(|_| t.status != TransactionStatus::Pending).map_or(-1.0, |d| d as f64 / 1000.0);
            let mut request = serde_json::json!({
                "method": t.method, "url": t.uri, "httpVersion": "HTTP/1.1", "cookies": [],
                "headers": har_headers(&t.request_headers), "queryString": [], "headersSize": -1,
                "bodySize": t.request_body.as_ref().map_or(0, |b| b.full_length),
            });
            if t.request_body.as_ref().is_some_and(|b| !b.bytes.is_empty()) {
                request["postData"] = har_body(t.request_body.as_ref(), content_type(Some(&t.request_headers)), false);
            }
            let response_headers = t.response_headers.clone().unwrap_or_default();
            let mut entry = serde_json::json!({
                "startedDateTime": iso8601(t.start_time),
                "time": time,
                "request": request,
                "response": {
                    "status": if t.status == TransactionStatus::Pending { 0 } else { t.status_code.unwrap_or(0) },
                    "statusText": "", "httpVersion": "HTTP/1.1", "cookies": [],
                    "headers": har_headers(&response_headers),
                    "content": har_body(t.response_body.as_ref(), content_type(Some(&response_headers)), true),
                    "redirectURL": "", "headersSize": -1,
                    "bodySize": t.response_size().map_or(-1, |n| n as i64),
                },
                "cache": {},
                "timings": {"send": 0, "wait": time, "receive": 0},
            });
            if let Some(e) = &t.error {
                entry["_error"] = e.clone().into();
            }
            entry
        })
        .collect();
    serde_json::json!({"log": {"version": "1.2", "creator": {"name": "Flask", "version": creator_version}, "entries": entries}})
}

/// Single-quoted for a POSIX shell: `'` becomes `'\''`.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The request as a `curl` command: `-X` unless GET, one `-H` per header value in
/// the order received, `--data-binary` for a text body; a binary body is left out with a comment.
pub fn to_curl(t: &HttpTransaction) -> String {
    let mut cmd = String::from("curl");
    if !t.method.eq_ignore_ascii_case("GET") {
        cmd.push_str(&format!(" -X {}", t.method.to_uppercase()));
    }
    cmd.push_str(&format!(" {}", shell_quote(&t.uri)));
    for (name, values) in &t.request_headers {
        for v in values {
            cmd.push_str(&format!(" -H {}", shell_quote(&format!("{name}: {v}"))));
        }
    }
    match t.request_body.as_ref().filter(|b| !b.bytes.is_empty()).map(|b| std::str::from_utf8(&b.bytes)) {
        Some(Ok(text)) => cmd.push_str(&format!(" --data-binary {}", shell_quote(text))),
        Some(Err(_)) => cmd.push_str(" # corpo binário omitido"),
        None => {}
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(method: &str, start: Micros, end: Option<Micros>, code: Option<i64>) -> HttpTransaction {
        let r = HttpRecord {
            id: format!("{start}"),
            method: method.into(),
            uri: "https://api.test/x".into(),
            start_time: start,
            end_time: end,
            status_code: code,
            ..Default::default()
        };
        HttpTransaction::from_record(0, &r, None, true)
    }

    fn at(uri: &str, start: Micros) -> Arc<HttpTransaction> {
        Arc::new(HttpTransaction { uri: uri.into(), key: format!("0/{start}"), ..tx("GET", start, None, None) })
    }

    fn bases(groups: &[TransactionGroup]) -> Vec<Option<&str>> {
        groups.iter().map(|g| g.base_url.as_deref()).collect()
    }

    #[test]
    fn spec_0036_ca_01_base_url_is_scheme_host_and_a_non_default_port() {
        let base = |uri| at(uri, 0).base_url();
        assert_eq!(base("https://api.exemplo.com/v1/pedidos?page=2").as_deref(), Some("https://api.exemplo.com"));
        assert_eq!(base("http://10.0.2.2:8080/health").as_deref(), Some("http://10.0.2.2:8080"));
        assert_eq!(base("https://API.exemplo.com:443/x").as_deref(), Some("https://api.exemplo.com"));
        assert_eq!(base("https://user:pw@api.exemplo.com/x#a").as_deref(), Some("https://api.exemplo.com"));
    }

    #[test]
    fn spec_0036_ca_02_uri_without_host_has_no_base_url() {
        assert_eq!(at("não é url", 0).base_url(), None);
        assert_eq!(at("data:text/plain,oi", 0).base_url(), None);
        let groups = group_by_base_url(&[at("não é url", 0)]);
        assert_eq!(bases(&groups), [None]);
    }

    #[test]
    fn spec_0036_ca_03_groups_in_alphabetical_order_without_base_url_last() {
        let list =
            [at("https://cdn.exemplo.com/a.webp", 1), at("não é url", 2), at("https://api.exemplo.com/pedidos", 3)];
        let groups = group_by_base_url(&list);
        assert_eq!(bases(&groups), [Some("https://api.exemplo.com"), Some("https://cdn.exemplo.com"), None]);
        assert_eq!(groups.iter().map(|g| g.transactions.len()).sum::<usize>(), list.len());
    }

    #[test]
    fn spec_0036_ca_04_a_group_keeps_the_table_order() {
        let list = [
            at("https://api.exemplo.com/a", 1),
            at("https://cdn.exemplo.com/x", 2),
            at("https://api.exemplo.com/b", 3),
            at("https://cdn.exemplo.com/y", 4),
            at("https://api.exemplo.com/c", 5),
        ];
        let api = &group_by_base_url(&list)[0];
        let starts: Vec<Micros> = api.transactions.iter().map(|t| t.start_time).collect();
        assert_eq!(starts, [1, 3, 5]);
    }

    #[test]
    fn spec_0027_ca_01_har_has_one_entry_per_transaction_in_start_order() {
        let list: Vec<Arc<HttpTransaction>> = [3_000_000, 1_000_000, 2_000_000]
            .into_iter()
            .map(|s| Arc::new(tx("GET", s, Some(s + 5000), Some(200))))
            .collect();
        let har = to_har(&list, "0.1.0");
        assert_eq!(har["log"]["version"], "1.2");
        assert_eq!(har["log"]["creator"]["name"], "Flask");
        let entries = har["log"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        let starts: Vec<&str> = entries.iter().map(|e| e["startedDateTime"].as_str().unwrap()).collect();
        assert_eq!(starts, ["1970-01-01T00:00:01.000Z", "1970-01-01T00:00:02.000Z", "1970-01-01T00:00:03.000Z"]);
        assert_eq!(entries[0]["time"], 5.0);
        assert_eq!(iso8601(1_722_353_646_123_000), "2024-07-30T15:34:06.123Z");
    }

    #[test]
    fn spec_0027_ca_02_text_body_as_text_binary_as_base64() {
        let mut t = tx("GET", 1, Some(2), Some(200));
        t.response_headers = Some(vec![("content-type".into(), vec!["application/json".into()])]);
        t.response_body = Some(HttpBody::capped(br#"{"a":1}"#));
        let e = &to_har(&[Arc::new(t.clone())], "x")["log"]["entries"][0];
        assert_eq!(e["response"]["content"]["text"], r#"{"a":1}"#);
        assert_eq!(e["response"]["content"]["mimeType"], "application/json");
        assert!(e["response"]["content"].get("encoding").is_none());
        t.response_body = Some(HttpBody::capped(&[0xff, 0x00, 0x10]));
        let e = &to_har(&[Arc::new(t)], "x")["log"]["entries"][0];
        assert_eq!(
            (e["response"]["content"]["text"].as_str(), e["response"]["content"]["encoding"].as_str()),
            (Some("/wAQ"), Some("base64"))
        );
        assert_eq!(base64(b"hello"), "aGVsbG8=");
    }

    #[test]
    fn spec_0027_ca_03_truncated_body_is_marked_with_its_full_size() {
        let mut t = tx("GET", 1, Some(2), Some(200));
        t.response_body = Some(HttpBody::capped(&vec![b'a'; MAX_BODY_BYTES + 10]));
        let c = &to_har(&[Arc::new(t)], "x")["log"]["entries"][0]["response"]["content"];
        assert_eq!(
            (c["comment"].as_str(), c["size"].as_u64()),
            (Some("truncated"), Some((MAX_BODY_BYTES + 10) as u64))
        );
    }

    #[test]
    fn spec_0027_ca_04_pending_transaction_has_status_0_and_time_minus_1() {
        let e = &to_har(&[Arc::new(tx("GET", 1, None, None))], "x")["log"]["entries"][0];
        assert_eq!((e["response"]["status"].as_i64(), e["time"].as_f64()), (Some(0), Some(-1.0)));
    }

    #[test]
    fn spec_0027_ca_06_post_with_header_and_quoted_body() {
        let mut t = tx("POST", 1, Some(2), Some(200));
        t.uri = "URL".into();
        t.request_headers = vec![("Content-Type".into(), vec!["application/json".into()])];
        t.request_body = Some(HttpBody::capped(br#"{"a":"it's"}"#));
        assert_eq!(
            to_curl(&t),
            r#"curl -X POST 'URL' -H 'Content-Type: application/json' --data-binary '{"a":"it'\''s"}'"#
        );
    }

    #[test]
    fn spec_0027_ca_07_get_without_body_has_no_method_or_data() {
        let c = to_curl(&tx("GET", 1, Some(2), Some(200)));
        assert_eq!(c, "curl 'https://api.test/x'");
    }

    #[test]
    fn spec_0027_ca_08_binary_body_ends_with_a_comment() {
        let mut t = tx("PUT", 1, Some(2), Some(200));
        t.request_body = Some(HttpBody::capped(&[0xff, 0xfe]));
        assert!(to_curl(&t).ends_with("# corpo binário omitido"));
    }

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

    fn record(id: &str, start: Micros, end: Option<Micros>, code: Option<i64>) -> HttpRecord {
        HttpRecord {
            id: id.into(),
            method: "GET".into(),
            uri: "https://api.test/x".into(),
            start_time: start,
            end_time: end,
            status_code: code,
            ..Default::default()
        }
    }

    #[test]
    fn spec_0028_ca_01_errors_count_4xx_5xx_and_failed_incrementally() {
        let mut c = NetworkCapture::new(SessionId("s".into()));
        c.upsert(0, &record("a", 0, Some(10), Some(200)), false);
        c.upsert(0, &record("b", 1, Some(10), Some(404)), false);
        c.upsert(0, &record("c", 2, Some(10), Some(500)), false);
        c.upsert(0, &HttpRecord { error: Some("boom".into()), ..record("d", 3, None, None) }, false);
        assert_eq!(c.counts().errors, 3);
        // An update replaces the old contribution instead of adding a new one.
        c.upsert(0, &record("b", 1, Some(10), Some(201)), false);
        assert_eq!(c.counts().errors, 2);
        c.clear();
        assert_eq!(c.counts(), CaptureCounts::default());
    }

    #[test]
    fn spec_0028_counts_follow_the_oldest_being_dropped() {
        let mut c = NetworkCapture::with_capacity(SessionId("s".into()), 1);
        c.upsert(0, &record("a", 0, Some(2_000_000), Some(500)), false);
        assert_eq!(c.counts(), CaptureCounts { errors: 1, slow: 1 });
        c.upsert(0, &record("b", 1, Some(10), Some(200)), false);
        assert_eq!(c.counts(), CaptureCounts::default());
    }

    #[test]
    fn spec_0028_ca_03_slow_means_more_than_one_second() {
        assert!(tx("GET", 0, Some(1_000_001), Some(200)).is_slow());
        assert!(!tx("GET", 0, Some(1_000_000), Some(200)).is_slow());
        assert!(!tx("GET", 0, None, None).is_slow());
    }

    #[test]
    fn spec_0028_ca_04_elapsed_spans_earliest_start_to_latest_end() {
        let mut c = NetworkCapture::new(SessionId("s".into()));
        c.upsert(0, &record("a", 0, Some(2_000_000), Some(200)), false);
        c.upsert(
            0,
            &HttpRecord { content_length: Some(100), ..record("b", 1_000_000, Some(5_000_000), Some(200)) },
            false,
        );
        c.upsert(0, &record("p", 0, None, None), false);
        let s = CaptureSummary::new(&c, c.transactions());
        assert_eq!(s.elapsed, Some(5_000_000));
        assert_eq!((s.total, s.bytes), (3, 100));
    }

    #[test]
    fn spec_0028_ca_05_type_drops_the_parameters() {
        let mut t = tx("GET", 0, Some(1), Some(200));
        assert_eq!(t.mime_type(), None);
        t.response_headers = Some(vec![("Content-Type".into(), vec!["application/json; charset=utf-8".into()])]);
        assert_eq!(t.mime_type().as_deref(), Some("application/json"));
    }

    #[test]
    fn spec_0028_ca_06_sensitive_headers_are_masked() {
        assert_eq!(mask_header("Authorization", "Bearer abc.def"), "Bearer ••••••");
        assert_eq!(mask_header("cookie", "a=1"), "••••••");
        assert_eq!(mask_header("X-API-KEY", "k"), "••••••");
        assert_eq!(mask_header("Accept", "a=1"), "a=1");
    }

    #[test]
    fn spec_0028_ca_08_curl_keeps_the_real_authorization() {
        let mut t = tx("GET", 0, Some(1), Some(200));
        t.request_headers = vec![("Authorization".into(), vec!["Bearer abc.def".into()])];
        assert!(to_curl(&t).contains("Bearer abc.def"));
    }
}
