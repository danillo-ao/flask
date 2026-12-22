//! Agregado DebugSession (glossário: Sessão de debug). Rust puro: sem I/O.
use crate::shared_kernel::{IsolateRef, SessionId};
use std::collections::HashMap;

/// Build mode of the target app. Release builds expose no VM Service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildMode {
    Debug,
    Profile,
}

/// Registered only in debug builds (SPEC-0002 section 7, step 6).
pub const DEBUG_EXTENSION: &str = "ext.flutter.debugPaint";

/// Events published by Session.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    Discovered {
        session_id: SessionId,
        name: String,
    },
    Connected {
        session_id: SessionId,
        build_mode: BuildMode,
        main_isolate: IsolateRef,
    },
    ConnectionFailed {
        session_id: SessionId,
        reason: String,
    },
    IsolateStarted {
        session_id: SessionId,
        isolate: IsolateRef,
    },
    IsolateExited {
        session_id: SessionId,
        isolate: IsolateRef,
    },
    IsolateReloaded {
        session_id: SessionId,
        isolate: IsolateRef,
    },
    MainIsolateChanged {
        session_id: SessionId,
        previous: Option<IsolateRef>,
        current: IsolateRef,
    },
    /// SPEC-0019: a session connected as `profile` turned out to be `debug`.
    BuildModeChanged {
        session_id: SessionId,
        build_mode: BuildMode,
    },
    /// SPEC-0026: after the handshake, and again when the Flutter version arrives.
    TargetResolved {
        session_id: SessionId,
        target: SessionTarget,
    },
    Disconnected {
        session_id: SessionId,
    },
}

/// Device and platform the app runs on, with its Dart and Flutter versions
/// (glossary: Alvo da sessão). Each field is set at most once; blanks stay absent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionTarget {
    pub device_name: Option<String>,
    /// `android`, `ios`, `macos`, `linux`, `windows`, `fuchsia`.
    pub operating_system: Option<String>,
    /// Number only, as `3.5.0`.
    pub dart_version: Option<String>,
    pub flutter_version: Option<String>,
}

fn set_once(field: &mut Option<String>, value: Option<&str>) -> bool {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else { return false };
    if field.is_some() {
        return false;
    }
    *field = Some(v.to_string());
    true
}

/// `getVM.version` is "3.5.0 (stable) (Tue Jul 30 …) on \"macos_arm64\"": keep the number.
pub fn dart_version_number(raw: &str) -> Option<&str> {
    raw.split_whitespace().next()
}

/// VM Service address, normalized to `ws(s)://host[:port]/<auth>/ws`.
/// Only local hosts are accepted (SPEC-0002 section 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmServiceUri(String);

impl VmServiceUri {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        use url::Host;
        let invalid = || "URI inválida".to_string();
        let uri = url::Url::parse(raw.trim()).map_err(|_| invalid())?;
        let scheme = match uri.scheme() {
            "ws" | "http" => "ws",
            "wss" | "https" => "wss",
            _ => return Err(invalid()),
        };
        let host = match uri.host() {
            Some(Host::Ipv4(a)) if a.octets() == [127, 0, 0, 1] => a.to_string(),
            Some(Host::Ipv6(a)) if a.is_loopback() => format!("[{a}]"),
            Some(Host::Domain("localhost")) => "localhost".to_string(),
            Some(_) => return Err("host não local".to_string()),
            None => return Err(invalid()),
        };
        let path = uri.path().trim_end_matches('/');
        let ws_path = if path.ends_with("/ws") { path.to_string() } else { format!("{path}/ws") };
        let port = uri.port().map(|p| format!(":{p}")).unwrap_or_default();
        Ok(Self(format!("{scheme}://{host}{port}{ws_path}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugSessionState {
    Discovered,
    Connecting,
    Connected,
    Failed,
    Disconnected,
}

/// Aggregate. Every transition returns the events it caused; an illegal
/// transition changes nothing and returns no events. `Disconnected` is terminal.
#[derive(Debug)]
pub struct DebugSession {
    pub session_id: SessionId,
    pub name: String,
    pub workspace_folder: Option<String>,
    state: DebugSessionState,
    uri: Option<VmServiceUri>,
    build_mode: Option<BuildMode>,
    protocol_version: Option<String>,
    failure_reason: Option<String>,
    main: Option<IsolateRef>,
    target: SessionTarget,
    isolates: HashMap<String, IsolateRef>,
    // Start order; the fallback main isolate is the first non-system to start.
    order: Vec<String>,
}

impl DebugSession {
    pub fn new(session_id: SessionId, name: String, workspace_folder: Option<String>) -> Self {
        Self {
            session_id,
            name,
            workspace_folder,
            state: DebugSessionState::Discovered,
            uri: None,
            build_mode: None,
            protocol_version: None,
            failure_reason: None,
            main: None,
            target: SessionTarget::default(),
            isolates: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub fn state(&self) -> DebugSessionState {
        self.state
    }
    pub fn uri(&self) -> Option<&VmServiceUri> {
        self.uri.as_ref()
    }
    pub fn build_mode(&self) -> Option<BuildMode> {
        self.build_mode
    }
    pub fn protocol_version(&self) -> Option<&str> {
        self.protocol_version.as_deref()
    }
    pub fn failure_reason(&self) -> Option<&str> {
        self.failure_reason.as_deref()
    }
    pub fn main_isolate(&self) -> Option<&IsolateRef> {
        self.main.as_ref()
    }
    pub fn target(&self) -> &SessionTarget {
        &self.target
    }

    /// Device name from the IDE; set once.
    pub fn set_device_name(&mut self, name: Option<&str>) {
        set_once(&mut self.target.device_name, name);
    }

    /// Platform and Dart version from `getVM`, right after `connect`.
    pub fn resolve_vm(&mut self, operating_system: Option<&str>, raw_dart_version: Option<&str>) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connected {
            return vec![];
        }
        set_once(&mut self.target.operating_system, operating_system);
        set_once(&mut self.target.dart_version, raw_dart_version.and_then(dart_version_number));
        vec![SessionEvent::TargetResolved { session_id: self.session_id.clone(), target: self.target.clone() }]
    }

    /// The `flutterVersion` service answered; no event when nothing changed.
    pub fn resolve_flutter_version(&mut self, version: &str) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connected || !set_once(&mut self.target.flutter_version, Some(version)) {
            return vec![];
        }
        vec![SessionEvent::TargetResolved { session_id: self.session_id.clone(), target: self.target.clone() }]
    }
    /// Isolates in start order.
    pub fn isolates(&self) -> Vec<IsolateRef> {
        self.order.iter().filter_map(|id| self.isolates.get(id).cloned()).collect()
    }

    /// Main isolate = non-system isolate named `main`, else the first one.
    pub fn pick_main(isolates: &[IsolateRef]) -> Option<&IsolateRef> {
        isolates.iter().find(|i| i.name == "main").or_else(|| isolates.first())
    }

    pub fn discovered(&self) -> SessionEvent {
        SessionEvent::Discovered { session_id: self.session_id.clone(), name: self.name.clone() }
    }

    pub fn start_connecting(&mut self, uri: VmServiceUri) {
        if self.state != DebugSessionState::Discovered {
            return;
        }
        self.uri = Some(uri);
        self.state = DebugSessionState::Connecting;
    }

    pub fn fail(&mut self, reason: String) -> Vec<SessionEvent> {
        if !matches!(self.state, DebugSessionState::Discovered | DebugSessionState::Connecting) {
            return vec![];
        }
        self.state = DebugSessionState::Failed;
        self.failure_reason = Some(reason.clone());
        vec![SessionEvent::ConnectionFailed { session_id: self.session_id.clone(), reason }]
    }

    /// `isolates` must be non-empty (the caller fails the session otherwise).
    pub fn connect(
        &mut self,
        protocol_version: String,
        isolates: Vec<IsolateRef>,
        build_mode: BuildMode,
    ) -> Vec<SessionEvent> {
        let Some(main) = Self::pick_main(&isolates).cloned() else { return vec![] };
        if self.state != DebugSessionState::Connecting {
            return vec![];
        }
        self.state = DebugSessionState::Connected;
        self.protocol_version = Some(protocol_version);
        self.build_mode = Some(build_mode);
        for i in isolates {
            self.order.push(i.id.clone());
            self.isolates.insert(i.id.clone(), i);
        }
        self.main = Some(main.clone());
        vec![SessionEvent::Connected { session_id: self.session_id.clone(), build_mode, main_isolate: main }]
    }

    pub fn isolate_started(&mut self, isolate: IsolateRef) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connected || self.isolates.contains_key(&isolate.id) {
            return vec![];
        }
        self.isolates.insert(isolate.id.clone(), isolate.clone());
        self.order.push(isolate.id.clone());
        let mut events =
            vec![SessionEvent::IsolateStarted { session_id: self.session_id.clone(), isolate: isolate.clone() }];
        let previous = self.main.clone();
        if previous.as_ref().is_none_or(|p| isolate.name == "main" && p.name != "main") {
            self.main = Some(isolate.clone());
            events.push(SessionEvent::MainIsolateChanged {
                session_id: self.session_id.clone(),
                previous,
                current: isolate,
            });
        }
        events
    }

    pub fn isolate_exited(&mut self, isolate_id: &str) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connected {
            return vec![];
        }
        let Some(gone) = self.isolates.remove(isolate_id) else { return vec![] };
        self.order.retain(|id| id != isolate_id);
        let mut events =
            vec![SessionEvent::IsolateExited { session_id: self.session_id.clone(), isolate: gone.clone() }];
        if self.main.as_ref().is_some_and(|m| m.id == isolate_id) {
            // No main until the restarted isolate shows up; no event for "none".
            self.main = Self::pick_main(&self.isolates()).cloned();
            if let Some(current) = self.main.clone() {
                events.push(SessionEvent::MainIsolateChanged {
                    session_id: self.session_id.clone(),
                    previous: Some(gone),
                    current,
                });
            }
        }
        events
    }

    pub fn isolate_reloaded(&self, isolate_id: &str) -> Vec<SessionEvent> {
        match self.isolates.get(isolate_id) {
            Some(isolate) if self.state == DebugSessionState::Connected => {
                vec![SessionEvent::IsolateReloaded { session_id: self.session_id.clone(), isolate: isolate.clone() }]
            }
            _ => vec![],
        }
    }

    /// SPEC-0019: the framework registered a service extension after the handshake.
    /// Only `ext.flutter.debugPaint` on the main isolate of a `profile` session matters.
    pub fn service_extension_added(&mut self, isolate_id: &str, extension: &str) -> Vec<SessionEvent> {
        let on_main = self.main.as_ref().is_some_and(|m| m.id == isolate_id);
        if self.state != DebugSessionState::Connected
            || self.build_mode != Some(BuildMode::Profile)
            || !on_main
            || extension != DEBUG_EXTENSION
        {
            return vec![];
        }
        self.build_mode = Some(BuildMode::Debug);
        vec![SessionEvent::BuildModeChanged { session_id: self.session_id.clone(), build_mode: BuildMode::Debug }]
    }

    pub fn disconnect(&mut self) -> Vec<SessionEvent> {
        if self.state == DebugSessionState::Disconnected {
            return vec![];
        }
        self.state = DebugSessionState::Disconnected;
        vec![SessionEvent::Disconnected { session_id: self.session_id.clone() }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(id: &str, name: &str) -> IsolateRef {
        IsolateRef { id: id.into(), name: name.into() }
    }
    fn connected() -> DebugSession {
        connected_as(BuildMode::Debug)
    }
    fn connected_as(mode: BuildMode) -> DebugSession {
        let mut s = DebugSession::new(SessionId("s".into()), "app".into(), None);
        s.start_connecting(VmServiceUri::parse("http://127.0.0.1:1/x=/").unwrap());
        s.connect("4.0".into(), vec![iso("1", "main")], mode);
        s
    }

    #[test]
    fn spec_0019_ca_01_debug_paint_on_main_turns_profile_into_debug() {
        let mut s = connected_as(BuildMode::Profile);
        let ev = s.service_extension_added("1", DEBUG_EXTENSION);
        assert_eq!(
            ev,
            vec![SessionEvent::BuildModeChanged { session_id: SessionId("s".into()), build_mode: BuildMode::Debug }]
        );
        assert_eq!(s.build_mode(), Some(BuildMode::Debug));
    }

    #[test]
    fn spec_0019_ca_02_other_extension_or_isolate_changes_nothing() {
        let mut s = connected_as(BuildMode::Profile);
        s.isolate_started(iso("2", "worker"));
        assert!(s.service_extension_added("1", "ext.flutter.inspector.show").is_empty());
        assert!(s.service_extension_added("2", DEBUG_EXTENSION).is_empty());
        assert_eq!(s.build_mode(), Some(BuildMode::Profile));
    }

    #[test]
    fn spec_0019_ca_03_debug_session_publishes_nothing() {
        let mut s = connected();
        assert!(s.service_extension_added("1", DEBUG_EXTENSION).is_empty());
        let mut gone = connected_as(BuildMode::Profile);
        gone.disconnect();
        assert!(gone.service_extension_added("1", DEBUG_EXTENSION).is_empty());
    }

    #[test]
    fn uri_is_normalized() {
        let u = |s| VmServiceUri::parse(s).map(|u| u.0);
        assert_eq!(u("http://127.0.0.1:5000/abc=/"), Ok("ws://127.0.0.1:5000/abc=/ws".into()));
        assert_eq!(u("ws://localhost:1/a/ws"), Ok("ws://localhost:1/a/ws".into()));
        assert_eq!(u("https://[::1]:2/t"), Ok("wss://[::1]:2/t/ws".into()));
    }

    #[test]
    fn uri_rejects_remote_hosts_and_garbage() {
        assert_eq!(VmServiceUri::parse("http://example.com/a"), Err("host não local".into()));
        assert_eq!(VmServiceUri::parse("ftp://127.0.0.1/a"), Err("URI inválida".into()));
        assert_eq!(VmServiceUri::parse("???"), Err("URI inválida".into()));
    }

    #[test]
    fn main_is_isolate_named_main_else_first() {
        let list = [iso("1", "worker"), iso("2", "main")];
        assert_eq!(DebugSession::pick_main(&list).unwrap().id, "2");
        assert_eq!(DebugSession::pick_main(&list[..1]).unwrap().id, "1");
    }

    #[test]
    fn hot_restart_swaps_main_isolate() {
        let mut s = connected();
        let ev = s.isolate_exited("1");
        assert!(matches!(ev.as_slice(), [SessionEvent::IsolateExited { .. }]));
        assert!(s.main_isolate().is_none());
        let ev = s.isolate_started(iso("2", "main"));
        assert!(matches!(ev.last(), Some(SessionEvent::MainIsolateChanged { previous: None, .. })));
        assert_eq!(s.main_isolate().unwrap().id, "2");
    }

    #[test]
    fn illegal_transitions_do_nothing() {
        let mut s = DebugSession::new(SessionId("s".into()), "a".into(), None);
        assert!(s.connect("4.0".into(), vec![iso("1", "main")], BuildMode::Debug).is_empty());
        assert!(s.disconnect().len() == 1 && s.disconnect().is_empty());
        assert!(s.fail("x".into()).is_empty());
    }

    #[test]
    fn spec_0002_ca_01_and_02_uri_rules() {
        assert_eq!(VmServiceUri::parse("http://192.168.0.10:5000/x=/"), Err("host não local".into()));
        let a = VmServiceUri::parse("http://127.0.0.1:5000/abc=/").unwrap();
        let b = VmServiceUri::parse("ws://127.0.0.1:5000/abc=/ws").unwrap();
        assert_eq!((a.as_str(), a == b), ("ws://127.0.0.1:5000/abc=/ws", true));
    }

    #[test]
    fn spec_0026_ca_03_dart_version_keeps_only_the_number() {
        let mut s = connected();
        let ev =
            s.resolve_vm(Some("android"), Some("3.5.0 (stable) (Tue Jul 30 15:34:06 2024 +0000) on \"android_arm64\""));
        assert_eq!(ev.len(), 1);
        assert_eq!(s.target().dart_version.as_deref(), Some("3.5.0"));
        assert_eq!(s.target().operating_system.as_deref(), Some("android"));
    }

    #[test]
    fn spec_0026_fields_are_set_once_and_blanks_stay_absent() {
        let mut s = connected();
        s.set_device_name(Some("  "));
        s.set_device_name(Some("Pixel 8"));
        s.set_device_name(Some("iPhone"));
        assert_eq!(s.target().device_name.as_deref(), Some("Pixel 8"));
        assert_eq!(s.resolve_flutter_version("3.24.0").len(), 1);
        assert!(s.resolve_flutter_version("3.24.0").is_empty());
        assert!(s.resolve_flutter_version("9.9.9").is_empty());
        assert_eq!(s.target().flutter_version.as_deref(), Some("3.24.0"));
    }
}
