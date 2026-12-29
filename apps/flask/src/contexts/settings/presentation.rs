//! Aba "Configurações" (SPEC-0041 seção 8): as escolhas que valem para o Flask inteiro.
use crate::contexts::network::public::DetailPlacement;
use crate::contexts::session::public::SidebarMode;
use crate::contexts::update::public::UpdatePolicy;
use crate::shared_kernel::theme;
use eframe::egui;

const POLICIES: [(UpdatePolicy, &str, &str); 3] = [
    (UpdatePolicy::Automatic, "Instalar automaticamente", "Busca ao abrir, baixa e instala. Você só reinicia."),
    (UpdatePolicy::Notify, "Só avisar", "Busca ao abrir e espera você mandar instalar."),
    (UpdatePolicy::Manual, "Não buscar", "Só busca quando você clicar em Buscar atualizações, na aba Sobre."),
];
const SIDEBAR_MODES: [(SidebarMode, &str); 2] =
    [(SidebarMode::Expanded, "Expandido"), (SidebarMode::Collapsed, "Recolhido")];
const PLACEMENTS: [(DetailPlacement, &str); 2] =
    [(DetailPlacement::Bottom, "Embaixo da tabela"), (DetailPlacement::Right, "À direita da tabela")];

/// A setting's value in force and why its last choice was not saved, if it was not.
pub struct Current<T> {
    pub value: T,
    pub unsaved: Option<String>,
}

pub struct SettingsView {
    pub policy: Current<UpdatePolicy>,
    /// The "Atualização indisponível" line, where Flask cannot replace itself.
    pub update_unavailable: Option<String>,
    pub sidebar: Current<SidebarMode>,
    pub placement: Current<DetailPlacement>,
}

/// The option pressed; the current one too, which saves it again after a failed write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    Policy(UpdatePolicy),
    Sidebar(SidebarMode),
    Placement(DetailPlacement),
}

pub fn unsaved_line(reason: &str) -> String {
    format!("Não foi possível salvar: {reason}. A escolha vale até o Flask fechar.")
}

/// Draws the tab; returns the option pressed, if any.
pub fn show(ui: &mut egui::Ui, view: &SettingsView) -> Option<SettingsAction> {
    let mut action = None;
    theme::reading_column(ui, |ui| {
        theme::panel().inner_margin(egui::Margin::ZERO).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            section(ui, "Atualizações", |ui| {
                setting(ui, "Quando houver uma versão nova", view.policy.unsaved.as_deref(), |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    for (policy, label, description) in POLICIES {
                        if theme::radio(ui, view.policy.value == policy, label, Some(description)) {
                            action = Some(SettingsAction::Policy(policy));
                        }
                    }
                });
                if let Some(line) = &view.update_unavailable {
                    note(ui, theme::Icon::Info, theme::MUTED, theme::TEXT_SOFT, line);
                }
            });
            theme::seam(ui);
            section(ui, "Interface", |ui| {
                setting(ui, "Menu lateral", view.sidebar.unsaved.as_deref(), |ui| {
                    if let Some(mode) = pair(ui, SIDEBAR_MODES, view.sidebar.value) {
                        action = Some(SettingsAction::Sidebar(mode));
                    }
                });
                ui.add_space(8.0);
                setting(ui, "Detalhes da requisição", view.placement.unsaved.as_deref(), |ui| {
                    if let Some(placement) = pair(ui, PLACEMENTS, view.placement.value) {
                        action = Some(SettingsAction::Placement(placement));
                    }
                });
            });
        });
    });
    action
}

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 12.0;
        ui.label(egui::RichText::new(title).size(15.0).strong().color(theme::HEADING));
        add(ui);
    });
}

/// A setting's name over its options, and under them why the choice was not saved.
fn setting(ui: &mut egui::Ui, name: &str, unsaved: Option<&str>, options: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(egui::RichText::new(name).size(13.0).color(theme::TEXT_SOFT));
        ui.vertical(options);
        if let Some(reason) = unsaved {
            note(ui, theme::Icon::Alert, theme::RED, theme::RED, &unsaved_line(reason));
        }
    });
}

/// Two short options side by side; returns the one pressed.
fn pair<T: Copy + PartialEq>(ui: &mut egui::Ui, options: [(T, &str); 2], current: T) -> Option<T> {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        let mut pressed = None;
        for (value, label) in options {
            if theme::radio(ui, value == current, label, None) {
                pressed = Some(value);
            }
        }
        pressed
    })
    .inner
}

fn note(ui: &mut egui::Ui, icon: theme::Icon, tint: egui::Color32, ink: egui::Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let slot = ui.allocate_exact_size(egui::vec2(14.0, 18.0), egui::Sense::hover()).0;
        icon.image(14.0, tint).paint_at(ui, egui::Rect::from_center_size(slot.center(), egui::vec2(14.0, 14.0)));
        let line = egui::RichText::new(text).size(12.0).line_height(Some(18.0)).color(ink);
        ui.add(egui::Label::new(line).wrap());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contexts::network::presentation::NetworkPanel;
    use crate::contexts::session::presentation::Sidebar;
    use crate::shared_kernel::Preferences;
    use egui::accesskit::{Role, Toggled};

    fn prefs(name: &str) -> Preferences {
        let dir = std::env::temp_dir().join(format!("flask-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Preferences::new(dir.join("preferences.json"))
    }

    /// The tab in a headless 960x600 window, read as a screen reader reads it.
    struct Screen {
        ctx: egui::Context,
        time: f64,
        /// Name, whether it is marked, and place of every option, in reading order.
        options: Vec<(String, bool, egui::Rect)>,
        texts: Vec<String>,
    }

    impl Screen {
        fn new() -> Self {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            ctx.enable_accesskit();
            Self { ctx, time: 0.0, options: vec![], texts: vec![] }
        }

        fn frame(&mut self, view: &SettingsView, events: Vec<egui::Event>) -> Option<SettingsAction> {
            self.time += 0.2;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 600.0));
            let input =
                egui::RawInput { screen_rect: Some(screen), time: Some(self.time), events, ..Default::default() };
            let mut action = None;
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| action = show(ui, view));
            });
            let tree = out.platform_output.accesskit_update.expect("accesskit is on");
            self.options = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::RadioButton)
                .map(|(_, n)| {
                    let b = n.bounds().unwrap();
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    (n.label().unwrap().to_string(), n.toggled() == Some(Toggled::True), rect)
                })
                .collect();
            self.options.sort_by(|(_, _, a), (_, _, b)| (a.top(), a.left()).partial_cmp(&(b.top(), b.left())).unwrap());
            self.texts = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
            action
        }

        fn marked(&mut self, view: &SettingsView) -> Vec<String> {
            for _ in 0..3 {
                self.frame(view, vec![]); // the theme's fonts load on the second frame
            }
            self.options.iter().filter(|(_, on, _)| *on).map(|(n, ..)| n.clone()).collect()
        }

        fn click(&mut self, view: &SettingsView, name: &str) -> Option<SettingsAction> {
            self.marked(view);
            let at = self.options.iter().find(|(n, ..)| n == name).expect(name).2.center();
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(view, vec![egui::Event::PointerMoved(at)]);
            self.frame(view, vec![button(true)]);
            self.frame(view, vec![button(false)])
        }

        fn key(&mut self, view: &SettingsView, key: egui::Key) -> Option<SettingsAction> {
            let press = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            self.frame(view, vec![press(true), press(false)])
        }
    }

    fn view(sidebar: &Sidebar, network: &NetworkPanel) -> SettingsView {
        SettingsView {
            policy: Current { value: UpdatePolicy::Automatic, unsaved: None },
            update_unavailable: None,
            sidebar: Current { value: sidebar.mode(), unsaved: sidebar.unsaved().map(str::to_string) },
            placement: Current { value: network.placement(), unsaved: network.unsaved().map(str::to_string) },
        }
    }

    #[test]
    fn spec_0041_ca_10_the_sidebar_mode_is_one_value_in_the_tab_and_on_its_button() {
        let prefs = || prefs("ca10");
        let (mut sidebar, network) = (Sidebar::new(Some(prefs())), NetworkPanel::default());
        let mut screen = Screen::new();
        let pressed = screen.click(&view(&sidebar, &network), "Recolhido");
        assert_eq!(pressed, Some(SettingsAction::Sidebar(SidebarMode::Collapsed)));
        sidebar.set_mode(SidebarMode::Collapsed, 1.0);
        assert_eq!(sidebar.mode(), SidebarMode::Collapsed);
        assert!(screen.marked(&view(&sidebar, &network)).contains(&"Recolhido".to_string()));
        sidebar.toggle(2.0); // the button on the sidebar
        let marked = screen.marked(&view(&sidebar, &network));
        assert!(marked.contains(&"Expandido".to_string()) && !marked.contains(&"Recolhido".to_string()), "{marked:?}");
    }

    #[test]
    fn spec_0041_ca_10_and_11_choices_are_saved() {
        let path = std::env::temp_dir().join(format!("flask-settings-saved-{}/preferences.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let prefs = || Some(Preferences::new(path.clone()));
        Sidebar::new(prefs()).set_mode(SidebarMode::Collapsed, 1.0);
        NetworkPanel::new(prefs()).set_placement(DetailPlacement::Right);
        assert_eq!(Sidebar::new(prefs()).mode(), SidebarMode::Collapsed);
        assert_eq!(NetworkPanel::new(prefs()).placement(), DetailPlacement::Right);
    }

    #[test]
    fn spec_0041_ca_11_the_detail_placement_is_one_value_in_the_tab_and_in_requests() {
        let (sidebar, mut network) = (Sidebar::new(None), NetworkPanel::new(Some(prefs("ca11"))));
        let mut screen = Screen::new();
        let pressed = screen.click(&view(&sidebar, &network), "À direita da tabela");
        assert_eq!(pressed, Some(SettingsAction::Placement(DetailPlacement::Right)));
        network.set_placement(DetailPlacement::Right);
        assert!(screen.marked(&view(&sidebar, &network)).contains(&"À direita da tabela".to_string()));
        network.set_placement(DetailPlacement::Bottom); // what "Detalhes embaixo" does
        assert!(screen.marked(&view(&sidebar, &network)).contains(&"Embaixo da tabela".to_string()));
    }

    #[test]
    fn spec_0041_ca_09_a_choice_that_was_not_saved_says_so_until_it_is() {
        let dir = std::env::temp_dir().join(format!("flask-settings-ca09-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&dir);
        std::fs::write(&dir, "").unwrap(); // a file where the folder should be: no write can work
        let prefs = || Some(Preferences::new(dir.join("preferences.json")));
        let (mut sidebar, mut network) = (Sidebar::new(prefs()), NetworkPanel::new(prefs()));
        sidebar.set_mode(SidebarMode::Collapsed, 1.0);
        network.set_placement(DetailPlacement::Right);
        assert_eq!((sidebar.mode(), network.placement()), (SidebarMode::Collapsed, DetailPlacement::Right));
        let shown = |screen: &Screen| screen.texts.iter().filter(|t| t.starts_with("Não foi possível salvar")).count();
        let mut screen = Screen::new();
        screen.marked(&view(&sidebar, &network));
        assert_eq!(shown(&screen), 2, "{:?}", screen.texts);
        std::fs::remove_file(&dir).unwrap();
        sidebar.set_mode(SidebarMode::Collapsed, 2.0); // the current option again
        network.set_placement(DetailPlacement::Bottom);
        screen.marked(&view(&sidebar, &network));
        assert_eq!(shown(&screen), 0, "{:?}", screen.texts);
        assert_eq!(Sidebar::new(prefs()).mode(), SidebarMode::Collapsed);
        assert_eq!(
            unsaved_line("disco cheio"),
            "Não foi possível salvar: disco cheio. A escolha vale até o Flask fechar."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spec_0041_section_8_options_work_by_mouse_and_keyboard_and_the_update_line_shows() {
        let mut v = view(&Sidebar::new(None), &NetworkPanel::default());
        v.update_unavailable = Some("Atualização indisponível: teste.".into());
        let mut screen = Screen::new();
        assert_eq!(screen.marked(&v), ["Instalar automaticamente", "Expandido", "Embaixo da tabela"]);
        assert_eq!(screen.options.len(), 7);
        assert!(screen.texts.iter().any(|t| t == "Atualização indisponível: teste."));
        assert_eq!(screen.click(&v, "Só avisar"), Some(SettingsAction::Policy(UpdatePolicy::Notify)));
        // Three Tabs reach the third option: the descriptions are no stops of their own.
        for _ in 0..3 {
            screen.key(&v, egui::Key::Tab);
        }
        assert_eq!(screen.key(&v, egui::Key::Space), Some(SettingsAction::Policy(UpdatePolicy::Manual)));
        assert_eq!(screen.key(&v, egui::Key::Enter), Some(SettingsAction::Policy(UpdatePolicy::Manual)));
    }
}
