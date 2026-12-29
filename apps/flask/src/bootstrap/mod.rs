//! Raiz de composição: cria os adaptadores, injeta nos casos de uso e liga o barramento.
use crate::contexts::accessibility::application::AccessibilityService;
use crate::contexts::accessibility::infrastructure::VmAccessibilityGateway;
use crate::contexts::accessibility::presentation::AccessibilityPanel;
use crate::contexts::app_size::application::AppSizeService;
use crate::contexts::app_size::infrastructure::LocalSizeFileReader;
use crate::contexts::app_size::presentation::AppSizePanel;
use crate::contexts::bridge::application::{BridgeService, BridgeTiming, DebugLauncher};
use crate::contexts::bridge::infrastructure::{
    FileDiscoveryStore, LocalProjectFiles, SecureTokenGenerator, WebSocketBridgeTransport,
};
use crate::contexts::bridge::presentation as bridge_ui;
use crate::contexts::call_stack::application::CallStackService;
use crate::contexts::call_stack::infrastructure::VmCallStackGateway;
use crate::contexts::call_stack::presentation::CallStackPanel;
use crate::contexts::console::application::ConsoleService;
use crate::contexts::console::infrastructure::{VmConsoleGateway, lookup_in};
use crate::contexts::console::presentation::ConsolePanel;
use crate::contexts::cpu_profiler::application::{CpuProfilerService, MAX_RECORDING};
use crate::contexts::cpu_profiler::infrastructure::VmCpuGateway;
use crate::contexts::cpu_profiler::presentation::CpuPanel;
use crate::contexts::deep_links::application::DeepLinksService;
use crate::contexts::deep_links::infrastructure::FlutterCliAnalyzer;
use crate::contexts::deep_links::presentation::DeepLinksPanel;
use crate::contexts::inspector::application::InspectorService;
use crate::contexts::inspector::infrastructure::VmInspectorGateway;
use crate::contexts::inspector::presentation::InspectorPanel;
use crate::contexts::memory::application::{MemoryService, POLL_INTERVAL as MEMORY_POLL_INTERVAL};
use crate::contexts::memory::infrastructure::VmMemoryGateway;
use crate::contexts::memory::presentation::MemoryPanel;
use crate::contexts::network::application::{NetworkService, POLL_INTERVAL};
use crate::contexts::network::infrastructure::VmNetworkGateway;
use crate::contexts::network::presentation::NetworkPanel;
use crate::contexts::performance::application::PerformanceService;
use crate::contexts::performance::infrastructure::VmPerformanceGateway;
use crate::contexts::performance::presentation::PerformancePanel;
use crate::contexts::session::application::{SessionService, SessionsSnapshot, VmChannels};
use crate::contexts::session::infrastructure::VmServiceGatewayImpl;
use crate::contexts::session::presentation as session_ui;
use crate::contexts::session::public::{BuildMode, SessionStatus};
use crate::contexts::settings::presentation as settings_ui;
use crate::contexts::update::application::UpdateService;
use crate::contexts::update::domain::{AppVersion, UpdateState};
use crate::contexts::update::infrastructure::{BundleInstaller, GithubReleaseFeed};
use crate::contexts::update::presentation as about_ui;
use crate::shared_kernel::{AtomicFile, EventBus, LocalAppendFile, Preferences, SystemClock, theme};
use eframe::egui;
use std::sync::Arc;
use std::time::Duration;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const REPAINT_EVERY: Duration = Duration::from_millis(100);

struct Services {
    bridge: Arc<BridgeService>,
    launcher: Arc<DebugLauncher>,
    sessions: Arc<SessionService>,
    console: Arc<ConsoleService>,
    network: Arc<NetworkService>,
    cpu: Arc<CpuProfilerService>,
    memory: Arc<MemoryService>,
    performance: Arc<PerformanceService>,
    inspector: Arc<InspectorService>,
    accessibility: Arc<AccessibilityService>,
    app_size: Arc<AppSizeService>,
    deep_links: Arc<DeepLinksService>,
    call_stack: Arc<CallStackService>,
    update: Arc<UpdateService>,
}

/// `preferences.json`, in the same folder as `bridge.json`.
fn preferences() -> Option<Preferences> {
    FileDiscoveryStore::default_dir().ok().map(|d| Preferences::new(d.join("preferences.json")))
}

/// Wires every context to the bus and starts the bridge.
async fn compose() -> Result<Services, String> {
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), HANDSHAKE_TIMEOUT);
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let console = ConsoleService::new(
        Arc::new(VmConsoleGateway::new(lookup_in(channels.clone()))),
        Arc::new(AtomicFile),
        Arc::new(LocalAppendFile),
        bus.clone(),
    );
    let network = NetworkService::new(
        Arc::new(VmNetworkGateway::new(channels.clone())),
        Arc::new(AtomicFile),
        bus.clone(),
        POLL_INTERVAL,
    );
    let cpu = CpuProfilerService::new(Arc::new(VmCpuGateway::new(channels.clone())), bus.clone(), MAX_RECORDING);
    let memory =
        MemoryService::new(Arc::new(VmMemoryGateway::new(channels.clone())), bus.clone(), MEMORY_POLL_INTERVAL);
    let performance = PerformanceService::new(
        Arc::new(VmPerformanceGateway::new(channels.clone())),
        Arc::new(AtomicFile),
        bus.clone(),
    );
    let inspector =
        InspectorService::new(Arc::new(VmInspectorGateway::new(channels.clone())), performance.clone(), bus.clone());
    let accessibility = AccessibilityService::new(
        Arc::new(VmAccessibilityGateway::new(channels.clone())),
        Arc::new(SystemClock),
        bus.clone(),
    );
    let app_size = AppSizeService::new(Arc::new(LocalSizeFileReader));
    let deep_links = DeepLinksService::new(Arc::new(FlutterCliAnalyzer::default()), Arc::new(SystemClock));
    let call_stack = CallStackService::new(Arc::new(VmCallStackGateway::new(channels)), bus.clone());
    let bridge = BridgeService::new(
        Arc::new(WebSocketBridgeTransport::default()),
        Arc::new(FileDiscoveryStore::new(FileDiscoveryStore::default_dir()?)),
        Arc::new(SecureTokenGenerator),
        bus.clone(),
        env!("CARGO_PKG_VERSION"),
        BridgeTiming::default(),
    );
    let launcher = DebugLauncher::new(bridge.clone(), Arc::new(LocalProjectFiles), bus);
    // A Cargo version that is not MAJOR.MINOR.PATCH fails the SPEC-0035 CA-14 test first.
    let running = AppVersion::parse(env!("CARGO_PKG_VERSION")).expect("CARGO_PKG_VERSION is MAJOR.MINOR.PATCH");
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_default();
    let update = UpdateService::new(
        Arc::new(GithubReleaseFeed::new(running)),
        Arc::new(BundleInstaller::default()),
        Arc::new(SystemClock),
        running,
        &exe,
        preferences(),
    );
    // Subscribers first, so no event published by the bridge is missed.
    sessions.start();
    console.start();
    network.start();
    cpu.start();
    memory.start();
    performance.start();
    inspector.start();
    accessibility.start();
    call_stack.start();
    launcher.start();
    bridge.start().await?;
    update.start(); // once per opening, if the policy allows (SPEC-0035 CA-05, SPEC-0041 CA-04)
    Ok(Services {
        bridge,
        launcher,
        sessions,
        console,
        network,
        cpu,
        memory,
        performance,
        inspector,
        accessibility,
        app_size,
        deep_links,
        call_stack,
        update,
    })
}

#[derive(PartialEq)]
enum Tab {
    Console,
    Network,
    Cpu,
    Memory,
    Performance,
    Inspector,
    Accessibility,
    AppSize,
    DeepLinks,
    CallStack,
    Bridge,
    Settings,
    About,
}

struct FlaskApp {
    svc: Services,
    rt: Arc<tokio::runtime::Runtime>,
    tab: Tab,
    console: ConsolePanel,
    network: NetworkPanel,
    cpu: CpuPanel,
    memory: MemoryPanel,
    performance: PerformancePanel,
    inspector: InspectorPanel,
    accessibility: AccessibilityPanel,
    app_size: AppSizePanel,
    deep_links: DeepLinksPanel,
    call_stack: CallStackPanel,
    bridge: bridge_ui::BridgePanel,
    launch: bridge_ui::LaunchPanel,
    sidebar: session_ui::Sidebar,
}

impl Tab {
    /// In groups: the running app, its performance, its UI, the project, the link to VS Code, Flask itself.
    const ALL: [(Tab, &'static str, theme::Icon); 13] = [
        (Tab::Console, "Debug console", theme::Icon::Terminal),
        (Tab::Network, "Requisições", theme::Icon::Network),
        (Tab::CallStack, "Call Stack", theme::Icon::Layers),
        (Tab::Cpu, "CPU", theme::Icon::Cpu),
        (Tab::Memory, "Memória", theme::Icon::Memory),
        (Tab::Performance, "Performance", theme::Icon::Performance),
        (Tab::Inspector, "Flutter Inspector", theme::Icon::Smartphone),
        (Tab::Accessibility, "Acessibilidade", theme::Icon::Accessibility),
        (Tab::AppSize, "App Size", theme::Icon::Package),
        (Tab::DeepLinks, "Deep Links", theme::Icon::Link),
        (Tab::Bridge, "VS Code Bridge", theme::Icon::Link),
        (Tab::Settings, "Configurações", theme::Icon::Settings),
        (Tab::About, "Sobre", theme::Icon::Info),
    ];
    /// Index of the first destination of each group after the first.
    const GROUP_STARTS: [usize; 5] = [3, 6, 8, 10, 11];
}

impl FlaskApp {
    /// `collapse` is the sidebar's collapse progress (SPEC-0039): below 1 everything keeps its
    /// expanded layout and the narrowing edge covers it; at 1 the sidebar is icons only.
    fn sidebar(&mut self, ui: &mut egui::Ui, snap: &SessionsSnapshot, collapse: f32, now: f64) {
        egui::TopBottomPanel::bottom("apps")
            .frame(theme::bar(theme::WELL, egui::Margin { left: 8, right: 8, top: 12, bottom: 12 }))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                let picker = &mut self.sidebar.picker;
                let action = if collapse >= 1.0 {
                    session_ui::show_compact(ui, snap, picker)
                } else {
                    at_width(ui, theme::SIDEBAR_WIDTH - 16.0, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(theme::small("Apps"));
                        });
                        ui.add_space(2.0);
                        // One card whatever the number of apps: the rest open in the picker (SPEC-0040).
                        session_ui::show(ui, snap, picker)
                    })
                };
                match action {
                    Some(session_ui::SidebarAction::Select(id)) => self.svc.sessions.select(&id),
                    Some(session_ui::SidebarAction::Remove(id)) => self.svc.sessions.remove(&id),
                    None => {}
                }
            });
        // Brand row as tall as the title bar, so their hairlines meet across the window. The right
        // margin centres the toggle in the collapsed width, so it rides the edge without a jump.
        egui::TopBottomPanel::top("brand")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(theme::bar(theme::WELL, egui::Margin { left: 16, right: 14, top: 0, bottom: 0 }))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                let row = ui.max_rect();
                let toggle = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    session_ui::sidebar_toggle(ui, self.sidebar.mode())
                });
                if toggle.inner {
                    self.sidebar.toggle(now);
                }
                if collapse < 1.0 {
                    // A child that takes no space: the brand is cut off by the toggle, never widens the sidebar.
                    let room =
                        egui::Rect::from_min_max(row.min, egui::pos2(toggle.response.rect.left() - 8.0, row.max.y));
                    let mut brand = ui.new_child(
                        egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    brand.set_clip_rect(room.intersect(ui.clip_rect()));
                    brand.spacing_mut().item_spacing.x = 8.0;
                    brand.add(theme::app_icon(22.0));
                    brand.label(egui::RichText::new("flask").size(16.0).strong().color(theme::HEADING));
                    brand.label(theme::small("debug tool"));
                }
            });
        let update_badge = about_ui::nav_badge(&self.svc.update.view().state);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 12)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (tab, label, icon)) in Tab::ALL.into_iter().enumerate() {
                    if Tab::GROUP_STARTS.contains(&i) {
                        ui.add_space(6.0);
                        let y = ui.cursor().top();
                        let x = ui.max_rect().x_range().shrink(12.0);
                        ui.painter().hline(x, y, egui::Stroke::new(1.0_f32, theme::BORDER));
                        ui.add_space(8.0);
                    }
                    let badge = update_badge.filter(|_| tab == Tab::About);
                    if theme::nav_item(ui, icon, label, self.tab == tab, badge, collapse) {
                        self.tab = tab;
                    }
                }
            });
        });
    }
}

impl FlaskApp {
    /// The "Configurações" tab (SPEC-0041): each value is read from and changed in its owner.
    fn settings(&mut self, ui: &mut egui::Ui, now: f64) {
        use settings_ui::{Current, SettingsAction, SettingsView};
        let update = self.svc.update.view();
        let unavailable = matches!(update.state, UpdateState::Unavailable(_));
        let view = SettingsView {
            update_unavailable: unavailable.then(|| about_ui::status_line(&update.state)),
            policy: Current { value: update.policy, unsaved: update.policy_unsaved },
            sidebar: Current { value: self.sidebar.mode(), unsaved: self.sidebar.unsaved().map(str::to_owned) },
            placement: Current { value: self.network.placement(), unsaved: self.network.unsaved().map(str::to_owned) },
        };
        let Some(action) = settings_ui::show(ui, &view) else { return };
        match action {
            SettingsAction::Policy(policy) => self.svc.update.set_policy(policy),
            SettingsAction::Sidebar(mode) => self.sidebar.set_mode(mode, now),
            SettingsAction::Placement(placement) => self.network.set_placement(placement),
        }
        ui.ctx().request_repaint(); // the choice shows on the next frame
    }
}

/// Lays `add` out `width` wide even when `ui` is narrower, the overflow cut off by the panel's clip,
/// and takes only the visible part of the space, so a narrowing panel is never pushed back out.
fn at_width<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, ui.available_height()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
    let inner = add(&mut child);
    let used = child.min_rect();
    ui.advance_cursor_after_rect(used.intersect(egui::Rect::everything_left_of(ui.max_rect().right())));
    inner
}

impl eframe::App for FlaskApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(REPAINT_EVERY); // read models are polled; no per-change plumbing
        let snap = self.svc.sessions.current();
        let bridge = self.svc.bridge.current();
        let active = snap.sessions.iter().find(|s| snap.active_id.as_ref() == Some(&s.id));
        egui::TopBottomPanel::bottom("status")
            .exact_height(theme::STATUS_BAR_HEIGHT)
            .frame(theme::bar(theme::WELL, egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    bridge_ui::show(ui, &bridge, snap.active_id.as_ref());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let target = active.map(|s| &s.target);
                        let versions = session_ui::versions_line(env!("CARGO_PKG_VERSION"), target);
                        ui.label(theme::mono(versions).size(11.0).color(theme::MUTED));
                    });
                });
            });
        let now = ctx.input(|i| i.time);
        let collapse = self.sidebar.progress(now);
        if self.sidebar.is_animating(now) {
            ctx.request_repaint();
        }
        egui::SidePanel::left("nav")
            .exact_width(session_ui::sidebar_width(collapse))
            .resizable(false)
            .frame(theme::bar(theme::WELL, egui::Margin::ZERO))
            .show(ctx, |ui| self.sidebar(ui, &snap, collapse, now));
        let title = Tab::ALL.iter().find(|(t, ..)| *t == self.tab).map_or("", |(_, l, _)| l);
        egui::TopBottomPanel::top("title")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(theme::bar(theme::BG, egui::Margin::symmetric(20, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(egui::RichText::new(title).size(15.0).strong().color(theme::HEADING));
                    if let Some(s) = active {
                        theme::tag(ui, &s.name, theme::TAG_TEXT);
                    }
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
            if self.tab == Tab::About {
                // Works without a session (SPEC-0035).
                let connected = snap.sessions.iter().any(|s| s.status == SessionStatus::Connected);
                match about_ui::show(ui, &self.svc.update.view(), connected) {
                    Some(about_ui::AboutAction::Check) => self.svc.update.check(),
                    Some(about_ui::AboutAction::Install) => self.svc.update.install(),
                    Some(about_ui::AboutAction::Restart) => match self.svc.update.restart() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close), // `on_exit` still runs
                        Err(e) => eprintln!("Flask não conseguiu agendar o reinício: {e}"),
                    },
                    None => {}
                }
                return;
            }
            if self.tab == Tab::Settings {
                return self.settings(ui, now); // Flask's own, no session (SPEC-0041)
            }
            if self.tab == Tab::AppSize {
                return self.app_size.show(ui, &self.svc.app_size); // works on local files, no session (SPEC-0013)
            }
            if self.tab == Tab::Bridge {
                // Works without a session (SPEC-0023).
                match self.bridge.show(ui, &bridge) {
                    Some(bridge_ui::BridgeAction::TestConnection) => self.svc.bridge.test_connection(),
                    Some(bridge_ui::BridgeAction::Disconnect(id)) => {
                        let svc = self.svc.bridge.clone();
                        tokio::spawn(async move { svc.disconnect(&id).await });
                    }
                    Some(bridge_ui::BridgeAction::Restart) => {
                        let svc = self.svc.bridge.clone();
                        tokio::spawn(async move {
                            let _ = svc.restart().await; // on failure the bridge shows as disconnected
                        });
                    }
                    None => {}
                }
                return;
            }
            if self.tab == Tab::DeepLinks {
                let project = active.and_then(|s| s.workspace_folder.as_deref());
                return self.deep_links.show(ui, &self.svc.deep_links, project); // reads the project folder (SPEC-0014)
            }
            let Some(id) = snap.active_id.as_ref() else {
                if bridge.connected() {
                    let launcher = self.svc.launcher.clone();
                    match self.launch.show(ui, &launcher.current()) {
                        Some(bridge_ui::LaunchAction::Run { link_id, folder_uri }) => {
                            tokio::spawn(async move { launcher.run(&link_id, &folder_uri).await });
                        }
                        Some(bridge_ui::LaunchAction::Refresh) => {
                            tokio::spawn(async move { launcher.refresh().await });
                        }
                        None => {}
                    }
                } else if !snap.sessions.is_empty() {
                    session_ui::empty(ui);
                } else {
                    bridge_ui::disconnected(ui);
                }
                return;
            };
            match self.tab {
                Tab::Console => self.console.show(ui, &self.svc.console, Some(id)),
                Tab::Network => self.network.show(ui, &self.svc.network, Some(id)),
                Tab::Memory => self.memory.show(ui, &self.svc.memory, id),
                Tab::Performance => {
                    let debug = active.is_some_and(|s| s.build_mode == Some(BuildMode::Debug));
                    self.performance.show(ui, &self.svc.performance, id, debug);
                }
                Tab::Inspector => {
                    let debug = active.is_some_and(|s| s.build_mode == Some(BuildMode::Debug));
                    self.inspector.show(ui, &self.svc.inspector, id, debug);
                }
                Tab::Accessibility => {
                    let debug = active.is_some_and(|s| s.build_mode == Some(BuildMode::Debug));
                    self.accessibility.show(ui, &self.svc.accessibility, id, debug);
                }
                Tab::AppSize | Tab::DeepLinks | Tab::Bridge | Tab::Settings | Tab::About => {}
                Tab::CallStack => self.call_stack.show(ui, &self.svc.call_stack, id),
                Tab::Cpu => {
                    let debug = active.is_some_and(|s| s.build_mode == Some(BuildMode::Debug));
                    self.cpu.show(ui, &self.svc.cpu, id, debug);
                }
            }
        });
    }

    // Removes bridge.json before exit (SPEC-0001 CA-02).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.svc.sessions.stop();
        self.svc.console.stop();
        self.svc.network.stop();
        self.svc.cpu.stop_all();
        self.svc.memory.stop();
        self.svc.performance.stop();
        self.svc.inspector.stop();
        self.svc.call_stack.stop();
        self.rt.block_on(self.svc.accessibility.stop()); // no semantics handle outlives Flask (SPEC-0012)
        self.rt.block_on(self.svc.bridge.stop());
    }
}

pub fn run() -> eframe::Result {
    let rt = Arc::new(tokio::runtime::Runtime::new().expect("tokio runtime"));
    let _guard = rt.enter(); // panels call `tokio::spawn` from the UI thread
    let svc = match rt.block_on(compose()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Flask não conseguiu iniciar a bridge: {e}");
            std::process::exit(1);
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Flask")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(eframe::icon_data::from_png_bytes(theme::APP_ICON).expect("bundled PNG icon")),
        ..Default::default()
    };
    eframe::run_native(
        "Flask",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(FlaskApp {
                svc,
                rt,
                tab: Tab::Console,
                console: ConsolePanel::default(),
                network: NetworkPanel::new(preferences()),
                cpu: CpuPanel::default(),
                memory: MemoryPanel::default(),
                performance: PerformancePanel::default(),
                inspector: InspectorPanel::default(),
                accessibility: AccessibilityPanel::default(),
                app_size: AppSizePanel::default(),
                deep_links: DeepLinksPanel::default(),
                call_stack: CallStackPanel::default(),
                bridge: bridge_ui::BridgePanel::default(),
                launch: bridge_ui::LaunchPanel::default(),
                sidebar: session_ui::Sidebar::new(preferences()),
            }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0041_ca_13_settings_is_the_one_before_last_in_the_group_of_about() {
        let labels = Tab::ALL.map(|(_, label, _)| label);
        assert_eq!(labels[labels.len() - 2..], ["Configurações", "Sobre"]);
        assert_eq!(*Tab::GROUP_STARTS.last().unwrap(), labels.len() - 2);
    }
}
