//! Agregados da Bridge (SPEC-0001): enlace com uma janela do IDE e suas sessões.
use crate::shared_kernel::{SessionId, SourceLocation};
use std::collections::HashMap;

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
}

#[derive(Debug)]
pub struct IdeDebugSession {
    pub session_id: SessionId,
    pub name: String,
    pub workspace_folder: Option<String>,
    vm_service_uri: Option<String>,
}

impl IdeDebugSession {
    pub fn new(session_id: SessionId, name: String, workspace_folder: Option<String>) -> Self {
        Self { session_id, name, workspace_folder, vm_service_uri: None }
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
}

#[derive(Debug)]
pub struct IdeLink {
    pub link_id: String,
    pub ide_name: String,
    pub ide_version: String,
    pub workspace_folders: Vec<String>,
    state: IdeLinkState,
    sessions: HashMap<SessionId, IdeDebugSession>,
}

impl IdeLink {
    pub fn new(link_id: String) -> Self {
        Self {
            link_id,
            ide_name: String::new(),
            ide_version: String::new(),
            workspace_folders: vec![],
            state: IdeLinkState::Authenticating,
            sessions: HashMap::new(),
        }
    }

    pub fn state(&self) -> IdeLinkState {
        self.state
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
        self.state = IdeLinkState::Connected;
        HelloOutcome::Accepted
    }

    pub fn session_mut(&mut self, id: &SessionId) -> Option<&mut IdeDebugSession> {
        self.sessions.get_mut(id)
    }

    /// Returns false if the link is not connected or the id is already present.
    pub fn add_session(&mut self, session: IdeDebugSession) -> bool {
        if self.state != IdeLinkState::Connected || self.sessions.contains_key(&session.session_id) {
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
        }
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
        assert!(!l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None)));
        l.authenticate(hello("t", 1), "t", 1);
        assert!(l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None)));
        assert!(!l.add_session(IdeDebugSession::new(id.clone(), "a".into(), None)));
        let s = l.session_mut(&id).unwrap();
        assert!(s.assign_vm_service_uri("u1"));
        assert!(s.assign_vm_service_uri("u1"));
        assert!(!s.assign_vm_service_uri("u2"));
        assert_eq!(l.close().len(), 1);
        assert!(l.close().is_empty());
    }
}
