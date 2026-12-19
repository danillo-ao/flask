//! Agregado CpuRecording, perfil e árvores de chamadas (SPEC-0005 seção 5).
use crate::shared_kernel::{SessionId, SourceLocation};
use std::collections::HashMap;

/// Microseconds on the VM clock.
pub type Micros = i64;

/// Profiler sampling interval. Value object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SamplingPeriod {
    Low,
    #[default]
    Medium,
    High,
}

impl SamplingPeriod {
    pub const ALL: [SamplingPeriod; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn micros(self) -> Micros {
        match self {
            Self::Low => 1000,
            Self::Medium => 250,
            Self::High => 50,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Baixa (1 ms)",
            Self::Medium => "Média (250 µs)",
            Self::High => "Alta (50 µs)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFunction {
    pub name: String,
    pub kind: String,
    pub resolved_url: String,
    pub location: Option<SourceLocation>,
}

/// Where a function lives, for a stable color (SPEC-0005 section 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Library {
    App,
    Flutter,
    DartSdk,
    Package,
}

impl ProfileFunction {
    // shortcut: `package:<app>/` of the inspected app counts as Package; telling it
    // apart needs the app's package name, which Session does not publish yet.
    pub fn library(&self) -> Library {
        let u = &self.resolved_url;
        if u.starts_with("dart:") {
            Library::DartSdk
        } else if u.starts_with("package:flutter/") || u.starts_with("package:flutter_") {
            Library::Flutter
        } else if u.starts_with("package:") {
            Library::Package
        } else {
            Library::App
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuSample {
    pub timestamp: Micros,
    /// Indices into `CpuProfile::functions`; position 0 is the top frame.
    pub stack: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuProfile {
    pub functions: Vec<ProfileFunction>,
    pub samples: Vec<CpuSample>,
    pub sample_period: Micros,
    pub time_origin: Micros,
    pub time_extent: Micros,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CpuEvent {
    RecordingStarted { session_id: SessionId },
    RecordingStopped { session_id: SessionId },
    ProfileReady { session_id: SessionId },
    RecordingFailed { session_id: SessionId, reason: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordingState {
    #[default]
    Idle,
    Recording,
    Processing,
    Ready,
    Failed,
}

/// One per session; at most one recording at a time.
#[derive(Clone, Debug)]
pub struct CpuRecording {
    session_id: SessionId,
    state: RecordingState,
    period: SamplingPeriod,
    started_at: Option<Micros>,
    stopped_at: Option<Micros>,
    failure: Option<String>,
}

impl CpuRecording {
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            state: RecordingState::Idle,
            period: SamplingPeriod::default(),
            started_at: None,
            stopped_at: None,
            failure: None,
        }
    }

    pub fn state(&self) -> RecordingState {
        self.state
    }

    pub fn period(&self) -> SamplingPeriod {
        self.period
    }

    pub fn started_at(&self) -> Option<Micros> {
        self.started_at
    }

    pub fn stopped_at(&self) -> Option<Micros> {
        self.stopped_at
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, RecordingState::Recording | RecordingState::Processing)
    }

    pub fn set_period(&mut self, period: SamplingPeriod) -> Result<(), String> {
        if self.busy() {
            return Err("O período só muda fora de uma gravação.".into());
        }
        self.period = period;
        Ok(())
    }

    /// Enters `Recording`; the VM start time comes later through [`Self::mark_started`].
    pub fn begin(&mut self) -> Result<(), String> {
        if self.busy() {
            return Err("Já existe uma gravação em andamento.".into());
        }
        (self.state, self.started_at, self.stopped_at, self.failure) = (RecordingState::Recording, None, None, None);
        Ok(())
    }

    pub fn mark_started(&mut self, at: Micros) -> Option<CpuEvent> {
        (self.state == RecordingState::Recording && self.started_at.is_none()).then(|| {
            self.started_at = Some(at);
            CpuEvent::RecordingStarted { session_id: self.session_id.clone() }
        })
    }

    /// Ends the recording and starts processing. `stopped_at` must be after `started_at`.
    pub fn stop(&mut self, stopped_at: Micros) -> Result<CpuEvent, String> {
        let started =
            self.started_at.filter(|_| self.state == RecordingState::Recording).ok_or("Não há gravação em curso.")?;
        if stopped_at <= started {
            return Err("Relógio da VM inconsistente.".into());
        }
        (self.state, self.stopped_at) = (RecordingState::Processing, Some(stopped_at));
        Ok(CpuEvent::RecordingStopped { session_id: self.session_id.clone() })
    }

    pub fn ready(&mut self) -> Option<CpuEvent> {
        (self.state == RecordingState::Processing).then(|| {
            self.state = RecordingState::Ready;
            CpuEvent::ProfileReady { session_id: self.session_id.clone() }
        })
    }

    pub fn fail(&mut self, reason: impl Into<String>) -> Option<CpuEvent> {
        self.busy().then(|| {
            let reason = reason.into();
            (self.state, self.failure) = (RecordingState::Failed, Some(reason.clone()));
            CpuEvent::RecordingFailed { session_id: self.session_id.clone(), reason }
        })
    }
}

/// Node of a call tree; `function` is `None` only for the synthetic root (index 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallNode {
    pub function: Option<usize>,
    pub children: Vec<usize>,
    pub total: Micros,
    pub self_time: Micros,
}

/// Arena of nodes; index 0 is the synthetic root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallTree {
    pub nodes: Vec<CallNode>,
}

impl CallTree {
    fn new() -> Self {
        Self { nodes: vec![CallNode { function: None, children: vec![], total: 0, self_time: 0 }] }
    }

    pub fn root(&self) -> &CallNode {
        &self.nodes[0]
    }

    /// Follows `path` (function indices) from the root.
    pub fn find(&self, path: &[usize]) -> Option<&CallNode> {
        path.iter()
            .try_fold(self.root(), |n, f| n.children.iter().map(|&c| &self.nodes[c]).find(|c| c.function == Some(*f)))
    }
}

/// One rectangle of the flame chart: a function running over `[start, end)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlameRect {
    pub function: usize,
    pub depth: usize,
    pub start: Micros,
    pub end: Micros,
}

pub struct CallTreeBuilder;

impl CallTreeBuilder {
    pub fn top_down(p: &CpuProfile) -> CallTree {
        Self::build(p, true)
    }

    /// Roots are the functions at the top of each sample; children are their callers.
    pub fn bottom_up(p: &CpuProfile) -> CallTree {
        Self::build(p, false)
    }

    // A sample adds `period` once to every node on its path, so a recursive
    // function counts the sample once per node, never twice in the same one.
    fn build(p: &CpuProfile, from_base: bool) -> CallTree {
        let mut tree = CallTree::new();
        let mut index: HashMap<(usize, usize), usize> = HashMap::new();
        for s in p.samples.iter().filter(|s| !s.stack.is_empty()) {
            tree.nodes[0].total += p.sample_period;
            let (mut cur, mut first) = (0, 0);
            let frames: Box<dyn Iterator<Item = &usize>> =
                if from_base { Box::new(s.stack.iter().rev()) } else { Box::new(s.stack.iter()) };
            for &f in frames {
                cur = *index.entry((cur, f)).or_insert_with(|| {
                    tree.nodes.push(CallNode { function: Some(f), children: vec![], total: 0, self_time: 0 });
                    let n = tree.nodes.len() - 1;
                    tree.nodes[cur].children.push(n);
                    n
                });
                tree.nodes[cur].total += p.sample_period;
                if first == 0 {
                    first = cur;
                }
            }
            // The top frame is the last node walked top-down and the first bottom-up.
            let top = if from_base { cur } else { first };
            tree.nodes[top].self_time += p.sample_period;
        }
        tree
    }

    /// Time-axis flame chart: consecutive samples that share a stack prefix merge.
    pub fn flame(p: &CpuProfile) -> Vec<FlameRect> {
        let mut samples: Vec<&CpuSample> = p.samples.iter().filter(|s| !s.stack.is_empty()).collect();
        samples.sort_by_key(|s| s.timestamp);
        let mut out = Vec::new();
        let mut open: Vec<(usize, Micros)> = vec![]; // (function, start), base first
        let close = |open: &mut Vec<(usize, Micros)>, keep: usize, at: Micros, out: &mut Vec<FlameRect>| {
            while open.len() > keep {
                let depth = open.len() - 1;
                let (function, start) = open.pop().expect("non-empty");
                out.push(FlameRect { function, depth, start, end: at });
            }
        };
        for s in &samples {
            let path: Vec<usize> = s.stack.iter().rev().copied().collect();
            let common = open.iter().zip(&path).take_while(|((f, _), g)| f == *g).count();
            close(&mut open, common, s.timestamp, &mut out);
            open.extend(path[common..].iter().map(|&f| (f, s.timestamp)));
        }
        if let Some(last) = samples.last() {
            close(&mut open, 0, last.timestamp + p.sample_period, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: usize = 0;
    const A: usize = 1;
    const B: usize = 2;

    fn function(name: &str) -> ProfileFunction {
        ProfileFunction {
            name: name.into(),
            kind: "Regular".into(),
            resolved_url: "file:///app.dart".into(),
            location: None,
        }
    }

    fn profile(stacks: &[&[usize]]) -> CpuProfile {
        CpuProfile {
            functions: ["main", "A", "B"].map(function).to_vec(),
            samples: stacks
                .iter()
                .enumerate()
                .map(|(i, s)| CpuSample { timestamp: i as i64 * 250, stack: s.to_vec() })
                .collect(),
            sample_period: 250,
            time_origin: 0,
            time_extent: 1000,
        }
    }

    #[test]
    fn spec_0005_ca_01_top_down_times() {
        let t = CallTreeBuilder::top_down(&profile(&[&[A, MAIN], &[A, MAIN], &[B, MAIN]]));
        let main = t.find(&[MAIN]).unwrap();
        assert_eq!((main.total, main.self_time), (750, 0));
        let a = t.find(&[MAIN, A]).unwrap();
        assert_eq!((a.total, a.self_time), (500, 500));
        assert_eq!(t.find(&[MAIN, B]).unwrap().total, 250);
    }

    #[test]
    fn spec_0005_ca_02_bottom_up_roots_have_callers_as_children() {
        let t = CallTreeBuilder::bottom_up(&profile(&[&[A, MAIN], &[A, MAIN], &[B, MAIN]]));
        let roots: Vec<_> =
            t.root().children.iter().map(|&c| (t.nodes[c].function.unwrap(), t.nodes[c].total)).collect();
        assert_eq!(roots, [(A, 500), (B, 250)]);
        assert_eq!(t.find(&[A, MAIN]).unwrap().total, 500);
        assert_eq!(t.find(&[B, MAIN]).unwrap().total, 250);
        assert_eq!(t.find(&[A]).unwrap().self_time, 500);
    }

    #[test]
    fn spec_0005_ca_03_recursion_counts_a_sample_once() {
        let t = CallTreeBuilder::bottom_up(&profile(&[&[A, A, MAIN]]));
        assert_eq!(t.root().children.len(), 1);
        assert_eq!(t.find(&[A]).unwrap().total, 250);
    }

    #[test]
    fn spec_0005_ca_07_period_is_locked_while_recording() {
        let mut r = CpuRecording::new(SessionId("s".into()));
        r.set_period(SamplingPeriod::High).unwrap();
        r.begin().unwrap();
        assert!(r.set_period(SamplingPeriod::Low).is_err());
        assert!(r.begin().is_err());
        assert_eq!(r.period(), SamplingPeriod::High);
    }

    #[test]
    fn recording_lifecycle_and_invariants() {
        let mut r = CpuRecording::new(SessionId("s".into()));
        r.begin().unwrap();
        assert!(r.stop(10).is_err()); // not marked started yet
        r.mark_started(100);
        assert!(r.stop(100).is_err()); // stoppedAt must be after startedAt
        r.stop(200).unwrap();
        assert!(r.ready().is_some());
        assert!(r.fail("x").is_none()); // ready is not failable
        r.begin().unwrap(); // a new recording clears the old one
        assert_eq!((r.started_at(), r.stopped_at()), (None, None));
        assert!(r.fail("isolate reiniciado").is_some());
        assert_eq!(r.failure(), Some("isolate reiniciado"));
        r.set_period(SamplingPeriod::Low).unwrap();
    }

    #[test]
    fn flame_merges_consecutive_samples() {
        let f = CallTreeBuilder::flame(&profile(&[&[A, MAIN], &[A, MAIN], &[B, MAIN]]));
        let main = f.iter().find(|r| r.function == MAIN).unwrap();
        assert_eq!((main.depth, main.start, main.end), (0, 0, 750));
        let a = f.iter().find(|r| r.function == A).unwrap();
        assert_eq!((a.depth, a.start, a.end), (1, 0, 500));
        assert_eq!(f.len(), 3);
    }

    #[test]
    fn builds_100k_samples_fast() {
        let stacks: Vec<Vec<usize>> =
            (0..100_000).map(|i| (0..20).map(|d| (i / (d + 1)) % 7 + d * 7).collect()).collect();
        let p = CpuProfile {
            functions: (0..200).map(|i| function(&format!("f{i}"))).collect(),
            samples: stacks
                .into_iter()
                .enumerate()
                .map(|(i, stack)| CpuSample { timestamp: i as i64 * 50, stack })
                .collect(),
            sample_period: 50,
            ..Default::default()
        };
        let t = std::time::Instant::now();
        CallTreeBuilder::top_down(&p);
        CallTreeBuilder::bottom_up(&p);
        CallTreeBuilder::flame(&p);
        // The 1 s budget (SPEC-0005 section 9) is for release builds; debug is ~6x slower.
        let limit = if cfg!(debug_assertions) { 10 } else { 1 };
        assert!(t.elapsed() < std::time::Duration::from_secs(limit), "{:?}", t.elapsed());
    }
}
