//! Raiz de composição: cria os adaptadores, injeta nos casos de uso e liga o barramento.
use crate::contexts::bridge::application::BridgeService;
use crate::contexts::bridge::infrastructure::{FileDiscoveryStore, SecureTokenGenerator, WebSocketBridgeTransport};
use crate::contexts::bridge::presentation as bridge_ui;
use crate::contexts::console::application::ConsoleService;
use crate::contexts::console::infrastructure::{VmConsoleGateway, lookup_in};
use crate::contexts::console::presentation::ConsolePanel;
use crate::contexts::network::application::{NetworkService, POLL_INTERVAL};
use crate::contexts::network::infrastructure::VmNetworkGateway;
use crate::contexts::network::presentation::NetworkPanel;
use crate::contexts::session::application::{SessionService, VmChannels};
use crate::contexts::session::infrastructure::VmServiceGatewayImpl;
use crate::contexts::session::presentation as session_ui;
use crate::shared_kernel::{EventBus, theme};
use eframe::egui;
use std::sync::Arc;
use std::time::Duration;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const REPAINT_EVERY: Duration = Duration::from_millis(100);

struct Services {
    bridge: Arc<BridgeService>,
    sessions: Arc<SessionService>,
    console: Arc<ConsoleService>,
    network: Arc<NetworkService>,
}

/// Wires every context to the bus and starts the bridge.
async fn compose() -> Result<Services, String> {
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), HANDSHAKE_TIMEOUT);
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let console = ConsoleService::new(Arc::new(VmConsoleGateway::new(lookup_in(channels.clone()))), bus.clone());
    let network = NetworkService::new(Arc::new(VmNetworkGateway::new(channels)), bus.clone(), POLL_INTERVAL);
    let bridge = BridgeService::new(
        Arc::new(WebSocketBridgeTransport::default()),
        Arc::new(FileDiscoveryStore::new(FileDiscoveryStore::default_dir()?)),
        Arc::new(SecureTokenGenerator),
        bus,
        env!("CARGO_PKG_VERSION"),
    );
    // Subscribers first, so no event published by the bridge is missed.
    sessions.start();
    console.start();
    network.start();
    bridge.start().await?;
    Ok(Services { bridge, sessions, console, network })
}

#[derive(PartialEq)]
enum Tab {
    Console,
    Network,
}

struct FlaskApp {
    svc: Services,
    rt: Arc<tokio::runtime::Runtime>,
    tab: Tab,
    console: ConsolePanel,
    network: NetworkPanel,
}

impl Tab {
    const ALL: [(Tab, &'static str); 2] = [(Tab::Console, "Console"), (Tab::Network, "Network")];
}

impl eframe::App for FlaskApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(REPAINT_EVERY); // read models are polled; no per-change plumbing
        let snap = self.svc.sessions.current();
        egui::TopBottomPanel::bottom("bridge")
            .exact_height(theme::STATUS_BAR_HEIGHT)
            .frame(theme::bar(theme::SIDEBAR, egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| bridge_ui::show(ui, &self.svc.bridge.current()));
        egui::SidePanel::left("sessions")
            .default_width(240.0)
            .frame(theme::bar(theme::SIDEBAR, egui::Margin::symmetric(8, 12)))
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("flask").size(17.0).strong());
                });
                ui.add_space(10.0);
                for (tab, label) in Tab::ALL {
                    let icon = if tab == Tab::Console { theme::Icon::Terminal } else { theme::Icon::Network };
                    if theme::nav_item(ui, icon, label, self.tab == tab) {
                        self.tab = tab;
                    }
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(theme::muted("Apps"));
                });
                match session_ui::show(ui, &snap) {
                    Some(session_ui::SidebarAction::Select(id)) => self.svc.sessions.select(&id),
                    Some(session_ui::SidebarAction::Remove(id)) => self.svc.sessions.remove(&id),
                    None => {}
                }
            });
        let title = Tab::ALL.iter().find(|(t, _)| *t == self.tab).map_or("", |(_, l)| l);
        egui::TopBottomPanel::top("title")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(theme::bar(theme::SURFACE, egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(egui::RichText::new(title).size(15.0).strong());
                    if let Some(s) = snap.sessions.iter().find(|s| snap.active_id.as_ref() == Some(&s.id)) {
                        theme::tag(ui, &s.name, theme::TEXT_SOFT);
                    }
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
            let id = snap.active_id.as_ref();
            if id.is_none() {
                theme::empty_card(ui, "Nenhum app Flutter em execução", session_ui::EMPTY_STATE);
                return;
            }
            match self.tab {
                Tab::Console => self.console.show(ui, &self.svc.console, id),
                Tab::Network => self.network.show(ui, &self.svc.network, id),
            }
        });
    }

    // Removes bridge.json before exit (SPEC-0001 CA-02).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.svc.sessions.stop();
        self.svc.console.stop();
        self.svc.network.stop();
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
        viewport: egui::ViewportBuilder::default().with_title("Flask").with_inner_size([1100.0, 720.0]),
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
                network: NetworkPanel::default(),
            }))
        }),
    )
}
