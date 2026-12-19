//! Domínio do monitor de memória (SPEC-0006). Rust puro: sem relógio, sem I/O.
use crate::shared_kernel::SessionId;
use std::collections::{HashMap, VecDeque};

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

/// Samples and GC events older than this leave the timeline (SPEC-0006 section 5).
pub const RETENTION_MS: Millis = 10 * 60 * 1000;
pub const MAX_SNAPSHOTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemorySample {
    pub timestamp: Millis,
    pub heap_usage: i64,
    pub heap_capacity: i64,
    pub external_usage: i64,
    /// `None` when `getProcessMemoryUsage` failed.
    pub rss: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GcSpace {
    New,
    Old,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcEvent {
    pub timestamp: Millis,
    pub space: GcSpace,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryEvent {
    MemorySampled { session_id: SessionId, sample: MemorySample },
    GcObserved { session_id: SessionId, gc: GcEvent },
}

/// Rolling window of samples and GC events of one session.
pub struct MemoryTimeline {
    session_id: SessionId,
    samples: VecDeque<MemorySample>,
    gcs: VecDeque<GcEvent>,
}

impl MemoryTimeline {
    pub fn new(session_id: SessionId) -> Self {
        Self { session_id, samples: VecDeque::new(), gcs: VecDeque::new() }
    }

    /// Drops a sample that is not newer than the last one (SPEC-0006 CA-02).
    pub fn add_sample(&mut self, sample: MemorySample) -> Option<MemoryEvent> {
        if self.samples.back().is_some_and(|l| sample.timestamp <= l.timestamp) {
            return None;
        }
        self.evict(sample.timestamp);
        self.samples.push_back(sample.clone());
        Some(MemoryEvent::MemorySampled { session_id: self.session_id.clone(), sample })
    }

    pub fn add_gc(&mut self, gc: GcEvent) -> MemoryEvent {
        self.evict(gc.timestamp);
        self.gcs.push_back(gc.clone());
        MemoryEvent::GcObserved { session_id: self.session_id.clone(), gc }
    }

    fn evict(&mut self, now: Millis) {
        let limit = now - RETENTION_MS;
        while self.samples.front().is_some_and(|s| s.timestamp < limit) {
            self.samples.pop_front();
        }
        while self.gcs.front().is_some_and(|g| g.timestamp < limit) {
            self.gcs.pop_front();
        }
    }

    pub fn samples(&self) -> Vec<MemorySample> {
        self.samples.iter().cloned().collect()
    }

    pub fn gcs(&self) -> Vec<GcEvent> {
        self.gcs.iter().cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassStats {
    pub class_name: String,
    pub library_uri: String,
    pub instances: i64,
    pub bytes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocationSnapshot {
    pub id: u32,
    pub taken_at: Millis,
    pub gc_before: bool,
    pub classes: Vec<ClassStats>,
}

/// The last [`MAX_SNAPSHOTS`] snapshots of a session.
#[derive(Default)]
pub struct SnapshotStore {
    next_id: u32,
    items: VecDeque<AllocationSnapshot>,
}

impl SnapshotStore {
    pub fn add(&mut self, taken_at: Millis, gc_before: bool, classes: Vec<ClassStats>) -> u32 {
        self.next_id += 1;
        self.items.push_back(AllocationSnapshot { id: self.next_id, taken_at, gc_before, classes });
        while self.items.len() > MAX_SNAPSHOTS {
            self.items.pop_front();
        }
        self.next_id
    }

    pub fn all(&self) -> Vec<AllocationSnapshot> {
        self.items.iter().cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassDelta {
    pub class_name: String,
    pub library_uri: String,
    pub delta_instances: i64,
    pub delta_bytes: i64,
}

/// `b - a` per class, biggest growth first; a class missing on one side counts as zero there.
pub fn allocation_diff(a: &AllocationSnapshot, b: &AllocationSnapshot) -> Vec<ClassDelta> {
    type Key<'a> = (&'a str, &'a str);
    let mut acc: HashMap<Key, (i64, i64)> = HashMap::new();
    for (sign, s) in [(-1, a), (1, b)] {
        for c in &s.classes {
            let e = acc.entry((&c.class_name, &c.library_uri)).or_default();
            e.0 += sign * c.instances;
            e.1 += sign * c.bytes;
        }
    }
    let mut out: Vec<ClassDelta> = acc
        .into_iter()
        .map(|((n, l), (i, by))| ClassDelta {
            class_name: n.into(),
            library_uri: l.into(),
            delta_instances: i,
            delta_bytes: by,
        })
        .collect();
    out.sort_by(|x, y| y.delta_bytes.cmp(&x.delta_bytes).then_with(|| x.class_name.cmp(&y.class_name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: Millis) -> MemorySample {
        MemorySample { timestamp: t, heap_usage: 1, heap_capacity: 2, external_usage: 3, rss: None }
    }

    fn class(n: &str, i: i64, b: i64) -> ClassStats {
        ClassStats { class_name: n.into(), library_uri: "package:app/a.dart".into(), instances: i, bytes: b }
    }

    fn snap(classes: Vec<ClassStats>) -> AllocationSnapshot {
        AllocationSnapshot { id: 1, taken_at: 0, gc_before: true, classes }
    }

    #[test]
    fn spec_0006_ca_02_sample_not_newer_than_the_last_is_dropped() {
        let mut t = MemoryTimeline::new(SessionId("a".into()));
        assert!(t.add_sample(sample(1000)).is_some());
        assert!(t.add_sample(sample(1000)).is_none());
        assert!(t.add_sample(sample(900)).is_none());
        assert_eq!(t.samples().len(), 1);
    }

    #[test]
    fn spec_0006_ca_03_only_the_last_ten_minutes_remain() {
        let mut t = MemoryTimeline::new(SessionId("a".into()));
        for s in 0..=660 {
            t.add_sample(sample(s * 1000));
        }
        t.add_gc(GcEvent { timestamp: 0, space: GcSpace::New, reason: None });
        t.add_gc(GcEvent { timestamp: 660_000, space: GcSpace::Old, reason: None });
        let s = t.samples();
        assert_eq!((s.first().unwrap().timestamp, s.last().unwrap().timestamp), (60_000, 660_000));
        assert_eq!(t.gcs().len(), 1);
    }

    #[test]
    fn spec_0006_ca_06_diff_orders_by_growth() {
        let a = snap(vec![class("Foo", 10, 100)]);
        let b = snap(vec![class("Foo", 15, 150), class("Bar", 2, 40)]);
        let d = allocation_diff(&a, &b);
        let got: Vec<_> = d.iter().map(|c| (c.class_name.as_str(), c.delta_instances, c.delta_bytes)).collect();
        assert_eq!(got, [("Foo", 5, 50), ("Bar", 2, 40)]);
    }

    #[test]
    fn spec_0006_ca_07_class_only_in_the_first_snapshot_is_negative() {
        let d = allocation_diff(&snap(vec![class("Baz", 3, 30)]), &snap(vec![]));
        assert_eq!((d[0].delta_instances, d[0].delta_bytes), (-3, -30));
    }

    #[test]
    fn spec_0006_ca_09_keeps_the_ten_most_recent_snapshots() {
        let mut s = SnapshotStore::default();
        for i in 0..11 {
            s.add(i, true, vec![]);
        }
        let ids: Vec<_> = s.all().iter().map(|x| x.id).collect();
        assert_eq!(ids, (2..=11).collect::<Vec<_>>());
    }
}
