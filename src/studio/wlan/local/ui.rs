//! The Send window's rows for local sticks.
use super::*;
use connect::stick_row;
use egui::Ui;

impl Studio {
    pub(in crate::wlan) fn local_destinations(&mut self, ui: &mut Ui, snap: &Snap) {
        let Some((profile, machine)) = self.send_profile().map(|p| (p.id.clone(), p.name.clone())) else {
            return;
        };
        let ctx = ui.ctx().clone();
        self.wlan.local.poll();
        self.wlan.local.ask_once(&ctx);
        let sticks: Vec<LocalStick> = self.wlan.local.sticks_for(&profile).cloned().collect();
        let width = self.stick_button_width(ui);
        let mut settings = false;
        let mut send = None;
        for d in &sticks {
            let local = &self.wlan.local;
            let known = local.status.get(&d.id);
            let last = snap
                .sent
                .as_ref()
                .filter(|s| matches!(&s.to, Dest::Local(id) if id == &d.id));
            let active = snap.sending.is_some() && local.sending.as_deref() == Some(d.id.as_str());
            let retry = last.is_some_and(|s| s.result.is_err());
            let sent = last.is_some_and(|s| {
                let left = Duration::from_secs(3).saturating_sub(s.finished.elapsed());
                if left.is_zero() || s.result.is_err() {
                    return false;
                }
                ctx.request_repaint_after(left);
                true
            });
            let note = match known {
                _ if active => "",
                Some(s) if !s.online => tr("Offline"),
                Some(s) if s.usb_host => tr("USB connected"),
                Some(_) => tr("No USB host"),
                None => "",
            };
            let badge = match known {
                _ if active => None,
                Some(s) if !s.online => Some((pal_ui(ui).secondary, note)),
                Some(s) if s.usb_host => Some((crate::sew::GOOD, note)),
                Some(_) => Some((pal_ui(ui).warning, note)),
                None => None,
            };
            let state = if active {
                self.stick_progress(snap)
            } else if known.is_some_and(|s| !s.online)
                || self.connect_format().is_none()
                || snap.sending.is_some()
                || snap.ejecting
                || self.browse_send_open()
            {
                SendState::Off
            } else if retry {
                SendState::Retry
            } else if sent {
                SendState::Confirmed
            } else {
                SendState::Ready
            };
            let label = tr!("Local stick · {name}", name = d.name);
            let clicked = ui
                .push_id(&d.id, |ui| {
                    stick_row(
                        ui,
                        |ui| settings |= name_menu(ui, &machine).clicked(),
                        "",
                        badge,
                        width,
                        Some(&state),
                        if active { "" } else { &d.name },
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&label).size(11.5).color(pal_ui(ui).accent))
                                    .truncate(),
                            );
                        },
                    )
                })
                .inner;
            if retry
                && !active
                && let Some(Err(message)) = last.map(|s| &s.result)
            {
                crate::theme::callout(ui, pal_ui(ui).error, Icon::Warning, message);
            }
            if clicked && matches!(state, SendState::Ready | SendState::Retry) {
                send = Some(d.id.clone());
            }
        }
        if let Some(error) = &self.wlan.local.send_error {
            ui.colored_label(pal_ui(ui).error, error);
        }
        if settings {
            self.open_settings(crate::settings::Section::Local);
        }
        if let Some(id) = send {
            self.wlan.local.send_error = self.send_to_local(ctx, id).err();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::stick_server;
    use super::*;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn a_local_stick_sends_while_signed_out() {
        let (host, seen, _server) = stick_server();
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        let s = h.state_mut();
        s.wlan.sim_drives = Some(SimDrives::new());
        s.wlan.open = true;
        s.wlan.local.sticks.push(LocalStick {
            id: "local-1".into(),
            name: "Shop".into(),
            host,
            code: "12345678".into(),
            machine: Some("brother-4x4".into()),
        });
        h.run_steps(5);
        h.get_by_label("Local stick · Shop");
        assert!(h.state_mut().account.signed_in().is_none());
        h.get_all_by_label("Send Design").last().unwrap().click();
        for _ in 0..500 {
            h.run_steps(1);
            if h.state().wlan.snapshot().sent.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        h.run_steps(3);
        let done = h.state().wlan.snapshot().sent.unwrap();
        assert!(done.result.is_ok(), "{:?}", done.result);
        assert!(matches!(done.to, Dest::Local(ref id) if id == "local-1"));
        assert!(seen.lock().unwrap().iter().any(|(m, u, _)| m == "POST" && u.starts_with("/files?path=")));
    }

    #[test]
    fn a_stick_for_another_machine_has_no_row() {
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        let s = h.state_mut();
        s.wlan.sim_drives = Some(SimDrives::new());
        s.wlan.open = true;
        s.wlan.local.sticks.push(LocalStick {
            id: "local-1".into(),
            name: "Shop".into(),
            host: "127.0.0.1:1".into(),
            code: "12345678".into(),
            machine: Some("brother-5x7".into()),
        });
        h.run_steps(5);
        assert!(h.query_by_label("Local stick · Shop").is_none());
    }

    fn usb_badge_case(usb_host: bool, label: &str) {
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        let s = h.state_mut();
        s.wlan.sim_drives = Some(SimDrives::new());
        s.wlan.open = true;
        s.wlan.local.asked = true;
        s.wlan.local.sticks.push(LocalStick {
            id: "local-1".into(),
            name: "Embroidery Connect".into(),
            host: "127.0.0.1:1".into(),
            code: "12345678".into(),
            machine: Some("brother-4x4".into()),
        });
        s.wlan.local.status.insert(
            "local-1".into(),
            LocalStatus { online: true, usb_host, busy: false, board: String::new() },
        );
        h.run_steps(5);
        let dot = h.get_by_label(label).rect();
        let send = h.get_all_by_label("Send Design").last().unwrap().rect();
        let name = h.get_by_label("Local stick · Embroidery Connect").rect();
        assert!(!dot.intersects(send), "{dot:?} runs under {send:?}");
        assert!(dot.right() <= name.left() + 1.0, "{dot:?} is not on the icon left of {name:?}");
        assert!(name.width() > 100.0, "name is cut short: {name:?}");
    }

    #[test]
    fn a_sticks_usb_state_shows_as_a_badge_on_its_icon() {
        usb_badge_case(true, "USB connected");
        usb_badge_case(false, "No USB host");
    }
}
