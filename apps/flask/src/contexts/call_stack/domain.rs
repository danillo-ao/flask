//! Domínio do call stack de isolates pausados (SPEC-0017). Rust puro: sem relógio, sem I/O.
//! O Flask só observa pausas: pausar, retomar e avançar pertencem ao VS Code.
use crate::shared_kernel::{IsolateRef, SessionId, SourceLocation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseReason {
    Breakpoint,
    Exception,
    Interrupted,
    Start,
    Exit,
    PostRequest,
}

impl PauseReason {
    /// From a `Debug` event or `pauseEvent` kind; `None` for `Resume` and the rest.
    pub fn from_event_kind(kind: &str) -> Option<Self> {
        Some(match kind {
            "PauseBreakpoint" => Self::Breakpoint,
            "PauseException" => Self::Exception,
            "PauseInterrupted" => Self::Interrupted,
            "PauseStart" => Self::Start,
            "PauseExit" => Self::Exit,
            "PausePostRequest" => Self::PostRequest,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Breakpoint => "breakpoint",
            Self::Exception => "exceção",
            Self::Interrupted => "interrompido",
            Self::Start => "início",
            Self::Exit => "saída",
            Self::PostRequest => "após requisição",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Regular,
    AsyncSuspensionMarker,
    AsyncCausal,
}

impl FrameKind {
    pub fn from_vm(kind: &str) -> Self {
        match kind {
            "AsyncSuspensionMarker" => Self::AsyncSuspensionMarker,
            "AsyncCausal" => Self::AsyncCausal,
            _ => Self::Regular,
        }
    }
}

/// A variable or a field of an expanded object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub display: String,
    /// Present when the value can be expanded.
    pub object_id: Option<String>,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackFrameView {
    pub index: usize,
    pub kind: FrameKind,
    pub function_name: String,
    pub location: Option<SourceLocation>,
    /// Code of the app's own package (SDK and other packages are dimmed).
    pub local: bool,
    pub variables: Vec<Variable>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallStack {
    pub frames: Vec<StackFrameView>,
    pub truncated: bool,
}

/// The causal async chain when the VM gives one, the synchronous frames otherwise (CA-02).
pub fn choose_frames(frames: Vec<StackFrameView>, async_causal: Option<Vec<StackFrameView>>) -> Vec<StackFrameView> {
    async_causal.filter(|f| !f.is_empty()).unwrap_or(frames)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallStackEvent {
    IsolatePaused { session_id: SessionId, isolate_id: String, reason: PauseReason },
    CallStackLoaded { session_id: SessionId, isolate_id: String, frames: usize },
    IsolateResumed { session_id: SessionId, isolate_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PausedIsolate {
    pub isolate: IsolateRef,
    pub reason: PauseReason,
    pub exception: Option<Variable>,
    pub stack: Option<CallStack>,
    pub failure: Option<String>,
    /// Which pause this is; a stack asked for an earlier pause is stale.
    generation: u64,
}

/// The paused isolates of one session, in pause order, and the selection.
#[derive(Debug, Default)]
pub struct PausedIsolates {
    session_id: Option<SessionId>,
    paused: Vec<PausedIsolate>,
    selected: Option<(String, usize)>,
    generations: u64,
}

impl PausedIsolates {
    pub fn new(session_id: SessionId) -> Self {
        Self { session_id: Some(session_id), ..Self::default() }
    }

    fn sid(&self) -> SessionId {
        self.session_id.clone().unwrap_or(SessionId(String::new()))
    }

    pub fn paused(&self) -> &[PausedIsolate] {
        &self.paused
    }

    pub fn selected(&self) -> Option<(&str, usize)> {
        self.selected.as_ref().map(|(i, f)| (i.as_str(), *f))
    }

    pub fn is_paused(&self, isolate_id: &str) -> bool {
        self.paused.iter().any(|p| p.isolate.id == isolate_id)
    }

    /// Registers a pause; the generation tells the matching stack apart. The last pause is selected.
    /// `None` when the isolate is already paused: one pause asks for one stack (SPEC-0017 section 9).
    pub fn pause(
        &mut self,
        isolate: IsolateRef,
        reason: PauseReason,
        exception: Option<Variable>,
    ) -> Option<(u64, CallStackEvent)> {
        if self.is_paused(&isolate.id) {
            return None;
        }
        self.generations += 1;
        let generation = self.generations;
        let event = CallStackEvent::IsolatePaused { session_id: self.sid(), isolate_id: isolate.id.clone(), reason };
        self.selected = Some((isolate.id.clone(), 0));
        self.paused.push(PausedIsolate { isolate, reason, exception, stack: None, failure: None, generation });
        Some((generation, event))
    }

    pub fn stack_failed(&mut self, isolate_id: &str, generation: u64, failure: String) {
        if let Some(p) = self.paused.iter_mut().find(|p| p.isolate.id == isolate_id && p.generation == generation) {
            p.failure = Some(failure);
        }
    }

    /// Keeps the stack only if the isolate is still in the same pause (CA-04).
    pub fn stack_loaded(&mut self, isolate_id: &str, generation: u64, stack: CallStack) -> Option<CallStackEvent> {
        let p = self.paused.iter_mut().find(|p| p.isolate.id == isolate_id && p.generation == generation)?;
        let frames = stack.frames.len();
        // Select the first real frame, not an async gap.
        let first = stack.frames.iter().position(|f| f.kind != FrameKind::AsyncSuspensionMarker).unwrap_or(0);
        p.stack = Some(stack);
        if self.selected.as_ref().is_some_and(|(i, _)| i == isolate_id) {
            self.selected = Some((isolate_id.to_string(), first));
        }
        Some(CallStackEvent::CallStackLoaded { session_id: self.sid(), isolate_id: isolate_id.to_string(), frames })
    }

    /// `Resume`, isolate exit, or a `getStack` that found it running (CA-05).
    pub fn resume(&mut self, isolate_id: &str) -> Option<CallStackEvent> {
        let before = self.paused.len();
        self.paused.retain(|p| p.isolate.id != isolate_id);
        if self.paused.len() == before {
            return None;
        }
        if self.selected.as_ref().is_some_and(|(i, _)| i == isolate_id) {
            self.selected = self.paused.last().map(|p| (p.isolate.id.clone(), 0));
        }
        Some(CallStackEvent::IsolateResumed { session_id: self.sid(), isolate_id: isolate_id.to_string() })
    }

    pub fn select(&mut self, isolate_id: &str, frame: usize) {
        if self.is_paused(isolate_id) {
            self.selected = Some((isolate_id.to_string(), frame));
        }
    }

    pub fn clear(&mut self) -> Vec<CallStackEvent> {
        let ids: Vec<String> = self.paused.iter().map(|p| p.isolate.id.clone()).collect();
        ids.iter().filter_map(|i| self.resume(i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(id: &str) -> IsolateRef {
        IsolateRef { id: id.into(), name: "main".into() }
    }

    fn frame(index: usize, kind: FrameKind) -> StackFrameView {
        StackFrameView {
            index,
            kind,
            function_name: format!("f{index}"),
            location: None,
            local: true,
            variables: vec![],
        }
    }

    #[test]
    fn spec_0017_ca_02_async_causal_frames_win_over_frames() {
        let shown = choose_frames(
            vec![frame(0, FrameKind::Regular)],
            Some(vec![frame(0, FrameKind::AsyncCausal), frame(1, FrameKind::AsyncCausal)]),
        );
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|f| f.kind == FrameKind::AsyncCausal));
        assert_eq!(choose_frames(vec![frame(0, FrameKind::Regular)], None).len(), 1);
    }

    #[test]
    fn spec_0017_ca_03_suspension_marker_kind() {
        assert_eq!(FrameKind::from_vm("AsyncSuspensionMarker"), FrameKind::AsyncSuspensionMarker);
    }

    #[test]
    fn spec_0017_ca_04_stack_of_an_earlier_pause_is_dropped() {
        let mut p = PausedIsolates::new(SessionId("s".into()));
        let (generation, _) = p.pause(iso("i1"), PauseReason::Breakpoint, None).unwrap();
        assert!(p.pause(iso("i1"), PauseReason::Interrupted, None).is_none(), "already paused");
        assert!(p.resume("i1").is_some());
        assert!(p.stack_loaded("i1", generation, CallStack::default()).is_none());
        assert!(!p.is_paused("i1"));
        // A new pause of the same isolate does not take the old answer either.
        let (g2, _) = p.pause(iso("i1"), PauseReason::Breakpoint, None).unwrap();
        assert!(p.stack_loaded("i1", generation, CallStack::default()).is_none());
        assert!(p.stack_loaded("i1", g2, CallStack::default()).is_some());
    }

    #[test]
    fn selection_follows_the_last_pause_and_skips_async_gaps() {
        let mut p = PausedIsolates::new(SessionId("s".into()));
        p.pause(iso("i1"), PauseReason::Breakpoint, None);
        let (g, _) = p.pause(iso("i2"), PauseReason::Exception, None).unwrap();
        let stack = CallStack {
            frames: vec![frame(0, FrameKind::AsyncSuspensionMarker), frame(1, FrameKind::AsyncCausal)],
            truncated: false,
        };
        p.stack_loaded("i2", g, stack);
        assert_eq!(p.selected(), Some(("i2", 1)));
        p.resume("i2");
        assert_eq!(p.selected(), Some(("i1", 0)));
        assert_eq!(PauseReason::from_event_kind("Resume"), None);
    }
}
