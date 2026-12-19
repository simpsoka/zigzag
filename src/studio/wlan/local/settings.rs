//! Settings → Local Connection: add, name, assign, browse
//! and forget the sticks reached by address.
use super::*;
use crate::{dialog, settings};
use std::collections::BTreeSet;

/// What the section is in the middle of, between frames.
#[derive(Default)]
pub(super) struct Form {
    address: String,
    code: String,
    /// The address being added and the machine to give the new stick.
    adding: Option<(String, Option<String>)>,
    names: HashMap<String, String>,
    /// The stick whose files are listed.
    files: Option<String>,
    picked: BTreeSet<String>,
    deleting: Option<Vec<String>>,
    removing: Option<String>,
}

fn same_host(a: &str, b: &str) -> bool {
    let host = |s: &str| zigzag::machine::wlan::clean_host(s).to_ascii_lowercase();
    host(a) == host(b)
}

impl Studio {
    pub(crate) fn settings_local(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let selected = self
            .send_profile()
            .filter(|_| self.offers_connect())
            .map(|p| p.id.clone());
        let machines: Vec<(String, String)> = self
            .ws
            .machines
            .yours()
            .into_iter()
            .filter(|p| p.link != Some("skitch") && p.format.is_some_and(|f| f != "pen"))
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        let local = &mut self.wlan.local;
        local.poll();
        local.ask_once(&ctx);
        if !local.adding()
            && let Some((host, machine)) = local.form.adding.clone()
        {
            let added = local.sticks.iter().find(|s| same_host(&s.host, &host)).map(|s| s.id.clone());
            if let (Some(id), None) = (added, &local.error) {
                if let Some(machine) = machine {
                    local.assign(&id, Some(machine));
                }
                local.form.address.clear();
                local.form.code.clear();
            }
            local.form.adding = None;
        }
        let busy = local.refreshing();
        let listing = local.listing();
        let mut refresh = false;
        settings::group(ui, tr("Local sticks"), true);
        ui.label(tr("Sticks on your network, reached by address. No account needed."));
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if busy {
                    ui.spinner();
                } else {
                    refresh = ui.button(tr("Refresh")).clicked();
                }
            });
        });
        let sticks = local.sticks.clone();
        let mut assignment = None;
        let mut renamed = None;
        let mut list = None;
        for stick in &sticks {
            ui.separator();
            ui.push_id(("local-stick", &stick.id), |ui| {
                ui.horizontal(|ui| {
                    ui.strong(&stick.name);
                    match local.status.get(&stick.id) {
                        Some(s) if s.online => {
                            let (dot, response) =
                                ui.allocate_exact_size(egui::vec2(10., 14.), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4., crate::sew::GOOD);
                            response.on_hover_text(tr("Online"));
                            ui.weak(if s.usb_host { tr("USB connected") } else { tr("No USB host") });
                        }
                        Some(_) => {
                            ui.weak(tr("Offline"));
                        }
                        None if busy => {
                            ui.spinner();
                        }
                        None => {
                            ui.weak(tr("Offline"));
                        }
                    }
                });
                settings::row(ui, tr("Name"), |ui, label| {
                    let buffer = local.form.names.entry(stick.id.clone()).or_default();
                    let response = ui.add(egui::TextEdit::singleline(buffer).desired_width(260.));
                    let response = response.labelled_by(label);
                    if response.lost_focus() {
                        renamed = Some((stick.id.clone(), buffer.clone()));
                    } else if !response.has_focus() {
                        buffer.clone_from(&stick.name);
                    }
                });
                settings::row(ui, tr("Address"), |ui, _| {
                    ui.weak(&stick.host);
                });
                settings::row(ui, tr("Machine"), |ui, label| {
                    let current = stick
                        .machine
                        .as_ref()
                        .and_then(|id| machines.iter().find(|(m, _)| m == id));
                    egui::ComboBox::from_id_salt(("local-machine", &stick.id))
                        .selected_text(crate::machines::machine_value(
                            egui::RichText::new(current.map_or(tr("None chosen"), |(_, name)| name.as_str())),
                            false,
                        ))
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .width(260.)
                        .show_ui(ui, |ui| {
                            for (id, name) in &machines {
                                if ui
                                    .selectable_label(current.is_some_and(|(m, _)| m == id), name)
                                    .clicked()
                                {
                                    assignment = Some((stick.id.clone(), id.clone()));
                                }
                            }
                        })
                        .response
                        .labelled_by(label);
                });
                settings::row(ui, tr("Files"), |ui, _| {
                    if ui.add_enabled(!listing, egui::Button::new(tr("Files…"))).clicked() {
                        list = Some(stick.id.clone());
                    }
                });
                settings::note(ui, tr("Listing files briefly removes the drive from the machine."));
                settings::row(ui, "", |ui, _| {
                    if ui.button(tr("Remove…")).clicked() {
                        local.form.removing = Some(stick.id.clone());
                    }
                });
            });
        }
        if let Some((id, name)) = renamed {
            local.rename(&id, &name);
        }
        if let Some((id, machine)) = assignment {
            local.assign(&id, Some(machine));
        }
        if let Some(id) = list {
            local.form.picked.clear();
            local.form.files = Some(id.clone());
            local.list_files(&ctx, &id);
        }
        if refresh {
            local.refresh_status(&ctx);
        }
        ui.separator();
        add_form(ui, &ctx, local, selected);
        files_dialog(&ctx, local);
        remove_dialog(&ctx, local);
    }
}

fn add_form(ui: &mut egui::Ui, ctx: &egui::Context, local: &mut LocalPanel, machine: Option<String>) {
    ui.strong(tr("Add a stick"));
    let waiting = local.waiting_for_button();
    let working = local.form.adding.is_some() || waiting;
    settings::row(ui, tr("Address"), |ui, label| {
        ui.add_enabled(
            !working,
            egui::TextEdit::singleline(&mut local.form.address)
                .hint_text("192.168.1.50")
                .desired_width(260.),
        )
        .labelled_by(label);
    });
    settings::row(ui, tr("Access code"), |ui, label| {
        ui.add_enabled(
            !working,
            egui::TextEdit::singleline(&mut local.form.code)
                .font(egui::TextStyle::Monospace)
                .hint_text(tr("Optional"))
                .desired_width(120.),
        )
        .labelled_by(label);
    });
    settings::note(ui, tr("Leave the code empty to press the stick's button instead."));
    if waiting {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr("Press the button on the stick once."));
            if ui.button(tr("Cancel")).clicked() {
                local.cancel_add();
                local.form.adding = None;
            }
        });
    } else {
        let address = local.form.address.trim().to_owned();
        settings::row(ui, "", |ui, _| {
            if dialog::primary(ui, tr("Add"), !working && !address.is_empty()).clicked() {
                let code = local.form.code.clone();
                local.form.adding = Some((address.clone(), machine));
                local.add(ctx, address, code);
            }
            if working {
                ui.spinner();
            }
        });
    }
    if let Some(error) = &local.error {
        ui.colored_label(pal_ui(ui).error, error);
    }
}

fn files_dialog(ctx: &egui::Context, local: &mut LocalPanel) {
    let Some(id) = local.form.files.clone() else {
        return;
    };
    let Some(stick) = local.sticks.iter().find(|s| s.id == id).cloned() else {
        local.form.files = None;
        return;
    };
    let busy = local.listing();
    if let Some(paths) = local.form.deleting.clone() {
        let (mut delete, mut cancel) = (false, false);
        let modal = dialog::show(
            ctx,
            egui::Id::unique(("delete-local-files", &id)),
            dialog::Place::Center,
            |ui| {
                ui.set_width(340.);
                dialog::heading(ui, tr("Delete from stick?"));
                ui.strong(&stick.name);
                egui::ScrollArea::vertical().max_height(140.).show(ui, |ui| {
                    for path in &paths {
                        ui.label(path);
                    }
                });
                dialog::body(ui, tr("This cannot be undone."));
                dialog::buttons(ui, |ui| {
                    delete = dialog::primary(ui, tr("Delete"), !busy).clicked();
                    cancel = dialog::secondary(ui, tr("Cancel")).clicked();
                });
            },
        );
        if cancel || modal.should_close() {
            local.form.deleting = None;
        } else if delete {
            local.form.deleting = None;
            local.form.picked.clear();
            local.delete_files(ctx, &id, paths);
        }
        return;
    }
    let (mut close, mut load, mut ask) = (false, false, false);
    let modal = dialog::show(
        ctx,
        egui::Id::unique(("local-files", &id)),
        dialog::Place::Center,
        |ui| {
            ui.set_width(410.);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr("Files on stick")).font(crate::theme::semibold(15.)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    load = ui.add_enabled(!busy, egui::Button::new(tr("Refresh"))).clicked();
                });
            });
            dialog::body(ui, &stick.name);
            dialog::body(ui, tr("Listing files briefly removes the drive from the machine."));
            if let Some(e) = &local.error {
                ui.colored_label(pal_ui(ui).error, e);
            }
            let files = local.files.get(&id);
            egui::ScrollArea::vertical().max_height(250.).auto_shrink([false, true]).show(ui, |ui| {
                let Some(files) = files else {
                    ui.weak(if busy { tr("Listing…") } else { tr("No files on the stick.") });
                    return;
                };
                if files.files.is_empty() {
                    ui.weak(tr("No files on the stick."));
                }
                for (path, size) in &files.files {
                    let picked = local.form.picked.contains(path);
                    let text = format!("{path}    {:.1} KB", *size as f64 / 1024.);
                    if ui.selectable_label(picked, text).clicked() && !local.form.picked.remove(path) {
                        local.form.picked.insert(path.clone());
                    }
                }
            });
            if files.is_some_and(|f| f.truncated) {
                ui.weak(tr("Only some of the files are listed."));
            }
            dialog::buttons(ui, |ui| {
                close = dialog::secondary(ui, tr("Close")).clicked();
                dialog::apart(ui, |ui| {
                    ask = ui
                        .add_enabled(!busy && !local.form.picked.is_empty(), egui::Button::new(tr("Delete…")))
                        .clicked();
                    if local.form.picked.len() > 1 {
                        ui.weak(tr!("{n} selected", n = local.form.picked.len()));
                    }
                });
            });
        },
    );
    if close || modal.should_close() {
        local.form.files = None;
        local.form.picked.clear();
    } else if ask {
        let mut paths: Vec<String> = local.form.picked.iter().cloned().collect();
        paths.sort();
        local.form.deleting = Some(paths);
    } else if load {
        local.list_files(ctx, &id);
    }
}

fn remove_dialog(ctx: &egui::Context, local: &mut LocalPanel) {
    let Some(id) = local.form.removing.clone() else {
        return;
    };
    let Some(stick) = local.sticks.iter().find(|s| s.id == id).cloned() else {
        local.form.removing = None;
        return;
    };
    let (mut remove, mut cancel) = (false, false);
    let modal = dialog::show(
        ctx,
        egui::Id::unique(("remove-local-stick", &id)),
        dialog::Place::Center,
        |ui| {
            ui.set_width(340.);
            dialog::heading(ui, tr("Remove this stick?"));
            ui.strong(&stick.name);
            dialog::body(ui, tr("It stays as it is. You can add it again with its address."));
            dialog::buttons(ui, |ui| {
                remove = dialog::primary(ui, tr("Remove"), true).clicked();
                cancel = dialog::secondary(ui, tr("Cancel")).clicked();
            });
        },
    );
    if cancel || modal.should_close() {
        local.form.removing = None;
    } else if remove {
        local.form.removing = None;
        local.form.names.remove(&id);
        local.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::stick_server;
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn open(stick: bool) -> (egui_kittest::Harness<'static, Studio>, Option<super::super::tests::Stop>) {
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        let mut keep = None;
        if stick {
            let (host, _seen, server) = stick_server();
            keep = Some(server);
            h.state_mut().wlan.local.sticks.push(LocalStick {
                id: "local-1".into(),
                name: "Shop".into(),
                host,
                code: "12345678".into(),
                machine: None,
            });
        }
        h.state_mut().open_settings(crate::settings::Section::Local);
        h.run_steps(5);
        (h, keep)
    }

    #[test]
    fn the_connect_section_has_no_local_sticks() {
        let (mut h, _) = super::super::super::tests::studio("brother-4x4");
        h.state_mut().open_settings(crate::settings::Section::Connect);
        h.run_steps(5);
        assert!(h.query_by_label("Local sticks").is_none());
    }

    #[test]
    fn the_section_shows_while_signed_out() {
        let (mut h, _) = open(false);
        assert!(h.state_mut().account.signed_in().is_none());
        h.get_by_label("Local sticks");
        h.get_by_label("Add a stick");
        h.get_by_label("Access code");
    }

    #[test]
    fn a_stick_is_renamed_and_removed() {
        let (mut h, _server) = open(true);
        h.get_by_label("Shop");
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name");
        field.focus();
        h.run_steps(2);
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name");
        field.type_text("-2");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().wlan.local.sticks[0].name, "Shop-2");
        h.get_by_label(tr("Remove…")).click();
        h.run_steps(3);
        h.get_by_label(tr("Remove")).click();
        h.run_steps(3);
        assert!(h.state().wlan.local.sticks.is_empty());
    }
}
