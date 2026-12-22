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
    MemorySampled {
        session_id: SessionId,
        sample: MemorySample,
    },
    GcObserved {
        session_id: SessionId,
        gc: GcEvent,
    },
    /// SPEC-0032.
    RetainingPathResolved {
        session_id: SessionId,
        class_id: String,
        path: RetainingPath,
    },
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
    /// `classRef.id`; empty when the VM sent none.
    pub class_id: String,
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
    /// Retaining paths asked for in this profile, by class id (SPEC-0032).
    pub retention: HashMap<String, RetentionState>,
}

/// Classes the VM uses to hold references; never a first retainer (SPEC-0032 glossary).
const VM_INTERNAL_CLASSES: [&str; 5] = ["_List", "_Map", "_Set", "_Closure", "Context"];
/// Elements asked for in `getRetainingPath`.
pub const RETAINING_PATH_LIMIT: usize = 16;

/// One link of a retaining path: the object and how it holds the previous one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetainingElement {
    pub class_name: String,
    pub library_uri: String,
    pub class_id: Option<String>,
    pub parent_field: Option<String>,
    pub parent_list_index: Option<i64>,
    pub parent_map_key: Option<String>,
}

impl RetainingElement {
    /// `ImageCache._cache[key]`: class, the field and the index or key holding the previous link.
    pub fn label(&self) -> String {
        let mut s = self.class_name.clone();
        if let Some(f) = &self.parent_field {
            s.push('.');
            s.push_str(f);
        }
        if let Some(i) = self.parent_list_index {
            s.push_str(&format!("[{i}]"));
        }
        if let Some(k) = &self.parent_map_key {
            s.push_str(&format!("[{k}]"));
        }
        s
    }
}

/// Glossary: Caminho de retenção. `elements[0]` is the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetainingPath {
    pub class_name: String,
    pub elements: Vec<RetainingElement>,
    pub gc_root_type: String,
    pub truncated: bool,
}

impl RetainingPath {
    /// `length` is the full path length the VM reported.
    pub fn new(class_name: String, elements: Vec<RetainingElement>, gc_root_type: String, length: usize) -> Self {
        let truncated = length > elements.len();
        Self { class_name, elements, gc_root_type, truncated }
    }

    /// Glossary: Primeiro dono. The GC root type when no link qualifies.
    pub fn first_retainer(&self) -> String {
        self.elements
            .iter()
            .skip(1)
            .find(|e| !VM_INTERNAL_CLASSES.contains(&e.class_name.as_str()))
            .map_or_else(|| self.gc_root_type.clone(), |e| e.class_name.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetentionState {
    Loading,
    Found(RetainingPath),
    NoInstances,
    Failed(String),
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
        let retention = HashMap::new();
        self.items.push_back(AllocationSnapshot { id: self.next_id, taken_at, gc_before, classes, retention });
        while self.items.len() > MAX_SNAPSHOTS {
            self.items.pop_front();
        }
        self.next_id
    }

    pub fn all(&self) -> Vec<AllocationSnapshot> {
        self.items.iter().cloned().collect()
    }

    /// Records the retention of `class_id` in profile `snapshot`; `None` when that profile is gone.
    pub fn set_retention(
        &mut self,
        session_id: &SessionId,
        snapshot: u32,
        class_id: &str,
        state: RetentionState,
    ) -> Option<MemoryEvent> {
        let s = self.items.iter_mut().find(|s| s.id == snapshot)?;
        let event = match &state {
            RetentionState::Found(path) => Some(MemoryEvent::RetainingPathResolved {
                session_id: session_id.clone(),
                class_id: class_id.to_string(),
                path: path.clone(),
            }),
            _ => None,
        };
        s.retention.insert(class_id.to_string(), state);
        event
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
        ClassStats {
            class_id: format!("classes/{n}"),
            class_name: n.into(),
            library_uri: "package:app/a.dart".into(),
            instances: i,
            bytes: b,
        }
    }

    fn snap(classes: Vec<ClassStats>) -> AllocationSnapshot {
        AllocationSnapshot { id: 1, taken_at: 0, gc_before: true, classes, retention: HashMap::new() }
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

    fn link(class: &str) -> RetainingElement {
        RetainingElement { class_name: class.into(), ..Default::default() }
    }

    #[test]
    fn spec_0032_ca_03_first_retainer_skips_vm_internal_classes() {
        let path = RetainingPath::new(
            "Uint8List".into(),
            vec![link("Uint8List"), link("_List"), link("ImageCache")],
            "isolate_object_store".into(),
            3,
        );
        assert_eq!(path.first_retainer(), "ImageCache");
        let only_internal = RetainingPath::new("A".into(), vec![link("A"), link("_Map")], "root".into(), 2);
        assert_eq!(only_internal.first_retainer(), "root");
    }

    #[test]
    fn spec_0032_ca_04_a_longer_path_than_returned_is_truncated() {
        let elements = vec![link("A"); RETAINING_PATH_LIMIT];
        assert!(RetainingPath::new("A".into(), elements.clone(), "r".into(), 30).truncated);
        assert!(!RetainingPath::new("A".into(), elements, "r".into(), 16).truncated);
    }

    #[test]
    fn spec_0032_ca_05_map_key_follows_the_field_in_brackets() {
        let e = RetainingElement {
            parent_field: Some("_cache".into()),
            parent_map_key: Some("key".into()),
            ..link("ImageCache")
        };
        assert_eq!(e.label(), "ImageCache._cache[key]");
        assert_eq!(RetainingElement { parent_list_index: Some(3), ..link("_List") }.label(), "_List[3]");
    }

    #[test]
    fn spec_0032_ca_06_a_new_profile_starts_without_retention() {
        let (mut store, sid) = (SnapshotStore::default(), SessionId("s".into()));
        let first = store.add(0, false, vec![class("A", 1, 1)]);
        let path = RetainingPath::new("A".into(), vec![link("A")], "r".into(), 1);
        let event = store.set_retention(&sid, first, "classes/A", RetentionState::Found(path));
        assert!(matches!(event, Some(MemoryEvent::RetainingPathResolved { .. })));
        store.add(1, false, vec![class("A", 1, 1)]);
        let all = store.all();
        assert_eq!((all[0].retention.len(), all[1].retention.len()), (1, 0));
    }
}
