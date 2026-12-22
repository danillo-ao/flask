//! Agregados da Bridge (SPEC-0001, SPEC-0023): enlace com uma janela do IDE, suas sessões e seu sinal.
use crate::shared_kernel::{SessionId, SourceLocation};
use std::collections::{HashMap, VecDeque};

/// Events published by Bridge.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeEvent {
    LinkEstablished {
        link_id: String,
    },
    LinkLost {
        link_id: String,
    },
    SessionStarted {
        session_id: SessionId,
        name: String,
        workspace_folder: Option<String>,
        /// From `session.configuration.deviceName` (SPEC-0026).
        device_name: Option<String>,
    },
    VmServiceUriReceived {
        session_id: SessionId,
        uri: String,
    },
    SessionEnded {
        session_id: SessionId,
    },
    /// Published by any context; Bridge opens it in the IDE window that owns the session.
    SourceLocationRequested {
        session_id: SessionId,
        location: SourceLocation,
    },
    LinkHeartbeatReceived {
        link_id: String,
        latency_ms: i64,
    },
    LinkUnresponsive {
        link_id: String,
    },
    BridgeRestarted,
    DebugStartRequested {
        link_id: String,
        folder_uri: String,
    },
    DebugStartFailed {
        link_id: String,
        folder_uri: String,
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectKind {
    Flutter,
    Dart,
    Other,
}

/// `flutter` when `dependencies` has `flutter: sdk: flutter`; `dart` for any
/// other pubspec; `other` without one (SPEC-0024).
pub fn classify_pubspec(pubspec: Option<&str>) -> ProjectKind {
    let Some(text) = pubspec else { return ProjectKind::Other };
    let indent = |l: &str| l.len() - l.trim_start().len();
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.split(" #").next().unwrap_or("").trim_end())
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect();
    let Some(deps) = lines.iter().position(|l| *l == "dependencies:") else { return ProjectKind::Dart };
    let block: Vec<&str> = lines[deps + 1..].iter().take_while(|l| indent(l) > 0).copied().collect();
    let child = block.first().map_or(0, |l| indent(l));
    for (i, l) in block.iter().enumerate() {
        if indent(l) != child {
            continue;
        }
        let Some(value) = l.trim().strip_prefix("flutter:").map(str::trim) else { continue };
        let inline = value.trim_matches(|c| c == '{' || c == '}').replace(' ', "") == "sdk:flutter";
        let nested =
            block[i + 1..].iter().take_while(|n| indent(n) > child).any(|n| n.trim().replace(' ', "") == "sdk:flutter");
        if inline || nested {
            return ProjectKind::Flutter;
        }
    }
    ProjectKind::Dart
}

/// Workspace folder of a linked window (glossary: Projeto do workspace).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceProject {
    pub link_id: String,
    pub folder_uri: String,
    pub name: String,
    pub kind: ProjectKind,
    pub running: bool,
}

impl WorkspaceProject {
    /// `running` when an IDE session of the same link has this workspace folder.
    pub fn new(link_id: &str, folder_uri: &str, kind: ProjectKind, session_folders: &[String]) -> Self {
        let name = folder_uri.trim_end_matches('/').rsplit('/').next().unwrap_or(folder_uri).to_string();
        Self {
            link_id: link_id.to_string(),
            folder_uri: folder_uri.to_string(),
            name,
            kind,
            running: session_folders.iter().any(|f| f == folder_uri),
        }
    }

    /// Only a stopped Flutter project can be started.
    pub fn can_start(&self) -> bool {
        self.kind == ProjectKind::Flutter && !self.running
    }
}

/// Answer to a `bridge.ping` (glossary: Sinal do vínculo). Times are micros of Flask's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkHeartbeat {
    pub sent_at: i64,
    pub received_at: i64,
}

impl LinkHeartbeat {
    pub fn latency_ms(&self) -> i64 {
        (self.received_at - self.sent_at) / 1000
    }
}

/// IDE session that ended during this run of Flask (glossary: Sessão recente).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentIdeSession {
    pub name: String,
    pub workspace_folder: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub started_at: i64,
    pub ended_at: i64,
}

pub const MAX_RECENT_SESSIONS: usize = 20;

/// The last [`MAX_RECENT_SESSIONS`] ended sessions, most recent first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentIdeSessions(VecDeque<RecentIdeSession>);

impl RecentIdeSessions {
    pub fn add(&mut self, session: RecentIdeSession) {
        self.0.push_front(session);
        self.0.truncate(MAX_RECENT_SESSIONS);
    }

    pub fn iter(&self) -> impl Iterator<Item = &RecentIdeSession> {
        self.0.iter()
    }
}

#[derive(Debug)]
pub struct IdeDebugSession {
    pub session_id: SessionId,
    pub name: String,
    pub workspace_folder: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub started_at: i64,
    vm_service_uri: Option<String>,
}

impl IdeDebugSession {
    pub fn new(session_id: SessionId, name: String, workspace_folder: Option<String>, started_at: i64) -> Self {
        Self { session_id, name, workspace_folder, started_at, vm_service_uri: None }
    }

    pub fn vm_service_uri(&self) -> Option<&str> {
        self.vm_service_uri.as_deref()
    }

    /// Assigns the URI at most once. Returns false when a different second
    /// value was ignored. Re-sending the same value is a no-op and returns true.
    pub fn assign_vm_service_uri(&mut self, uri: &str) -> bool {
        match &self.vm_service_uri {
            None => {
                self.vm_service_uri = Some(uri.to_string());
                true
            }
            Some(current) => current == uri,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdeLinkState {
    Authenticating,
    Connected,
    /// Connected but silent past the limit; its sessions go on (SPEC-0023).
    Unresponsive,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelloOutcome {
    Accepted,
    InvalidToken,
    ClientOlder,
    ClientNewer,
}

pub struct Hello<'a> {
    pub token: &'a str,
    pub protocol_version: i64,
    pub ide_name: String,
    pub ide_version: String,
    pub workspace_folders: Vec<String>,
    pub extension_version: Option<String>,
    /// Micros of Flask's clock when the hello arrived.
    pub received_at: i64,
}

#[derive(Debug)]
pub struct IdeLink {
    pub link_id: String,
    pub ide_name: String,
    pub ide_version: String,
    pub workspace_folders: Vec<String>,
    pub extension_version: Option<String>,
    state: IdeLinkState,
    sessions: HashMap<SessionId, IdeDebugSession>,
    last_heartbeat: Option<LinkHeartbeat>,
    connected_at: i64,
    closed_by_user: bool,
}

impl IdeLink {
    pub fn new(link_id: String) -> Self {
        Self {
            link_id,
            ide_name: String::new(),
            ide_version: String::new(),
            workspace_folders: vec![],
            extension_version: None,
            state: IdeLinkState::Authenticating,
            sessions: HashMap::new(),
            last_heartbeat: None,
            connected_at: 0,
            closed_by_user: false,
        }
    }

    pub fn state(&self) -> IdeLinkState {
        self.state
    }

    /// Connected or unresponsive: the link still carries sessions.
    pub fn is_live(&self) -> bool {
        matches!(self.state, IdeLinkState::Connected | IdeLinkState::Unresponsive)
    }

    pub fn last_heartbeat(&self) -> Option<LinkHeartbeat> {
        self.last_heartbeat
    }

    pub fn closed_by_user(&self) -> bool {
        self.closed_by_user
    }

    /// Micros of the last sign of life: the last pong, or the hello.
    pub fn last_contact(&self) -> i64 {
        self.last_heartbeat.map_or(self.connected_at, |h| h.received_at)
    }

    pub fn session_ids(&self) -> impl Iterator<Item = &SessionId> {
        self.sessions.keys()
    }

    pub fn sessions(&self) -> impl Iterator<Item = &IdeDebugSession> {
        self.sessions.values()
    }

    /// Records a pong. Ignored (false) when the link is not live or `sent_at`
    /// is not after the current heartbeat's: the heartbeat only moves forward.
    pub fn record_pong(&mut self, sent_at: i64, now: i64) -> bool {
        if !self.is_live() || self.last_heartbeat.is_some_and(|h| sent_at <= h.sent_at) {
            return false;
        }
        self.last_heartbeat = Some(LinkHeartbeat { sent_at, received_at: now });
        self.state = IdeLinkState::Connected;
        true
    }

    /// Moves a connected link silent for more than `limit` micros to unresponsive.
    /// Returns true on that transition only.
    pub fn check_silence(&mut self, now: i64, limit: i64) -> bool {
        if self.state != IdeLinkState::Connected || now - self.last_contact() <= limit {
            return false;
        }
        self.state = IdeLinkState::Unresponsive;
        true
    }

    /// Validates `bridge.hello`; only `Accepted` moves the link to connected.
    pub fn authenticate(&mut self, hello: Hello<'_>, expected_token: &str, expected_version: i64) -> HelloOutcome {
        if self.state != IdeLinkState::Authenticating || hello.token != expected_token {
            return HelloOutcome::InvalidToken;
        }
        if hello.protocol_version < expected_version {
            return HelloOutcome::ClientOlder;
        }
        if hello.protocol_version > expected_version {
            return HelloOutcome::ClientNewer;
        }
        self.ide_name = hello.ide_name;
        self.ide_version = hello.ide_version;
        self.workspace_folders = hello.workspace_folders;
        self.extension_version = hello.extension_version;
        self.connected_at = hello.received_at;
        self.state = IdeLinkState::Connected;
        HelloOutcome::Accepted
    }

    pub fn session_mut(&mut self, id: &SessionId) -> Option<&mut IdeDebugSession> {
        self.sessions.get_mut(id)
    }

    /// Returns false if the link is not live or the id is already present.
    pub fn add_session(&mut self, session: IdeDebugSession) -> bool {
        if !self.is_live() || self.sessions.contains_key(&session.session_id) {
            return false;
        }
        self.sessions.insert(session.session_id.clone(), session);
        true
    }

    pub fn remove_session(&mut self, id: &SessionId) -> Option<IdeDebugSession> {
        self.sessions.remove(id)
    }

    /// Closes the link; every session ends. Returns the ended sessions
    /// (empty if already closed).
    pub fn close(&mut self) -> Vec<IdeDebugSession> {
        if self.state == IdeLinkState::Closed {
            return vec![];
        }
        self.state = IdeLinkState::Closed;
        self.sessions.drain().map(|(_, s)| s).collect()
    }

    /// "Desconectar": closes the link as [`Self::close`], remembering the user asked for it.
    pub fn close_by_user(&mut self) -> Vec<IdeDebugSession> {
        if self.state != IdeLinkState::Closed {
            self.closed_by_user = true;
        }
        self.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(token: &str, v: i64) -> Hello<'_> {
        Hello {
            token,
            protocol_version: v,
            ide_name: "VS Code".into(),
            ide_version: "1".into(),
            workspace_folders: vec![],
            extension_version: None,
            received_at: 0,
        }
    }

    fn connected() -> IdeLink {
        let mut l = IdeLink::new("l".into());
        l.authenticate(hello("t", 1), "t", 1);
        l
    }

    #[test]
    fn hello_outcomes() {
        let mut l = IdeLink::new("l".into());
        assert_eq!(l.authenticate(hello("x", 1), "t", 1), HelloOutcome::InvalidToken);
        assert_eq!(l.authenticate(hello("t", 0), "t", 1), HelloOutcome::ClientOlder);
        assert_eq!(l.authenticate(hello("t", 2), "t", 1), HelloOutcome::ClientNewer);
        assert_eq!(l.state(), IdeLinkState::Authenticating);
        assert_eq!(l.authenticate(hello("t", 1), "t", 1), HelloOutcome::Accepted);
        assert_eq!(l.state(), IdeLinkState::Connected);
    }

    #[test]
    fn sessions_only_on_connected_links_and_uri_is_assigned_once() {
        let mut l = IdeLink::new("l".into());
        let id = SessionId("s".into());
        assert!(!l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None, 0)));
        l.authenticate(hello("t", 1), "t", 1);
        assert!(l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None, 0)));
        assert!(!l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None, 0)));
        let s = l.session_mut(&id).unwrap();
        assert!(s.assign_vm_service_uri("u1"));
        assert!(s.assign_vm_service_uri("u1"));
        assert!(!s.assign_vm_service_uri("u2"));
        assert_eq!(l.close().len(), 1);
        assert!(l.close().is_empty());
    }

    #[test]
    fn spec_0023_ca_01_pong_updates_heartbeat_and_latency() {
        let mut l = connected();
        assert!(l.record_pong(1_000_000, 1_004_000));
        assert_eq!(l.last_heartbeat().unwrap().latency_ms(), 4);
        assert_eq!(l.last_contact(), 1_004_000);
    }

    #[test]
    fn spec_0023_ca_02_and_03_silence_makes_unresponsive_and_a_pong_brings_it_back() {
        let mut l = connected();
        l.add_session(IdeDebugSession::new(SessionId("s".into()), "a".into(), None, 0));
        assert!(!l.check_silence(15_000_000, 15_000_000));
        assert!(l.check_silence(15_000_001, 15_000_000));
        assert_eq!(l.state(), IdeLinkState::Unresponsive);
        assert!(!l.check_silence(30_000_000, 15_000_000), "transition happens once");
        assert_eq!(l.session_ids().count(), 1, "sessions go on");
        assert!(l.record_pong(29_000_000, 30_000_000));
        assert_eq!(l.state(), IdeLinkState::Connected);
    }

    #[test]
    fn spec_0023_ca_04_older_pong_does_not_move_the_heartbeat() {
        let mut l = connected();
        assert!(l.record_pong(5_000_000, 5_002_000));
        assert!(!l.record_pong(4_000_000, 6_000_000));
        assert_eq!(l.last_heartbeat(), Some(LinkHeartbeat { sent_at: 5_000_000, received_at: 5_002_000 }));
    }

    #[test]
    fn spec_0023_ca_06_closed_by_user_ends_sessions() {
        let mut l = connected();
        l.add_session(IdeDebugSession::new(SessionId("s".into()), "a".into(), None, 0));
        assert_eq!(l.close_by_user().len(), 1);
        assert!(l.closed_by_user());
        assert_eq!(l.state(), IdeLinkState::Closed);
    }

    #[test]
    fn spec_0023_ca_10_recent_sessions_keep_the_last_twenty() {
        let mut r = RecentIdeSessions::default();
        for i in 0..21 {
            r.add(RecentIdeSession { name: format!("s{i}"), workspace_folder: None, started_at: i, ended_at: i });
        }
        assert_eq!(r.iter().count(), 20);
        assert_eq!(r.iter().next().unwrap().name, "s20");
        assert!(r.iter().all(|s| s.name != "s0"));
    }

    #[test]
    fn spec_0024_ca_01_pubspec_decides_the_project_kind() {
        let flutter = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n  http: ^1.0.0\n";
        assert_eq!(classify_pubspec(Some(flutter)), ProjectKind::Flutter);
        assert_eq!(classify_pubspec(Some("dependencies:\n  flutter: {sdk: flutter}\n")), ProjectKind::Flutter);
        let dart = "name: cli\ndependencies:\n  args: ^2.0.0\ndev_dependencies:\n  flutter:\n    sdk: flutter\n";
        assert_eq!(classify_pubspec(Some(dart)), ProjectKind::Dart);
        assert_eq!(classify_pubspec(Some("name: x\n")), ProjectKind::Dart);
        assert_eq!(classify_pubspec(None), ProjectKind::Other);
    }

    #[test]
    fn spec_0024_ca_02_running_project_cannot_start() {
        let folders = vec!["file:///w/app".to_string()];
        let p = WorkspaceProject::new("l", "file:///w/app", ProjectKind::Flutter, &folders);
        assert_eq!((p.name.as_str(), p.running, p.can_start()), ("app", true, false));
        assert!(WorkspaceProject::new("l", "file:///w/app", ProjectKind::Flutter, &[]).can_start());
        assert!(!WorkspaceProject::new("l", "file:///w/lib", ProjectKind::Dart, &[]).can_start());
    }
}
