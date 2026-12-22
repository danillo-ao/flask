//! Casos de uso do Flutter inspector (SPEC-0009).
use super::domain::{
    InspectorEvent, ObjectGroup, WidgetDetails, WidgetLayout, WidgetNode, WidgetPreview, WidgetProperty, WidgetTree,
};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::performance::public::{Overlay, PerformanceEvent, RebuildCounts};
use crate::contexts::session::public::{BuildMode, SessionEvent};
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

/// Anticorruption port over the `ext.flutter.inspector.*` extensions (SPEC-0009 section 7).
/// Every call goes to the main isolate.
#[async_trait]
pub trait InspectorGateway: Send + Sync {
    /// Falls back to the older extensions when `getRootWidgetTree` is not registered (CA-02).
    async fn root_tree(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        summary_only: bool,
    ) -> Result<WidgetNode, String>;
    async fn children(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Vec<WidgetNode>, String>;
    async fn properties(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Vec<WidgetProperty>, String>;
    async fn layout(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<Option<WidgetLayout>, String>;
    async fn screenshot(&self, id: &SessionId, isolate_id: &str, value_id: &str) -> Result<WidgetPreview, String>;
    async fn set_selection(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
        value_id: &str,
    ) -> Result<(), String>;
    async fn selected_widget(
        &self,
        id: &SessionId,
        isolate_id: &str,
        group: &ObjectGroup,
    ) -> Result<Option<WidgetNode>, String>;
    async fn set_select_mode(&self, id: &SessionId, isolate_id: &str, enabled: bool) -> Result<(), String>;
    async fn dispose_group(&self, id: &SessionId, isolate_id: &str, group: &ObjectGroup) -> Result<(), String>;
    /// One item per `Inspect` event of the `Debug` stream; ends with the connection.
    async fn watch_inspect(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<()>, String>;
}

/// A value fetched for the selected widget.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetch<T> {
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct InspectorView {
    /// `false` for profile sessions: the extensions are not registered (CA-10).
    pub debug: bool,
    pub root: Option<Arc<WidgetNode>>,
    pub generation: u64,
    pub selected_id: Option<String>,
    pub summary_only: bool,
    pub select_mode: bool,
    pub loading: bool,
    pub failure: Option<String>,
    pub details: Option<Fetch<WidgetDetails>>,
    pub preview: Option<Fetch<WidgetPreview>>,
    /// SPEC-0033, as Performance reports them: `None` until debug paint is known.
    pub debug_paint: Option<bool>,
    pub rebuild_counting: bool,
    /// Rebuilds of the selected widget's creation location; `None` with counting off or no location.
    pub rebuild_count: Option<u64>,
}

/// Switches shown here and owned by Performance (SPEC-0033).
#[derive(Clone, Copy, Default)]
struct Shortcuts {
    debug_paint: Option<bool>,
    rebuild_counting: bool,
}

struct Insp {
    tree: WidgetTree,
    main: IsolateRef,
    connected: bool,
    debug: bool,
    pending_loads: u32,
    failure: Option<String>,
    details: Option<Fetch<WidgetDetails>>,
    preview: Option<Fetch<WidgetPreview>>,
    select_mode: bool,
    inspect_task: Option<AbortHandle>,
}

impl Insp {
    /// Main isolate and current group, only when the inspector can be called.
    fn target(&self) -> Option<(String, Option<ObjectGroup>)> {
        (self.connected && self.debug).then(|| (self.main.id.clone(), self.tree.group().cloned()))
    }
}

/// The widget tree of each connected debug session.
// shortcut: state of ended sessions stays until exit (one tree each); drop it
// when Session publishes an eviction event.
pub struct InspectorService {
    gateway: Arc<dyn InspectorGateway>,
    rebuilds: Arc<dyn RebuildCounts>,
    bus: EventBus,
    insps: Mutex<HashMap<SessionId, Insp>>,
    /// Kept apart from `insps`: Performance may report before this context sees the connection.
    shortcuts: Mutex<HashMap<SessionId, Shortcuts>>,
}

impl InspectorService {
    pub fn new(gateway: Arc<dyn InspectorGateway>, rebuilds: Arc<dyn RebuildCounts>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, rebuilds, bus, insps: Mutex::default(), shortcuts: Mutex::default() })
    }

    fn shortcuts(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Shortcuts>> {
        self.shortcuts.lock().expect("inspector shortcuts poisoned")
    }

    /// "Mostrar bordas": Performance switches debug paint and reports back.
    pub fn set_debug_paint(&self, id: &SessionId, on: bool) {
        let overlay = Overlay::DebugPaint;
        self.bus.publish(InspectorEvent::OverlayToggleRequested { session_id: id.clone(), overlay, on });
    }

    /// "Contar rebuilds": Performance switches the counting and reports back.
    pub fn set_rebuild_counting(&self, id: &SessionId, on: bool) {
        self.bus.publish(InspectorEvent::RebuildCountingToggleRequested { session_id: id.clone(), on });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Insp>> {
        self.insps.lock().expect("inspector state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<PerformanceEvent>(&ev) {
                    Some(PerformanceEvent::OverlayChanged { session_id, overlay: Overlay::DebugPaint, on }) => {
                        this.shortcuts().entry(session_id.clone()).or_default().debug_paint = Some(*on);
                    }
                    Some(PerformanceEvent::RebuildCountingChanged { session_id, on }) => {
                        this.shortcuts().entry(session_id.clone()).or_default().rebuild_counting = *on;
                    }
                    _ => {}
                }
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id, build_mode, main_isolate }) => {
                        this.on_connected(session_id, *build_mode == BuildMode::Debug, main_isolate)
                    }
                    Some(SessionEvent::IsolateReloaded { session_id, isolate }) => {
                        let main = this.lock().get(session_id).is_some_and(|i| i.main.id == isolate.id);
                        if main {
                            this.spawn_load(session_id.clone());
                        }
                    }
                    Some(SessionEvent::MainIsolateChanged { session_id, current, .. }) => {
                        if let Some(i) = this.lock().get_mut(session_id) {
                            i.main = current.clone();
                        }
                        this.spawn_load(session_id.clone());
                    }
                    Some(SessionEvent::BuildModeChanged { session_id, build_mode: BuildMode::Debug }) => {
                        this.on_debug_detected(session_id)
                    }
                    Some(SessionEvent::Disconnected { session_id }) => this.on_disconnected(session_id),
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for i in self.lock().values_mut() {
            if let Some(t) = i.inspect_task.take() {
                t.abort();
            }
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, debug: bool, main: &IsolateRef) {
        {
            let mut insps = self.lock();
            if insps.contains_key(id) {
                return;
            }
            insps.insert(
                id.clone(),
                Insp {
                    tree: WidgetTree::new(id.clone()),
                    main: main.clone(),
                    connected: true,
                    debug,
                    pending_loads: 0,
                    failure: None,
                    details: None,
                    preview: None,
                    select_mode: false,
                    inspect_task: None,
                },
            );
        }
        if debug {
            self.spawn_inspect_watch(id.clone());
            self.spawn_load(id.clone());
        }
    }

    /// SPEC-0019 CA-04: the same debug-only start as a debug `Connected`.
    fn on_debug_detected(self: &Arc<Self>, id: &SessionId) {
        match self.lock().get_mut(id) {
            Some(i) if i.connected && !i.debug => i.debug = true,
            _ => return,
        }
        self.spawn_inspect_watch(id.clone());
        self.spawn_load(id.clone());
    }

    fn on_disconnected(self: &Arc<Self>, id: &SessionId) {
        let released = {
            let mut insps = self.lock();
            let Some(i) = insps.get_mut(id) else { return };
            let isolate_id = i.main.id.clone();
            i.connected = false;
            i.select_mode = false;
            (i.details, i.preview) = (None, None);
            if let Some(t) = i.inspect_task.take() {
                t.abort();
            }
            i.tree.release().map(|g| (isolate_id, g))
        };
        // Best effort: the app usually ends with the connection; if it lives on, the group is freed.
        if let Some((isolate_id, group)) = released {
            let (this, id) = (self.clone(), id.clone());
            tokio::spawn(async move { this.gateway.dispose_group(&id, &isolate_id, &group).await });
        }
    }

    fn spawn_inspect_watch(self: &Arc<Self>, id: SessionId) {
        let (this, key) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            let Ok(mut rx) = this.gateway.watch_inspect(&key).await else { return };
            while rx.recv().await.is_some() {
                this.on_inspect(&key).await;
            }
        });
        if let Some(i) = self.lock().get_mut(&id) {
            i.inspect_task = Some(task.abort_handle());
        }
    }

    fn spawn_load(self: &Arc<Self>, id: SessionId) {
        let this = self.clone();
        tokio::spawn(async move { this.load(&id).await });
    }

    /// Loads a new tree and only then disposes the previous group (CA-03).
    pub async fn load(&self, id: &SessionId) {
        let (isolate_id, generation, group, summary_only) = {
            let mut insps = self.lock();
            let Some(i) = insps.get_mut(id) else { return };
            let Some((isolate_id, _)) = i.target() else { return };
            i.pending_loads += 1;
            let (generation, group) = i.tree.begin_load();
            (isolate_id, generation, group, i.tree.summary_only())
        };
        let result = self.gateway.root_tree(id, &isolate_id, &group, summary_only).await;
        let (loaded, reselect) = {
            let mut insps = self.lock();
            let Some(i) = insps.get_mut(id) else { return };
            i.pending_loads -= 1;
            match result {
                Ok(root) => {
                    i.failure = None;
                    let loaded = i.tree.loaded(generation, root);
                    if i.tree.selected_id().is_none() {
                        (i.details, i.preview) = (None, None);
                    }
                    let reselect = i.tree.selected_id().map(|v| (v.to_string(), i.preview.is_some()));
                    (loaded, reselect)
                }
                Err(e) => {
                    i.failure = Some(e);
                    return;
                }
            }
        };
        let fresh = !loaded.events.is_empty();
        for e in loaded.events {
            self.bus.publish(e);
        }
        if let Some(group) = loaded.dispose {
            let _ = self.gateway.dispose_group(id, &isolate_id, &group).await;
        }
        // A hot reload can change what the selected widget shows.
        if fresh && let Some((value_id, previewed)) = reselect {
            self.select(id, &value_id).await;
            if previewed {
                self.show_preview(id).await; // SPEC-0020 CA-04
            }
        }
    }

    pub fn view(&self, id: &SessionId) -> InspectorView {
        let shortcuts = self.shortcuts().get(id).copied().unwrap_or_default();
        let mut view = self.tree_view(id);
        let place = view.selected_id.as_deref().and_then(|s| view.root.as_ref()?.find(s)?.creation_location.clone());
        view.debug_paint = shortcuts.debug_paint;
        view.rebuild_counting = shortcuts.rebuild_counting;
        view.rebuild_count = place.and_then(|l| self.rebuilds.rebuild_count(id, &l));
        view
    }

    fn tree_view(&self, id: &SessionId) -> InspectorView {
        let insps = self.lock();
        let Some(i) = insps.get(id) else { return InspectorView { summary_only: true, ..Default::default() } };
        InspectorView {
            debug: i.debug,
            root: i.tree.root().cloned(),
            generation: i.tree.generation(),
            selected_id: i.tree.selected_id().map(str::to_string),
            summary_only: i.tree.summary_only(),
            select_mode: i.select_mode,
            loading: i.pending_loads > 0,
            failure: i.failure.clone(),
            details: i.details.clone(),
            preview: i.preview.clone(),
            ..Default::default()
        }
    }

    /// Selects a node: syncs the framework's selection, then fetches details and layout (SPEC-0009 CA-05).
    /// The preview waits for `show_preview` (SPEC-0020 CA-01, CA-03).
    pub async fn select(&self, id: &SessionId, value_id: &str) {
        let (isolate_id, group) = {
            let mut insps = self.lock();
            let Some(i) = insps.get_mut(id) else { return };
            let Some((isolate_id, Some(group))) = i.target() else { return };
            let Some(event) = i.tree.select(value_id) else { return };
            self.bus.publish(event);
            (i.details, i.preview) = (Some(Fetch::Loading), None);
            (isolate_id, group)
        };
        let g = &self.gateway;
        let (_, properties, layout) = tokio::join!(
            g.set_selection(id, &isolate_id, &group, value_id),
            g.properties(id, &isolate_id, &group, value_id),
            g.layout(id, &isolate_id, &group, value_id),
        );
        let details = match properties {
            // A widget without a render object has no layout; its properties still show.
            Ok(properties) => Fetch::Ready(WidgetDetails { properties, layout: layout.ok().flatten() }),
            Err(e) => Fetch::Failed(e),
        };
        self.store(id, value_id, |i| i.details = Some(details));
    }

    /// The screenshot of the selected widget, only on the user's request (SPEC-0020 CA-02, CA-05):
    /// it can trip a framework assertion in apps with stacked routes.
    pub async fn show_preview(&self, id: &SessionId) {
        let (isolate_id, value_id) = {
            let mut insps = self.lock();
            let Some(i) = insps.get_mut(id) else { return };
            let Some((isolate_id, _)) = i.target() else { return };
            let Some(value_id) = i.tree.selected_id().map(str::to_string) else { return };
            i.preview = Some(Fetch::Loading);
            (isolate_id, value_id)
        };
        let preview = match self.gateway.screenshot(id, &isolate_id, &value_id).await {
            Ok(p) => Fetch::Ready(p),
            Err(e) => Fetch::Failed(e),
        };
        self.store(id, &value_id, |i| i.preview = Some(preview));
    }

    /// Applies an answer only while `value_id` is still the selection.
    fn store(&self, id: &SessionId, value_id: &str, apply: impl FnOnce(&mut Insp)) {
        if let Some(i) = self.lock().get_mut(id).filter(|i| i.tree.selected_id() == Some(value_id)) {
            apply(i);
        }
    }

    pub fn clear_selection(&self, id: &SessionId) {
        if let Some(i) = self.lock().get_mut(id) {
            if let Some(e) = i.tree.clear_selection() {
                self.bus.publish(e);
            }
            (i.details, i.preview) = (None, None);
        }
    }

    /// A tap in the app while in select mode (CA-08).
    async fn on_inspect(&self, id: &SessionId) {
        let target = self.lock().get(id).and_then(|i| {
            let (isolate_id, group) = i.target()?;
            Some((isolate_id, group?))
        });
        let Some((isolate_id, group)) = target else { return };
        let Ok(Some(node)) = self.gateway.selected_widget(id, &isolate_id, &group).await else {
            return;
        };
        let known = self.lock().get(id).is_some_and(|i| i.tree.find(&node.value_id).is_some());
        if !known {
            self.load(id).await; // the tree is older than the app's screen
        }
        self.select(id, &node.value_id).await;
    }

    /// Switches the select mode in the app (CA-07).
    pub async fn set_select_mode(&self, id: &SessionId, on: bool) {
        let Some((isolate_id, _)) = self.lock().get(id).and_then(Insp::target) else { return };
        let result = self.gateway.set_select_mode(id, &isolate_id, on).await;
        if let Some(i) = self.lock().get_mut(id) {
            match result {
                Ok(()) => (i.select_mode, i.failure) = (on, None),
                Err(e) => i.failure = Some(e),
            }
        }
    }

    pub async fn set_summary_only(&self, id: &SessionId, on: bool) {
        if let Some(i) = self.lock().get_mut(id) {
            i.tree.set_summary_only(on);
        }
        self.load(id).await;
    }

    /// Fetches the children of a node loaded without them.
    pub async fn expand(&self, id: &SessionId, value_id: &str) {
        let Some((isolate_id, Some(group))) = self.lock().get(id).and_then(Insp::target) else { return };
        let result = self.gateway.children(id, &isolate_id, &group, value_id).await;
        if let Some(i) = self.lock().get_mut(id) {
            match result {
                // Same group: an answer for an older tree would point to disposed ids.
                Ok(children) if i.tree.group() == Some(&group) => i.tree.set_children(value_id, children),
                Ok(_) => {}
                Err(e) => i.failure = Some(e),
            }
        }
    }

    /// Asks the IDE to open where the widget was created (CA-09).
    pub fn open_in_editor(&self, id: &SessionId, value_id: &str) {
        let location = self.lock().get(id).and_then(|i| i.tree.find(value_id)?.creation_location.clone());
        if let Some(location) = location {
            self.bus.publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location });
        }
    }
}
