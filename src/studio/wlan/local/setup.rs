//! Guided setup from Send to Machine for a stick on the local network:
//! Wi-Fi, its address, then the button.
use super::*;
use crate::{dialog, theme};
use connect::{W, discovery_back, progress_steps, setup_help_link, stick_screen};
use egui::{Sense, Ui, pos2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Step {
    #[default]
    Wifi,
    Address,
    Pair,
}

#[derive(Default)]
pub(super) struct Flow {
    step: Step,
    /// The machine selected when setup started.
    machine: Option<String>,
    address: String,
    /// Sticks that announced themselves, to pick instead of typing.
    found: Vec<Spotted>,
    checking: bool,
    pairing: bool,
    code_open: bool,
    code: String,
}

impl LocalPanel {
    fn pair(&mut self, ctx: &egui::Context, code: String) {
        self.setup.pairing = true;
        let host = self.setup.address.trim().to_owned();
        self.add(ctx, host, code);
    }
}

fn text_link(ui: &mut Ui, text: &str) -> bool {
    let r = ui
        .add(egui::Label::new(RichText::new(text).size(11.5).color(pal_ui(ui).accent)).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    r.clicked()
}

impl Studio {
    pub(in crate::wlan) fn use_local_link(&self, ui: &mut Ui) -> bool {
        self.offers_connect() && !self.has_connect_stick() && text_link(ui, tr("Use a local connection"))
    }

    pub(in crate::wlan) fn start_local_setup(&mut self) {
        let machine = self.send_profile().map(|p| p.id.clone());
        let local = &mut self.wlan.local;
        local.cancel_add();
        local.cancel_check();
        local.error = None;
        local.setup = Flow { machine, ..Default::default() };
        self.wlan.page = Page::Local;
    }

    fn finish_local_setup(&mut self) {
        let local = &mut self.wlan.local;
        local.cancel_add();
        local.cancel_check();
        local.error = None;
        local.setup = Flow::default();
        self.wlan.page = Page::Main;
        self.wlan.shown_page = Page::Main;
        self.wlan.slide = None;
    }

    pub(in crate::wlan) fn local_setup(&mut self, ctx: &egui::Context) {
        let local = &mut self.wlan.local;
        local.poll();
        if local.setup.step == Step::Address && local.setup.checking && !local.checking() {
            local.setup.checking = false;
            if local.checked.take().is_some() {
                local.setup.step = Step::Pair;
                local.pair(ctx, String::new());
            }
        }
        if local.setup.step == Step::Pair && local.setup.pairing && !local.adding() {
            local.setup.pairing = false;
            let host = local.setup.address.clone();
            let same = |h: &str| zigzag::machine::wlan::clean_host(h).eq_ignore_ascii_case(zigzag::machine::wlan::clean_host(&host));
            let added = local.sticks.iter().find(|s| same(&s.host)).map(|s| s.id.clone());
            if let (Some(id), None) = (added, &local.error) {
                let machine = local.setup.machine.clone();
                local.assign(&id, machine);
                self.finish_local_setup();
                ctx.request_repaint();
                return;
            }
        }
        let step = self.wlan.local.setup.step;
        let mut open = true;
        let area = ctx.content_rect();
        let id = egui::Id::unique("local-setup");
        let mut window = egui::Window::new(tr("Local connection")).id(id);
        if self.browse_send_open() {
            let layer = egui::LayerId::new(egui::Order::Foreground, id);
            ctx.memory_mut(|m| m.set_modal_layer(layer));
            window = window.order(layer.order);
        }
        let shown = window
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .title_frame(theme::title_frame(ctx))
            .frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(16)))
            .default_pos(pos2(area.right() - W - 46., area.top() + 70.))
            .default_width(W)
            .show(ctx, |ui| {
                ui.set_width(W);
                ui.spacing_mut().item_spacing.y = 8.;
                progress_steps(ui, &["Wi-Fi", tr("Address"), tr("Pair device")], step as usize, true);
                theme::hline(ui);
                ui.add_space(2.);
                match step {
                    Step::Wifi => self.local_wifi_page(ui),
                    Step::Address => self.local_address_page(ui),
                    Step::Pair => self.local_pair_page(ui),
                }
            });
        if !open {
            self.wlan.open = self.browse_send_open();
            self.finish_local_setup();
        } else if step == self.wlan.local.setup.step
            && self.wlan.page == Page::Local
            && let Some(w) = shown
            && discovery_back(ctx, w.response.rect)
        {
            match step {
                Step::Wifi => self.finish_local_setup(),
                Step::Address => self.wlan.local.setup.step = Step::Wifi,
                Step::Pair => {
                    let local = &mut self.wlan.local;
                    local.cancel_add();
                    local.error = None;
                    local.setup.pairing = false;
                    local.setup.step = Step::Address;
                }
            }
        }
    }

    fn local_wifi_page(&mut self, ui: &mut Ui) {
        ui.horizontal_top(|ui| {
            ui.add_space(4.);
            stick_screen(ui, true, false);
            ui.add_space(6.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 7.;
                ui.label(RichText::new(tr("Set up Wi-Fi")).size(16.).strong());
                ui.label(tr("Plug the stick into your machine. If it isn't on your Wi-Fi yet, join its setup network on your phone and choose your 2.4 GHz network."));
                ui.label(RichText::new(tr("Already on your Wi-Fi? Go on to the next step.")).size(11.5).color(pal_ui(ui).secondary));
            });
        });
        theme::hline(ui);
        dialog::buttons(ui, |ui| {
            if dialog::primary(ui, tr("Next"), true).clicked() {
                self.wlan.local.setup.step = Step::Address;
            }
            if dialog::secondary(ui, tr("Cancel")).clicked() {
                self.finish_local_setup();
            }
        });
    }

    fn local_address_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let local = &mut self.wlan.local;
        ui.label(RichText::new(tr("Find the stick")).size(16.).strong());
        let mut picked = None;
        for stick in &local.setup.found {
            if setup_help_link(ui, &format!("{} · {}", stick.name, stick.host)) {
                picked = Some(stick.host.clone());
            }
        }
        if let Some(host) = picked {
            local.setup.address = host;
        }
        let checking = local.setup.checking;
        let field = ui.add_enabled(
            !checking,
            egui::TextEdit::singleline(&mut local.setup.address)
                .hint_text("192.168.1.50")
                .desired_width(f32::INFINITY),
        );
        ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(tr("Address")));
        if field.changed() {
            local.error = None;
        }
        ui.label(RichText::new(tr("Find its address in your router's list of devices.")).size(11.5).color(pal_ui(ui).secondary));
        if let Some(error) = &local.error {
            ui.colored_label(pal_ui(ui).error, error);
        }
        theme::hline(ui);
        let address = local.setup.address.trim().to_owned();
        let mut cancel = false;
        dialog::buttons(ui, |ui| {
            if dialog::primary(ui, tr("Next"), !checking && !address.is_empty()).clicked() {
                local.setup.checking = true;
                local.check(&ctx, address);
            }
            cancel = dialog::secondary(ui, tr("Cancel")).clicked();
            if checking {
                ui.spinner();
            }
        });
        if cancel {
            self.finish_local_setup();
        }
    }

    fn local_pair_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let local = &mut self.wlan.local;
        let failed = local.error.clone();
        ui.label(RichText::new(tr("Pair device")).size(16.).strong());
        if let Some(error) = &failed {
            ui.colored_label(pal_ui(ui).error, error);
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Press the button on the stick once."));
            });
        }
        let mut again = false;
        if failed.is_some() {
            again = ui.button(tr("Try again")).clicked();
        } else if !local.setup.code_open && text_link(ui, tr("Enter the access code instead")) {
            local.setup.code_open = true;
        }
        let mut code_given = None;
        if local.setup.code_open {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut local.setup.code)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("12345678")
                        .char_limit(8)
                        .desired_width(110.),
                );
                let code = local.setup.code.trim().to_owned();
                let ready = code.len() == 8 && code.bytes().all(|b| b.is_ascii_digit());
                if dialog::primary(ui, tr("Pair"), ready).clicked() {
                    code_given = Some(code);
                }
            });
        }
        theme::hline(ui);
        let mut cancel = false;
        dialog::buttons(ui, |ui| {
            cancel = dialog::secondary(ui, tr("Cancel")).clicked();
        });
        if let Some(code) = code_given {
            local.cancel_add();
            local.pair(&ctx, code);
        } else if again {
            local.error = None;
            local.pair(&ctx, String::new());
        }
        if cancel {
            self.finish_local_setup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{stick_server_with, Stop};
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn open() -> egui_kittest::Harness<'static, Studio> {
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        let s = h.state_mut();
        s.wlan.sim_drives = Some(SimDrives::new());
        s.wlan.open = true;
        h.run_steps(5);
        h.get_by_label("Use a local connection").click();
        h.run_steps(20);
        h.get_by_label("Next").click();
        h.run_steps(4);
        h
    }

    fn type_address(h: &mut egui_kittest::Harness<'static, Studio>, address: &str) {
        h.get_by_role(egui::accesskit::Role::TextInput).focus();
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::TextInput).type_text(address);
        h.run_steps(3);
        h.get_by_label("Next").click();
    }

    #[test]
    fn setup_walks_wifi_address_and_pairing_to_a_row() {
        let (host, _seen, _server): (_, _, Stop) = stick_server_with(true);
        let mut h = open();
        assert_eq!(h.state().wlan.page, Page::Local);
        type_address(&mut h, &host);
        for _ in 0..500 {
            h.run_steps(1);
            if h.state().wlan.page == Page::Main {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        h.run_steps(4);
        let local = &h.state().wlan.local;
        assert_eq!(local.sticks.len(), 1);
        assert_eq!(local.sticks[0].machine.as_deref(), Some("brother-4x4"));
        assert_eq!(local.sticks[0].code, "12345678");
        h.get_by_label("Local stick · workshop");
    }

    #[test]
    fn back_from_pairing_and_next_again_checks_and_pairs_again() {
        let (host, seen, _server): (_, _, Stop) = stick_server_with(false);
        let mut h = open();
        type_address(&mut h, &host);
        let until = |h: &mut egui_kittest::Harness<'static, Studio>, f: &dyn Fn(&Studio) -> bool| {
            for _ in 0..500 {
                h.run_steps(1);
                if f(h.state()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("never happened");
        };
        until(&mut h, &|s| s.wlan.local.setup.step == Step::Pair && s.wlan.local.waiting_for_button());
        h.get_by_label("Back").click();
        h.run_steps(3);
        assert_eq!(h.state().wlan.local.setup.step, Step::Address);
        assert!(!h.state().wlan.local.adding());
        h.get_by_label("Next").click();
        until(&mut h, &|s| s.wlan.local.setup.step == Step::Pair && s.wlan.local.waiting_for_button());
        assert!(h.state().wlan.local.adding());
        let checks = seen.lock().unwrap().iter().filter(|(m, u, _)| m == "GET" && u == "/api/status").count();
        assert!(checks >= 4, "{checks}");
    }

    #[test]
    fn a_wrong_address_is_said_and_stays_on_the_address_step() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address = format!("127.0.0.1:{port}");
        let mut h = open();
        type_address(&mut h, &address);
        let said = tr!("Couldn't reach the stick at {host}", host = address);
        for _ in 0..500 {
            h.run_steps(1);
            if h.query_by_label(&said).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        h.get_by_label(&said);
        assert_eq!(h.state().wlan.local.setup.step, Step::Address);
        assert!(h.state().wlan.local.sticks.is_empty());
    }
}
