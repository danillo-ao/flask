//! Domínio de performance de frames (SPEC-0007). Rust puro: sem relógio, sem I/O.
use crate::shared_kernel::SessionId;
use std::collections::VecDeque;

/// Microseconds, on the timeline clock of the app.
pub type Micros = i64;

/// Frames kept per session (SPEC-0007 section 5).
pub const MAX_FRAMES: usize = 3_600;

/// Display refresh rate in Hz; always > 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefreshRate(f64);

impl RefreshRate {
    pub const DEFAULT: Self = Self(60.0);

    pub fn new(hz: f64) -> Option<Self> {
        (hz.is_finite() && hz > 0.0).then_some(Self(hz))
    }

    pub fn hz(self) -> f64 {
        self.0
    }

    pub fn frame_budget(self) -> Micros {
        (1_000_000.0 / self.0).round() as Micros
    }
}

impl Default for RefreshRate {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameTiming {
    pub number: i64,
    pub start_time: Micros,
    pub elapsed: Micros,
    pub build: Micros,
    pub raster: Micros,
    pub vsync_overhead: Micros,
}

impl FrameTiming {
    pub fn is_jank(&self, rate: RefreshRate) -> bool {
        let budget = rate.frame_budget();
        self.build > budget || self.raster > budget
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PerformanceEvent {
    FrameRecorded { session_id: SessionId, frame: FrameTiming },
    RefreshRateDetected { session_id: SessionId, rate: RefreshRate },
}

/// Aggregates over the retained frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    pub count: usize,
    pub jank_count: usize,
    pub jank_percent: f64,
    pub avg_build: Micros,
    pub avg_raster: Micros,
    pub p90_build: Micros,
    pub p90_raster: Micros,
}

/// The frames of one session.
pub struct FrameTimeline {
    session_id: SessionId,
    refresh_rate: RefreshRate,
    frames: VecDeque<FrameTiming>,
    paused: bool,
    /// Frames ever appended (replacements excluded); gives each retained frame a stable position.
    appended: u64,
}

impl FrameTimeline {
    pub fn new(session_id: SessionId) -> Self {
        Self { session_id, refresh_rate: RefreshRate::DEFAULT, frames: VecDeque::new(), paused: false, appended: 0 }
    }

    /// `None` while paused: the frame is discarded (SPEC-0007 CA-11).
    pub fn record(&mut self, frame: FrameTiming) -> Option<PerformanceEvent> {
        if self.paused {
            return None;
        }
        // A repeated number replaces the earlier frame (CA-04).
        if let Some(old) = self.frames.iter_mut().rev().find(|f| f.number == frame.number) {
            *old = frame.clone();
        } else {
            self.frames.push_back(frame.clone());
            self.appended += 1;
            while self.frames.len() > MAX_FRAMES {
                self.frames.pop_front();
            }
        }
        Some(PerformanceEvent::FrameRecorded { session_id: self.session_id.clone(), frame })
    }

    pub fn set_refresh_rate(&mut self, rate: RefreshRate) -> PerformanceEvent {
        self.refresh_rate = rate;
        PerformanceEvent::RefreshRateDetected { session_id: self.session_id.clone(), rate }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn refresh_rate(&self) -> RefreshRate {
        self.refresh_rate
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Sequence number of the oldest retained frame; the i-th retained frame is `first_seq() + i`.
    /// It only grows, so a chart can place frames without them shifting when old ones leave.
    pub fn first_seq(&self) -> u64 {
        self.appended - self.frames.len() as u64
    }

    pub fn frames(&self) -> Vec<FrameTiming> {
        self.frames.iter().cloned().collect()
    }

    pub fn find(&self, number: i64) -> Option<&FrameTiming> {
        self.frames.iter().find(|f| f.number == number)
    }

    pub fn stats(&self) -> FrameStats {
        let count = self.frames.len();
        if count == 0 {
            return FrameStats::default();
        }
        let jank_count = self.frames.iter().filter(|f| f.is_jank(self.refresh_rate)).count();
        let avg = |get: fn(&FrameTiming) -> Micros| self.frames.iter().map(get).sum::<Micros>() / count as Micros;
        let p90 = |get: fn(&FrameTiming) -> Micros| {
            let mut v: Vec<Micros> = self.frames.iter().map(get).collect();
            v.sort_unstable();
            v[(count * 9).div_ceil(10) - 1] // nearest rank
        };
        FrameStats {
            count,
            jank_count,
            jank_percent: jank_count as f64 * 100.0 / count as f64,
            avg_build: avg(|f| f.build),
            avg_raster: avg(|f| f.raster),
            p90_build: p90(|f| f.build),
            p90_raster: p90(|f| f.raster),
        }
    }
}

/// One timeline event of an interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceEvent {
    pub name: String,
    pub category: String,
    pub thread_name: String,
    pub start: Micros,
    pub duration: Micros,
}

/// Timeline events of one frame interval, ordered by start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimelineTrace {
    pub events: Vec<TraceEvent>,
}

impl TimelineTrace {
    /// Events grouped by thread, threads in the order their first event starts.
    pub fn by_thread(&self) -> Vec<(&str, Vec<&TraceEvent>)> {
        let mut groups: Vec<(&str, Vec<&TraceEvent>)> = vec![];
        for e in &self.events {
            match groups.iter_mut().find(|(t, _)| *t == e.thread_name) {
                Some((_, v)) => v.push(e),
                None => groups.push((&e.thread_name, vec![e])),
            }
        }
        groups
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    PerformanceOverlay,
    DebugPaint,
    RepaintRainbow,
    WidgetBuildCounts,
}

impl Overlay {
    pub const ALL: [Overlay; 4] =
        [Overlay::PerformanceOverlay, Overlay::DebugPaint, Overlay::RepaintRainbow, Overlay::WidgetBuildCounts];
}

/// State of each overlay; `None` = extension not registered in the app (control disabled).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DebugOverlays {
    pub performance_overlay: Option<bool>,
    pub debug_paint: Option<bool>,
    pub repaint_rainbow: Option<bool>,
    pub widget_build_counts: Option<bool>,
}

impl DebugOverlays {
    pub fn get(&self, o: Overlay) -> Option<bool> {
        match o {
            Overlay::PerformanceOverlay => self.performance_overlay,
            Overlay::DebugPaint => self.debug_paint,
            Overlay::RepaintRainbow => self.repaint_rainbow,
            Overlay::WidgetBuildCounts => self.widget_build_counts,
        }
    }

    pub fn set(&mut self, o: Overlay, v: Option<bool>) {
        let slot = match o {
            Overlay::PerformanceOverlay => &mut self.performance_overlay,
            Overlay::DebugPaint => &mut self.debug_paint,
            Overlay::RepaintRainbow => &mut self.repaint_rainbow,
            Overlay::WidgetBuildCounts => &mut self.widget_build_counts,
        };
        *slot = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(number: i64, build_ms: i64) -> FrameTiming {
        FrameTiming {
            number,
            start_time: number * 16_000,
            elapsed: 16_000,
            build: build_ms * 1000,
            raster: 1000,
            vsync_overhead: 0,
        }
    }

    fn timeline() -> FrameTimeline {
        FrameTimeline::new(SessionId("a".into()))
    }

    #[test]
    fn spec_0007_ca_01_budget_at_60_hz() {
        assert_eq!(RefreshRate::new(60.0).unwrap().frame_budget(), 16_667);
        assert!(RefreshRate::new(0.0).is_none());
    }

    #[test]
    fn spec_0007_ca_02_build_over_budget_at_120_hz_is_jank() {
        let f = FrameTiming { build: 9_000, raster: 3_000, ..frame(1, 0) };
        assert!(f.is_jank(RefreshRate::new(120.0).unwrap()));
        assert!(!f.is_jank(RefreshRate::DEFAULT));
    }

    #[test]
    fn spec_0007_ca_04_repeated_number_replaces_the_frame() {
        let mut t = timeline();
        t.record(frame(10, 1));
        t.record(frame(10, 2));
        let frames = t.frames();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].build, 2_000);
    }

    #[test]
    fn spec_0007_ca_05_keeps_the_3600_most_recent() {
        let mut t = timeline();
        for n in 1..=3_601 {
            t.record(frame(n, 1));
        }
        let f = t.frames();
        assert_eq!((f.len(), f[0].number, f[3_599].number), (3_600, 2, 3_601));
        assert_eq!(t.first_seq(), 1);
    }

    #[test]
    fn spec_0007_ca_06_jank_count_and_average_build() {
        let mut t = timeline();
        for (n, ms) in [10, 20, 30, 40].into_iter().enumerate() {
            t.record(frame(n as i64, ms));
        }
        let s = t.stats();
        assert_eq!((s.jank_count, s.avg_build, s.jank_percent), (3, 25_000, 75.0));
        assert_eq!(s.p90_build, 40_000);
    }

    #[test]
    fn spec_0007_ca_11_paused_timeline_discards_frames() {
        let mut t = timeline();
        t.set_paused(true);
        assert!(t.record(frame(1, 1)).is_none());
        t.set_paused(false);
        assert!(t.record(frame(2, 1)).is_some());
        assert_eq!(t.frames().len(), 1);
    }

    #[test]
    fn trace_groups_by_thread_in_start_order() {
        let ev = |name: &str, thread: &str, start| TraceEvent {
            name: name.into(),
            category: String::new(),
            thread_name: thread.into(),
            start,
            duration: 1,
        };
        let t = TimelineTrace { events: vec![ev("a", "ui", 1), ev("b", "raster", 2), ev("c", "ui", 3)] };
        let g: Vec<_> = t.by_thread().into_iter().map(|(t, v)| (t, v.len())).collect();
        assert_eq!(g, [("ui", 2), ("raster", 1)]);
    }

    #[test]
    fn clear_drops_frames_and_empty_stats_are_zero() {
        let mut t = timeline();
        t.record(frame(1, 1));
        t.clear();
        assert_eq!(t.stats(), FrameStats::default());
    }
}
