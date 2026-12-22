//! Domínio do Flutter inspector (SPEC-0009). Rust puro: sem relógio, sem I/O.
use crate::contexts::performance::public::Overlay;
use crate::shared_kernel::{SessionId, SourceLocation};
use std::collections::HashSet;
use std::sync::Arc;

/// One widget of the tree, as the framework's inspector describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetNode {
    pub value_id: String,
    pub widget_runtime_type: String,
    pub description: String,
    pub creation_location: Option<SourceLocation>,
    pub created_by_local_project: bool,
    pub has_children: bool,
    pub children: Vec<WidgetNode>,
}

impl WidgetNode {
    pub fn find(&self, value_id: &str) -> Option<&WidgetNode> {
        if self.value_id == value_id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(value_id))
    }

    fn find_mut(&mut self, value_id: &str) -> Option<&mut WidgetNode> {
        if self.value_id == value_id {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(value_id))
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(WidgetNode::count).sum::<usize>()
    }

    /// Ids of the loaded nodes that have loaded children: what "Recolher tudo" folds (SPEC-0033).
    pub fn parent_ids(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        let mut stack = vec![self];
        while let Some(n) = stack.pop() {
            if !n.children.is_empty() {
                ids.insert(n.value_id.clone());
                stack.extend(&n.children);
            }
        }
        ids
    }
}

/// Name under which the framework's inspector retains references (`flask.inspector.<generation>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectGroup(pub String);

impl ObjectGroup {
    pub fn of(generation: u64) -> Self {
        Self(format!("flask.inspector.{generation}"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InspectorEvent {
    WidgetTreeLoaded {
        session_id: SessionId,
        generation: u64,
        root: Arc<WidgetNode>,
    },
    WidgetSelected {
        session_id: SessionId,
        value_id: String,
    },
    WidgetSelectionCleared {
        session_id: SessionId,
    },
    /// SPEC-0033: switches the inspector shows but Performance owns.
    OverlayToggleRequested {
        session_id: SessionId,
        overlay: Overlay,
        on: bool,
    },
    RebuildCountingToggleRequested {
        session_id: SessionId,
        on: bool,
    },
}

/// What a finished load changed: events to publish and the group to dispose now.
#[derive(Debug, Default)]
pub struct Loaded {
    pub events: Vec<InspectorEvent>,
    pub dispose: Option<ObjectGroup>,
}

/// The widget tree of one session.
pub struct WidgetTree {
    session_id: SessionId,
    root: Option<Arc<WidgetNode>>,
    group: Option<ObjectGroup>,
    selected_id: Option<String>,
    summary_only: bool,
    generation: u64,
    /// Highest generation asked for; answers older than `generation` are stale.
    requested: u64,
}

impl WidgetTree {
    pub fn new(session_id: SessionId) -> Self {
        Self { session_id, root: None, group: None, selected_id: None, summary_only: true, generation: 0, requested: 0 }
    }

    pub fn root(&self) -> Option<&Arc<WidgetNode>> {
        self.root.as_ref()
    }

    pub fn group(&self) -> Option<&ObjectGroup> {
        self.group.as_ref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn summary_only(&self) -> bool {
        self.summary_only
    }

    pub fn set_summary_only(&mut self, on: bool) {
        self.summary_only = on;
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected_id.as_deref()
    }

    pub fn find(&self, value_id: &str) -> Option<&WidgetNode> {
        self.root.as_ref()?.find(value_id)
    }

    /// Every load uses a new group.
    pub fn begin_load(&mut self) -> (u64, ObjectGroup) {
        self.requested = self.requested.max(self.generation) + 1;
        (self.requested, ObjectGroup::of(self.requested))
    }

    /// Applies the tree of `generation`. The previous group is handed back only now, after the new
    /// tree arrived (SPEC-0009 CA-03); a stale answer hands back its own group.
    pub fn loaded(&mut self, generation: u64, root: WidgetNode) -> Loaded {
        if generation <= self.generation {
            return Loaded { events: vec![], dispose: Some(ObjectGroup::of(generation)) };
        }
        let root = Arc::new(root);
        self.generation = generation;
        self.root = Some(root.clone());
        let dispose = self.group.replace(ObjectGroup::of(generation));
        let mut events =
            vec![InspectorEvent::WidgetTreeLoaded { session_id: self.session_id.clone(), generation, root }];
        if self.selected_id.as_deref().is_some_and(|id| self.find(id).is_none()) {
            events.extend(self.clear_selection());
        }
        Loaded { events, dispose }
    }

    /// `None` when the node is not in the current tree.
    pub fn select(&mut self, value_id: &str) -> Option<InspectorEvent> {
        self.find(value_id)?;
        self.selected_id = Some(value_id.to_string());
        Some(InspectorEvent::WidgetSelected { session_id: self.session_id.clone(), value_id: value_id.to_string() })
    }

    pub fn clear_selection(&mut self) -> Option<InspectorEvent> {
        self.selected_id.take()?;
        Some(InspectorEvent::WidgetSelectionCleared { session_id: self.session_id.clone() })
    }

    /// Fills the children of a node loaded without them.
    pub fn set_children(&mut self, value_id: &str, children: Vec<WidgetNode>) {
        if let Some(node) = self.root.as_mut().and_then(|r| Arc::make_mut(r).find_mut(value_id)) {
            node.has_children = !children.is_empty();
            node.children = children;
        }
    }

    /// Drops the tree; returns the group still retained in the app.
    pub fn release(&mut self) -> Option<ObjectGroup> {
        self.root = None;
        self.selected_id = None;
        self.group.take()
    }
}

/// Ids of the nodes whose type or description contains `text` (ignoring case), plus their ancestors
/// (SPEC-0009 CA-12).
pub fn visible_ids(root: &WidgetNode, text: &str) -> HashSet<String> {
    fn walk(n: &WidgetNode, needle: &str, out: &mut HashSet<String>) -> bool {
        let mut any = false;
        for c in &n.children {
            any |= walk(c, needle, out);
        }
        let hit =
            n.widget_runtime_type.to_lowercase().contains(needle) || n.description.to_lowercase().contains(needle);
        if hit || any {
            out.insert(n.value_id.clone());
        }
        hit || any
    }
    let mut out = HashSet::new();
    walk(root, &text.to_lowercase(), &mut out);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetProperty {
    pub name: String,
    pub description: String,
    pub level: String,
}

/// Box constraints in logical pixels; an unbounded side is `f64::INFINITY`, never an error (CA-06).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxConstraints {
    pub min_width: f64,
    pub max_width: f64,
    pub min_height: f64,
    pub max_height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetLayout {
    pub width: f64,
    pub height: f64,
    pub constraints: Option<BoxConstraints>,
    pub flex_factor: Option<f64>,
    pub flex_fit: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetDetails {
    pub properties: Vec<WidgetProperty>,
    pub layout: Option<WidgetLayout>,
}

/// PNG of the selected widget.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetPreview(pub Arc<[u8]>);

#[cfg(test)]
pub(crate) fn node(id: &str, ty: &str, children: Vec<WidgetNode>) -> WidgetNode {
    WidgetNode {
        value_id: id.into(),
        widget_runtime_type: ty.into(),
        description: ty.into(),
        creation_location: None,
        created_by_local_project: true,
        has_children: !children.is_empty(),
        children,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> WidgetTree {
        WidgetTree::new(SessionId("a".into()))
    }

    #[test]
    fn spec_0009_ca_03_previous_group_is_disposed_only_when_the_new_tree_arrives() {
        let mut t = tree();
        let (g1, group1) = t.begin_load();
        assert_eq!(group1, ObjectGroup("flask.inspector.1".into()));
        assert_eq!(t.loaded(g1, node("r", "MaterialApp", vec![])).dispose, None);
        let (g2, group2) = t.begin_load();
        assert_eq!(group2.0, "flask.inspector.2");
        assert_eq!(t.group(), Some(&group1)); // still retained while gen 2 is loading
        assert_eq!(t.loaded(g2, node("r", "MaterialApp", vec![])).dispose, Some(group1));
        assert_eq!(t.group(), Some(&group2));
    }

    #[test]
    fn stale_answer_disposes_its_own_group_and_changes_nothing() {
        let mut t = tree();
        let (g1, _) = t.begin_load();
        let (g2, _) = t.begin_load();
        t.loaded(g2, node("new", "A", vec![]));
        let l = t.loaded(g1, node("old", "B", vec![]));
        assert!(l.events.is_empty());
        assert_eq!(l.dispose.map(|g| g.0), Some("flask.inspector.1".into()));
        assert_eq!(t.root().unwrap().value_id, "new");
    }

    #[test]
    fn spec_0009_ca_04_selection_missing_from_the_reloaded_tree_is_cleared() {
        let mut t = tree();
        let (g, _) = t.begin_load();
        t.loaded(g, node("r", "App", vec![node("x", "Text", vec![])]));
        assert!(t.select("x").is_some());
        let (g, _) = t.begin_load();
        let l = t.loaded(g, node("r", "App", vec![]));
        assert!(matches!(l.events.last(), Some(InspectorEvent::WidgetSelectionCleared { .. })));
        assert_eq!(t.selected_id(), None);
    }

    #[test]
    fn spec_0009_ca_11_each_load_increments_generation() {
        let mut t = tree();
        for expected in 1..=2 {
            let (g, _) = t.begin_load();
            t.loaded(g, node("r", "App", vec![]));
            assert_eq!(t.generation(), expected);
        }
    }

    #[test]
    fn selecting_an_unknown_node_is_refused_and_children_can_be_filled() {
        let mut t = tree();
        let (g, _) = t.begin_load();
        t.loaded(g, node("r", "App", vec![]));
        assert!(t.select("nope").is_none());
        t.set_children("r", vec![node("c", "Text", vec![])]);
        assert!(t.find("c").is_some());
        assert_eq!(t.release().map(|g| g.0), Some("flask.inspector.1".into()));
    }

    #[test]
    fn spec_0009_ca_12_filter_keeps_matches_and_their_ancestors_only() {
        let root = node(
            "app",
            "MaterialApp",
            vec![
                node("s", "Scaffold", vec![node("t", "Text", vec![]), node("p", "Padding", vec![])]),
                node("o", "Overlay", vec![]),
            ],
        );
        let v = visible_ids(&root, "tEx");
        let mut got: Vec<_> = v.into_iter().collect();
        got.sort();
        assert_eq!(got, ["app", "s", "t"]);
    }
}
