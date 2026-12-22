//! Domínio de performance de frames (SPEC-0007) e rastreamento aprimorado (SPEC-0010).
//! Rust puro: sem relógio, sem I/O.
use crate::shared_kernel::{SessionId, SourceLocation};
use std::collections::{BTreeSet, HashMap, VecDeque};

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
    FrameRecorded {
        session_id: SessionId,
        frame: FrameTiming,
    },
    RefreshRateDetected {
        session_id: SessionId,
        rate: RefreshRate,
    },
    RebuildsRecorded {
        session_id: SessionId,
    },
    RebuildStatsReset {
        session_id: SessionId,
    },
    /// SPEC-0033: an overlay's state changed, whichever screen asked.
    OverlayChanged {
        session_id: SessionId,
        overlay: Overlay,
        on: bool,
    },
    RebuildCountingChanged {
        session_id: SessionId,
        on: bool,
    },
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

/// Glossary: Frames mais lentos (SPEC-0031).
pub const SLOWEST_FRAMES: usize = 10;

/// Ranking key: greatest `elapsed` first, then the newest.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ranked(FrameTiming);

impl Ord for Ranked {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (o.0.elapsed, o.0.start_time, o.0.number).cmp(&(self.0.elapsed, self.0.start_time, self.0.number))
    }
}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// The frames of one session.
pub struct FrameTimeline {
    session_id: SessionId,
    refresh_rate: RefreshRate,
    frames: VecDeque<FrameTiming>,
    paused: bool,
    /// Frames ever appended (replacements excluded); gives each retained frame a stable position.
    appended: u64,
    /// The retained frames ordered for `slowest`, kept in step with `frames`.
    ranking: BTreeSet<Ranked>,
}

impl FrameTimeline {
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            refresh_rate: RefreshRate::DEFAULT,
            frames: VecDeque::new(),
            paused: false,
            appended: 0,
            ranking: BTreeSet::new(),
        }
    }

    /// `None` while paused: the frame is discarded (SPEC-0007 CA-11).
    pub fn record(&mut self, frame: FrameTiming) -> Option<PerformanceEvent> {
        if self.paused {
            return None;
        }
        // A repeated number replaces the earlier frame (CA-04).
        if let Some(old) = self.frames.iter_mut().rev().find(|f| f.number == frame.number) {
            self.ranking.remove(&Ranked(std::mem::replace(old, frame.clone())));
        } else {
            self.frames.push_back(frame.clone());
            self.appended += 1;
            while self.frames.len() > MAX_FRAMES {
                if let Some(gone) = self.frames.pop_front() {
                    self.ranking.remove(&Ranked(gone));
                }
            }
        }
        self.ranking.insert(Ranked(frame.clone()));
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
        self.ranking.clear();
    }

    /// The `n` retained frames with the greatest total, worst first; ties, newest first.
    pub fn slowest(&self, n: usize) -> Vec<FrameTiming> {
        self.ranking.iter().take(n).map(|r| r.0.clone()).collect()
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

    /// `(timeOriginMicros, timeExtentMicros)` covering every retained frame (SPEC-0010 section 5).
    pub fn export_range(&self) -> Option<(Micros, Micros)> {
        let (first, last) = (self.frames.front()?, self.frames.back()?);
        Some((first.start_time, last.start_time + last.elapsed - first.start_time))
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

/// Glossary: Build mais caro (SPEC-0031).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostliestBuild {
    pub widget: String,
    /// Duration minus the duration of its direct children.
    pub self_time: Micros,
}

/// The framework's build phase; with widget build tracing on, each widget build is an event inside it.
pub const BUILD_PHASE: &str = "BUILD";

/// Among the widget build events of a frame trace (events nested in [`BUILD_PHASE`] on the same
/// thread), the one with the greatest self time.
pub fn costliest_build(trace: &TimelineTrace) -> Option<CostliestBuild> {
    let mut best: Option<CostliestBuild> = None;
    for (_, events) in trace.by_thread() {
        let mut events = events;
        events.sort_by_key(|e| (e.start, std::cmp::Reverse(e.duration)));
        // (index, end, is a widget build, inside the build phase) of the open ancestors.
        let mut stack: Vec<(usize, Micros, bool, bool)> = vec![];
        let mut self_time: Vec<Micros> = events.iter().map(|e| e.duration).collect();
        let mut is_build = vec![false; events.len()];
        for (i, e) in events.iter().enumerate() {
            while stack.last().is_some_and(|(_, end, ..)| *end <= e.start) {
                stack.pop();
            }
            let inside = stack.last().is_some_and(|(_, _, _, inside)| *inside);
            let build = inside && e.name != BUILD_PHASE;
            if let Some((parent, _, true, _)) = stack.last() {
                self_time[*parent] -= e.duration;
            }
            is_build[i] = build;
            stack.push((i, e.start + e.duration, build, inside || e.name == BUILD_PHASE));
        }
        for (i, e) in events.iter().enumerate() {
            if is_build[i] && best.as_ref().is_none_or(|b| self_time[i] > b.self_time) {
                best = Some(CostliestBuild { widget: e.name.clone(), self_time: self_time[i] });
            }
        }
    }
    best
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

/// The four enhanced tracing options (SPEC-0010 section 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TracingOption {
    WidgetBuilds,
    UserWidgetBuilds,
    Layouts,
    Paints,
}

impl TracingOption {
    pub const ALL: [TracingOption; 4] =
        [TracingOption::WidgetBuilds, TracingOption::UserWidgetBuilds, TracingOption::Layouts, TracingOption::Paints];

    /// The other build option: the two never stay on together.
    fn exclusive_with(self) -> Option<TracingOption> {
        match self {
            TracingOption::WidgetBuilds => Some(TracingOption::UserWidgetBuilds),
            TracingOption::UserWidgetBuilds => Some(TracingOption::WidgetBuilds),
            _ => None,
        }
    }
}

/// State of each option; `None` = extension not registered in the app (switch disabled).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnhancedTracing {
    pub widget_builds: Option<bool>,
    pub user_widget_builds: Option<bool>,
    pub layouts: Option<bool>,
    pub paints: Option<bool>,
}

impl EnhancedTracing {
    pub fn get(&self, o: TracingOption) -> Option<bool> {
        match o {
            TracingOption::WidgetBuilds => self.widget_builds,
            TracingOption::UserWidgetBuilds => self.user_widget_builds,
            TracingOption::Layouts => self.layouts,
            TracingOption::Paints => self.paints,
        }
    }

    pub fn set(&mut self, o: TracingOption, v: Option<bool>) {
        let slot = match o {
            TracingOption::WidgetBuilds => &mut self.widget_builds,
            TracingOption::UserWidgetBuilds => &mut self.user_widget_builds,
            TracingOption::Layouts => &mut self.layouts,
            TracingOption::Paints => &mut self.paints,
        };
        *slot = v;
    }

    /// Extension calls, in order, that switch `o` to `on`: switching one build option on first
    /// switches the other off (SPEC-0010 CA-01).
    pub fn switch(&self, o: TracingOption, on: bool) -> Vec<(TracingOption, bool)> {
        let mut calls = vec![];
        if on && let Some(other) = o.exclusive_with().filter(|x| self.get(*x) == Some(true)) {
            calls.push((other, false));
        }
        calls.push((o, on));
        calls
    }
}

/// Where widgets with a creation location id were created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebuildLocation {
    pub id: i64,
    pub location: SourceLocation,
    pub widget_name: Option<String>,
}

/// Same file, line and column; `file://` URIs and plain paths of one file match.
fn same_place(a: &SourceLocation, b: &SourceLocation) -> bool {
    let path = |l: &SourceLocation| l.uri.strip_prefix("file://").unwrap_or(&l.uri).to_string();
    a.line == b.line && a.column == b.column && path(a) == path(b)
}

/// One `Flutter.RebuiltWidgets` event: the rebuild counts of a frame and the locations first seen in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuiltWidgets {
    pub counts: Vec<(i64, u64)>,
    pub new_locations: Vec<RebuildLocation>,
}

/// A row of the rebuilds table; `location` is `None` until it arrives ("local desconhecido").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebuildRow {
    pub id: i64,
    pub location: Option<RebuildLocation>,
    pub last_frame: u64,
    pub total: u64,
}

/// Rebuild counts per creation location of one session (SPEC-0010 section 5).
#[derive(Clone, Debug, Default)]
pub struct RebuildStats {
    pub enabled: bool,
    locations: HashMap<i64, RebuildLocation>,
    last_frame: HashMap<i64, u64>,
    total: HashMap<i64, u64>,
}

impl RebuildStats {
    pub fn record(&mut self, session_id: &SessionId, frame: RebuiltWidgets) -> PerformanceEvent {
        for l in frame.new_locations {
            self.locations.insert(l.id, l);
        }
        self.last_frame.clear();
        for (id, n) in frame.counts {
            *self.last_frame.entry(id).or_default() += n;
            *self.total.entry(id).or_default() += n;
        }
        PerformanceEvent::RebuildsRecorded { session_id: session_id.clone() }
    }

    /// Drops the counts; known locations stay (SPEC-0010 CA-06).
    pub fn reset(&mut self, session_id: &SessionId) -> PerformanceEvent {
        self.last_frame.clear();
        self.total.clear();
        PerformanceEvent::RebuildStatsReset { session_id: session_id.clone() }
    }

    pub fn location(&self, id: i64) -> Option<&RebuildLocation> {
        self.locations.get(&id)
    }

    pub fn last_frame(&self, id: i64) -> u64 {
        self.last_frame.get(&id).copied().unwrap_or(0)
    }

    pub fn total(&self, id: i64) -> u64 {
        self.total.get(&id).copied().unwrap_or(0)
    }

    /// Rebuilds of the widgets created at `place` since the last reset (SPEC-0033).
    pub fn total_at(&self, place: &SourceLocation) -> u64 {
        self.locations.values().filter(|l| same_place(&l.location, place)).map(|l| self.total(l.id)).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total.is_empty()
    }

    /// Every counted location, total descending (the table's default order).
    pub fn rows(&self) -> Vec<RebuildRow> {
        let mut rows: Vec<RebuildRow> = self
            .total
            .iter()
            .map(|(&id, &total)| RebuildRow {
                id,
                location: self.locations.get(&id).cloned(),
                last_frame: self.last_frame(id),
                total,
            })
            .collect();
        rows.sort_by_key(|r| (std::cmp::Reverse(r.total), r.id));
        rows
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

    fn loc(id: i64, line: u32, column: u32) -> RebuildLocation {
        RebuildLocation {
            id,
            location: SourceLocation { uri: "file:///p/lib/a.dart".into(), line, column: Some(column) },
            widget_name: None,
        }
    }

    fn sid() -> SessionId {
        SessionId("a".into())
    }

    #[test]
    fn spec_0010_ca_01_switching_widget_builds_on_turns_user_widget_builds_off_first() {
        let t = EnhancedTracing { user_widget_builds: Some(true), widget_builds: Some(false), ..Default::default() };
        assert_eq!(
            t.switch(TracingOption::WidgetBuilds, true),
            [(TracingOption::UserWidgetBuilds, false), (TracingOption::WidgetBuilds, true)]
        );
        // Off, or the other already off: a single call.
        assert_eq!(t.switch(TracingOption::UserWidgetBuilds, false), [(TracingOption::UserWidgetBuilds, false)]);
        assert_eq!(t.switch(TracingOption::Layouts, true), [(TracingOption::Layouts, true)]);
    }

    #[test]
    fn spec_0010_ca_03_records_counts_and_new_locations() {
        let mut s = RebuildStats::default();
        s.record(
            &sid(),
            RebuiltWidgets { counts: vec![(1, 3), (2, 1)], new_locations: vec![loc(1, 10, 4), loc(2, 20, 8)] },
        );
        assert_eq!((s.last_frame(1), s.last_frame(2)), (3, 1));
        let l = &s.location(2).unwrap().location;
        assert_eq!((l.line, l.column), (20, Some(8)));
    }

    #[test]
    fn spec_0010_ca_04_total_accumulates_and_last_frame_is_the_latest() {
        let mut s = RebuildStats::default();
        s.record(&sid(), RebuiltWidgets { counts: vec![(1, 3)], ..Default::default() });
        s.record(&sid(), RebuiltWidgets { counts: vec![(1, 2)], ..Default::default() });
        assert_eq!((s.total(1), s.last_frame(1)), (5, 2));
    }

    #[test]
    fn spec_0010_ca_05_count_without_known_location_is_kept() {
        let mut s = RebuildStats::default();
        s.record(&sid(), RebuiltWidgets { counts: vec![(9, 1)], ..Default::default() });
        assert_eq!(s.rows(), [RebuildRow { id: 9, location: None, last_frame: 1, total: 1 }]);
    }

    #[test]
    fn spec_0010_ca_06_reset_clears_counts_and_keeps_locations() {
        let mut s = RebuildStats::default();
        s.record(&sid(), RebuiltWidgets { counts: vec![(1, 3)], new_locations: vec![loc(1, 10, 4)] });
        assert!(matches!(s.reset(&sid()), PerformanceEvent::RebuildStatsReset { .. }));
        assert!(s.is_empty() && s.last_frame(1) == 0);
        assert!(s.location(1).is_some());
    }

    #[test]
    fn rebuild_rows_are_total_descending() {
        let mut s = RebuildStats::default();
        s.record(&sid(), RebuiltWidgets { counts: vec![(1, 1), (2, 5), (3, 2)], ..Default::default() });
        assert_eq!(s.rows().iter().map(|r| r.id).collect::<Vec<_>>(), [2, 3, 1]);
    }

    #[test]
    fn spec_0010_ca_08_export_range_covers_every_retained_frame() {
        let mut t = timeline();
        assert_eq!(t.export_range(), None);
        t.record(FrameTiming { start_time: 1_000, elapsed: 400, ..frame(1, 1) });
        t.record(FrameTiming { start_time: 9_000, elapsed: 500, ..frame(2, 1) });
        assert_eq!(t.export_range(), Some((1_000, 8_500)));
    }

    #[test]
    fn clear_drops_frames_and_empty_stats_are_zero() {
        let mut t = timeline();
        t.record(frame(1, 1));
        t.clear();
        assert_eq!(t.stats(), FrameStats::default());
    }

    fn timed(number: i64, elapsed: Micros) -> FrameTiming {
        FrameTiming { number, start_time: number * 1_000, elapsed, build: 0, raster: 0, vsync_overhead: 0 }
    }

    fn timeline_of(frames: impl IntoIterator<Item = FrameTiming>) -> FrameTimeline {
        let mut t = FrameTimeline::new(SessionId("s".into()));
        for f in frames {
            t.record(f);
        }
        t
    }

    #[test]
    fn spec_0031_ca_01_ranking_has_the_ten_greatest_totals_descending() {
        let t = timeline_of((1..=15).map(|n| timed(n, [5, 30, 12, 7, 40][n as usize % 5] * 1_000 + n)));
        let got: Vec<_> = t.slowest(SLOWEST_FRAMES).iter().map(|f| f.elapsed).collect();
        let mut all: Vec<_> = t.frames().iter().map(|f| f.elapsed).collect();
        all.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(got, all[..10]);
    }

    #[test]
    fn spec_0031_ca_02_ties_put_the_newest_first() {
        let t = timeline_of([timed(1, 20_000), timed(2, 20_000), timed(3, 1_000)]);
        assert_eq!(t.slowest(2).iter().map(|f| f.number).collect::<Vec<_>>(), [2, 1]);
    }

    #[test]
    fn spec_0031_ca_03_a_frame_leaving_the_window_leaves_the_ranking() {
        let mut t = timeline_of([timed(0, 99_000)]);
        for n in 1..=MAX_FRAMES as i64 {
            t.record(timed(n, 1_000));
        }
        assert!(t.slowest(SLOWEST_FRAMES).iter().all(|f| f.number != 0));
        // A replaced frame is ranked by its new total only.
        t.record(timed(5, 50_000));
        t.record(timed(5, 2_000));
        assert_eq!(t.slowest(1)[0].elapsed, 2_000);
        assert_eq!(t.slowest(usize::MAX).len(), MAX_FRAMES);
    }

    #[test]
    fn spec_0031_ca_07_clear_empties_the_ranking() {
        let mut t = timeline_of([timed(1, 5_000)]);
        t.clear();
        assert!(t.slowest(SLOWEST_FRAMES).is_empty());
    }

    fn ev(name: &str, start: Micros, duration: Micros) -> TraceEvent {
        TraceEvent { name: name.into(), category: "Dart".into(), thread_name: "ui".into(), start, duration }
    }

    #[test]
    fn spec_0031_ca_04_costliest_build_uses_self_time() {
        let trace = TimelineTrace {
            events: vec![
                ev("Frame", 0, 30_000),
                ev(BUILD_PHASE, 1_000, 20_000),
                ev("HomeScreen", 1_000, 11_000),
                ev("Text", 2_000, 3_000),
                ev("ProdutoCard", 12_000, 7_000),
                ev("LAYOUT", 22_000, 6_000),
            ],
        };
        assert_eq!(costliest_build(&trace), Some(CostliestBuild { widget: "HomeScreen".into(), self_time: 8_000 }));
        assert_eq!(costliest_build(&TimelineTrace { events: vec![ev("LAYOUT", 0, 9_000)] }), None);
    }
}
