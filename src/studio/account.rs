//! Settings › Account: signing in to zigzag.diy with an email address and
//! a code (zigzag-server's `email.ts`). No password: the first code for an
//! address makes its account, so signing in and signing up are one step.
//!
//! Why have one: without it, what's shared from this computer can only be
//! changed from here (see `share`). Signed in, shares belong to the
//! account; signing in also brings along what this computer shared before.
//!
//! What's kept is `account.json` in the settings folder, only this user
//! may read it: the address, and the long random token that renews this
//! computer's session (only its hash is on the server). Signing out
//! forgets it here and there.

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;
use serde_json::{Value, json};

use crate::app::Studio;
pub use zigzag::cloud::account::*;
use zigzag::{i18n::tr, tr, trn};

/// `account.json`.
#[derive(Debug, Default)]
pub struct AccountFile {
    path: Option<PathBuf>,
    pub account: Option<Account>,
}

impl AccountFile {
    pub fn in_config() -> AccountFile {
        // (Tests never read this computer's sign-in.)
        if cfg!(test) {
            return AccountFile::default();
        }
        match crate::dock::config_file("account.json") {
            Some(p) => AccountFile::at(p),
            None => AccountFile::default(),
        }
    }

    pub fn at(path: PathBuf) -> AccountFile {
        let v: Value = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let account = match (v["email"].as_str(), v["device"].as_str()) {
            (Some(e), Some(d)) => Some(Account {
                email: e.to_string(),
                device: d.to_string(),
            }),
            _ => None,
        };
        AccountFile {
            path: Some(path),
            account,
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        match &self.account {
            Some(a) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                // Only this user may read it: the token is the sign-in.
                let v = json!({ "email": a.email, "device": a.device });
                let _ = crate::session::write_private(path, &v.to_string());
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Where signing in is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    /// Typing the address.
    #[default]
    Email,
    /// A code went to this address: typing it.
    Code(String),
}

/// The Account section: what's typed, and what's under way.
#[derive(Default)]
pub struct AccountUi {
    pub file: Option<AccountFile>,
    pub step: Step,
    pub email: String,
    pub code: String,
    pub busy: Option<mpsc::Receiver<Msg>>,
    pub error: Option<String>,
    pub notice: Option<String>,
    /// The server, when not `share::server()` (tests).
    pub base: Option<String>,
    /// Who you are there, once asked.
    pub me: Option<Me>,
    /// This computer's guest has been asked for this launch (see
    /// `take_account_news`).
    pub claim_asked: bool,
    /// Changing the screen name: this is what's typed.
    pub editing: bool,
    pub screen_name: String,
    /// Put the cursor in the screen name field (it was just opened).
    pub focus_name: bool,
    /// Just made: say what the screen name is.
    pub welcome: bool,
    /// When the last code was sent: another can be asked for a minute on
    /// (the server's wait between codes to one address).
    pub sent_at: Option<std::time::Instant>,
    /// Bind the confirmation to the exact account or guest being removed.
    pub(crate) confirm_delete: Option<DeleteTarget>,
}

#[derive(PartialEq)]
pub(crate) enum DeleteTarget {
    SignedIn(Account),
    Guest(String),
}

impl DeleteTarget {
    fn delete(self, base: &str) -> Msg {
        use zigzag::cloud::{Api, Cred};
        let (credential, done) = match self {
            Self::SignedIn(a) => (Cred::Device(a.device), Msg::Deleted),
            Self::Guest(secret) => (Cred::Guest(Some(secret)), Msg::GuestDeleted),
        };
        let mut api = Api::new(base);
        let reply = api.sign_in(&credential, &|_| {})
            .and_then(|()| api.call("DELETE", "/v1/me", None, &[]));
        match reply {
            Ok(v) if v["ok"] == true => done,
            Ok(_) => Msg::Failed(tr("ZigZag could not confirm account deletion.").into()),
            Err(e) => Msg::Failed(e.say()),
        }
    }
}

impl AccountUi {
    pub fn file(&mut self) -> &mut AccountFile {
        self.file.get_or_insert_with(AccountFile::in_config)
    }

    /// Signed in on this computer, as whom.
    pub fn signed_in(&mut self) -> Option<Account> {
        self.file().account.clone()
    }
}

impl Studio {
    pub(crate) fn account_job(&mut self, job: impl FnOnce(&str) -> Msg + Send + 'static) {
        self.account.confirm_delete = None;
        let base = self
            .account
            .base
            .clone()
            .or_else(crate::share::server);
        let no_server = crate::share::no_server();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("zigzag-account".into())
            .spawn(move || {
                let _ = tx.send(match base {
                    Some(base) => job(&base),
                    None => Msg::Failed(no_server),
                });
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            });
        self.account.busy = Some(rx);
        self.account.error = None;
        self.account.notice = None;
    }

    /// The server's answer to a job under way. (Every frame, not only
    /// while Settings shows the account: signing in is kept even if
    /// Settings was closed before the answer came.)
    pub(crate) fn take_account_news(&mut self) {
        // Once a launch, and after signing in: a guest of this computer's
        // whose shares aren't the account's yet is asked for.
        if self.account.busy.is_none() && !std::mem::replace(&mut self.account.claim_asked, true) {
            let guest = {
                let store = self.share.store();
                store
                    .guest
                    .clone()
                    .filter(|_| store.shares.iter().any(|r| r.by.is_none()))
            };
            if let (Some(guest), Some(a)) = (guest, self.account.signed_in()) {
                // (Quietly: what Settings says stays.)
                let said = (self.account.error.take(), self.account.notice.take());
                self.account_job(move |base| claim(base, &a.device, &guest));
                (self.account.error, self.account.notice) = said;
            }
        }
        let Some(rx) = &self.account.busy else { return };
        let msg = match rx.try_recv() {
            Ok(m) => m,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.account.busy = None;
                return;
            }
        };
        self.account.busy = None;
        match msg {
            Msg::CodeSent(email) => {
                if self.account.step == Step::Code(email.clone()) {
                    self.account.notice = Some(tr("We sent a new code. Use the newest one.").to_string());
                }
                self.account.step = Step::Code(email);
                self.account.code.clear();
                self.account.sent_at = Some(std::time::Instant::now());
            }
            Msg::SignedIn {
                account,
                claimed,
                created,
            } => {
                self.account.welcome = created;
                self.account.me = None;
                let email = account.email.clone();
                let f = self.account.file();
                f.account = Some(account);
                f.save();
                // What this computer shared is the account's now (the
                // server moved it, and the guest is gone).
                let store = self.share.store();
                if claimed > 0 || store.shares.iter().all(|r| r.by.is_some()) {
                    store.guest = None;
                    for r in store.shares.iter_mut().filter(|r| r.by.is_none()) {
                        r.by = Some(email.clone());
                    }
                    store.save();
                } else {
                    // Shares of the guest's that didn't come (none were
                    // moved): they stay the guest's here too, and it's
                    // asked for again (`claim`), not written down as the
                    // account's while the server has them as the guest's.
                    self.account.claim_asked = false;
                }
                self.account.step = Step::Email;
                self.account.code.clear();
                self.account.notice = Some(match claimed {
                    0 => tr("Signed in.").into(),
                    n => trn!(
                        "Signed in. The design shared from this computer is in your account now.",
                        "Signed in. The {n} designs shared from this computer are in your account now.",
                        n = n
                    ),
                });
                self.ws.status = tr!("Signed in as {email}.", email = email);
                // Bring this account's settings here (then send ours up).
                self.sync.pulled = false;
                self.sync.want_pull = true;
                self.share.reset_answers();
                self.library.clear_account_cache();
                self.agents = crate::remote::AgentsUi::default();
            }
            msg @ (Msg::Me(_) | Msg::Saved(_)) => {
                let saved = matches!(msg, Msg::Saved(_));
                let (Msg::Me(me) | Msg::Saved(me)) = msg else {
                    unreachable!()
                };
                // (Not over a name being typed, unless it was just saved.)
                if !self.account.editing || saved || self.account.screen_name.is_empty() {
                    self.account.screen_name = me.screen_name.clone();
                }
                self.account.editing &= !saved;
                if saved && !self.account.welcome {
                    self.account.notice = Some(tr("Saved.").into());
                }
                self.account.me = Some(me);
            }
            Msg::Checked(_) => {}
            Msg::Claimed(settled) => {
                if settled && let Some(a) = self.account.signed_in() {
                    let store = self.share.store();
                    store.guest = None;
                    for r in store.shares.iter_mut().filter(|r| r.by.is_none()) {
                        r.by = Some(a.email.clone());
                    }
                    store.save();
                }
            }
            Msg::GuestDeleted => {
                self.share.open = None;
                self.share.busy = None;
                self.share.reset_answers();
                let store = self.share.store();
                store.guest = None;
                store.shares.retain(|r| r.by.is_some());
                store.save();
                let message = tr("Guest account and its shared links deleted.");
                self.account.notice = Some(message.into());
                self.ws.status = message.into();
            }
            Msg::SignedOut | Msg::Deleted => {
                let deleted = matches!(msg, Msg::Deleted);
                if deleted && let Some(a) = self.account.signed_in() {
                    // Forget this account's links, preserving guest shares,
                    // other accounts and every local design.
                    self.share.busy = None;
                    self.share.open = None;
                    let store = self.share.store();
                    store.shares.retain(|r| r.by.as_deref() != Some(&a.email));
                    store.save();
                    self.library.forget_deleted_account(&a.email);
                    self.account.email.clear();
                    self.account.code.clear();
                    self.account.screen_name.clear();
                    self.account.editing = false;
                    self.account.welcome = false;
                    self.sync.session = None;
                }
                self.account.me = None;
                let f = self.account.file();
                f.account = None;
                f.save();
                // The next account starts from what's on this computer.
                self.sync.file().clear();
                self.sync.pulled = false;
                self.share.reset_answers();
                self.library.clear_account_cache();
                self.remote = None;
                self.agents = crate::remote::AgentsUi::default();
                if deleted {
                    let message = tr("Account deleted. Files saved on this Mac are unchanged.");
                    self.account.notice = Some(message.into());
                    self.ws.status = message.into();
                } else {
                    self.account.notice = Some(tr("Signed out.").into());
                    self.ws.status = tr("Signed out of zigzag.diy.").into();
                }
            }
            Msg::WrongCode => {
                self.account.error = Some(
                    tr("That code is wrong or has expired. Check it or ask for a new one.").into(),
                );
            }
            Msg::Failed(why) => self.account.error = Some(why),
        }
    }

    /// Settings › Account.
    pub(crate) fn settings_account(&mut self, ui: &mut egui::Ui) {
        use crate::settings::{group, note, row, under_controls};
        self.take_account_news();
        let mut busy = self.account.busy.is_some();
        group(ui, tr("Account"), true);
        if let Some(a) = self.account.signed_in() {
            // Who you are there: asked for once.
            if self.account.me.is_none() && !busy && self.account.error.is_none() {
                let device = a.device.clone();
                self.account_job(move |base| fetch_me(base, &device));
                busy = true;
            }
            // (A server without screen names yet: nothing to show.)
            if let Some(me) = self
                .account
                .me
                .clone()
                .filter(|m| !m.screen_name.is_empty())
            {
                row(ui, tr("Screen name"), |ui, lid| {
                    if self.account.editing {
                        let r = ui
                            .add_enabled(
                                !busy,
                                egui::TextEdit::singleline(&mut self.account.screen_name)
                                    .desired_width(200.0),
                            )
                            .labelled_by(lid);
                        if !r.has_focus() && !r.lost_focus() && !busy && self.account.focus_name {
                            r.request_focus();
                            self.account.focus_name = false;
                        }
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let sn = self.account.screen_name.trim().to_string();
                        let ok = !sn.is_empty() && sn != me.screen_name && !busy;
                        if (ui.add_enabled(ok, egui::Button::new(tr("Save"))).clicked() || enter) && ok
                        {
                            let device = a.device.clone();
                            self.account.welcome = false;
                            self.account_job(move |base| change_name(base, &device, &sn));
                        }
                        if ui.add_enabled(!busy, egui::Button::new(tr("Cancel"))).clicked() {
                            self.account.editing = false;
                            self.account.screen_name = me.screen_name.clone();
                            self.account.error = None;
                        }
                    } else {
                        ui.label(&me.screen_name);
                        if ui.add_enabled(!busy, egui::Button::new(tr("Change"))).clicked() {
                            self.account.editing = true;
                            self.account.focus_name = true;
                            self.account.screen_name = me.screen_name.clone();
                            self.account.error = None;
                            self.account.notice = None;
                        }
                    }
                });
                note(
                    ui,
                    if self.account.welcome {
                        tr("We picked a screen name for you; change it to any that's free. It's how others see you on your shared designs.")
                    } else {
                        tr("How others see you on your shared designs.")
                    },
                );
            }
            // (Not while the account is still loading. If that fails, it's
            // back: signing out is always possible.)
            if self.account.me.is_some() || !busy {
                row(ui, "", |ui, _| {
                    if ui
                        .add_enabled(!busy, egui::Button::new(tr("Sign Out")))
                        .clicked()
                    {
                        let device = a.device.clone();
                        self.account_job(move |base| sign_out(base, &device));
                    }
                });
            }
            if crate::platform::MAC_APP_STORE && !self.account.editing {
                self.delete_account_controls(ui, DeleteTarget::SignedIn(a));
            }
        } else {
            match self.account.step.clone() {
                Step::Email => {
                    let mut send = false;
                    row(ui, tr("Email"), |ui, lid| {
                        let r = ui
                            .add_enabled(
                                !busy,
                                egui::TextEdit::singleline(&mut self.account.email)
                                    .hint_text("you@example.com")
                                    .desired_width(220.0),
                            )
                            .labelled_by(lid);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let ok = self.account.email.contains('@') && !busy;
                        send = (ui.add_enabled(ok, egui::Button::new(tr("Sign In"))).clicked()
                            || enter)
                            && ok;
                    });
                    note(
                        ui,
                        &tr!(
                            "Free account: {size} to save your designs in the cloud and open them on any computer. We'll email you a code; no password. First time? Your account is created automatically.",
                            size = crate::library::size_text(crate::library::FREE_CLOUD_BYTES)
                        ),
                    );
                    if send {
                        let email = self.account.email.trim().to_string();
                        self.account_job(move |base| start(base, &email));
                    }
                }
                Step::Code(email) => {
                    let mut go = false;
                    let mut again = false;
                    let wait = self
                        .account
                        .sent_at
                        .map(|t| RESEND_WAIT.saturating_sub(t.elapsed()))
                        .unwrap_or_default();
                    if !wait.is_zero() {
                        ui.ctx().request_repaint_after(wait);
                    }
                    row(ui, tr("Code"), |ui, lid| {
                        let r = ui
                            .add_enabled(
                                !busy,
                                egui::TextEdit::singleline(&mut self.account.code)
                                    .hint_text("123456")
                                    .char_limit(7)
                                    .desired_width(90.0),
                            )
                            .labelled_by(lid);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let digits = self
                            .account
                            .code
                            .chars()
                            .filter(char::is_ascii_digit)
                            .count();
                        let ok = digits == 6 && !busy;
                        go = (ui.add_enabled(ok, egui::Button::new(tr("Continue"))).clicked() || enter)
                            && ok;
                        if ui
                            .add_enabled(!busy, egui::Button::new(tr("Use Another Email")))
                            .clicked()
                        {
                            self.account.step = Step::Email;
                            self.account.error = None;
                            self.account.notice = None;
                        }
                    });
                    row(ui, "", |ui, _| {
                        again = ui
                            .add_enabled(!busy && wait.is_zero(), egui::Button::new(tr("Send Again")))
                            .on_disabled_hover_text(tr("Another code can be sent a minute after the last."))
                            .clicked();
                    });
                    note(
                        ui,
                        &tr!("We sent a 6-digit code to {email}. It works for 10 minutes.", email = email),
                    );
                    note(
                        ui,
                        tr("Nothing there? Check your spam folder and that the address is spelled right."),
                    );
                    if again {
                        let to = email.clone();
                        self.account_job(move |base| start(base, &to));
                    }
                    if go {
                        let code: String = self
                            .account
                            .code
                            .chars()
                            .filter(char::is_ascii_digit)
                            .collect();
                        let guest = self.share.store().guest.clone();
                        self.account_job(move |base| verify(base, &email, &code, guest.as_deref()));
                    }
                }
            }
            // The first share without signing in creates a guest. Never
            // create one just to show this control.
            if crate::platform::MAC_APP_STORE && self.account.step == Step::Email
                && let Some(secret) = self.share.store().guest.clone()
            {
                self.delete_account_controls(ui, DeleteTarget::Guest(secret));
            }
        }
        // How it went, in the controls' column like the notes above it.
        if busy {
            row(ui, "", |ui, _| {
                ui.spinner();
                crate::theme::caption(ui, tr("Talking to zigzag.diy…"));
            });
        } else if let Some(e) = &self.account.error {
            let c = crate::theme::pal_ui(ui).error;
            under_controls(ui, |ui| ui.colored_label(c, e));
        } else if let Some(n) = &self.account.notice {
            note(ui, n);
        }
    }

    fn delete_account_controls(&mut self, ui: &mut egui::Ui, target: DeleteTarget) {
        use crate::settings::{note, row};
        if self.account.busy.is_some() || self.share.busy.is_some() {
            return;
        }
        if self.account.confirm_delete.as_ref() != Some(&target) {
            let title = match target {
                DeleteTarget::SignedIn(_) => tr("Delete Account…"),
                DeleteTarget::Guest(_) => tr("Delete Guest Account…"),
            };
            row(ui, "", |ui, _| {
                if ui.button(title).clicked() {
                    self.account.confirm_delete = Some(target);
                }
            });
            return;
        }
        match &target {
            DeleteTarget::SignedIn(a) => {
                note(ui, &tr!(
                    "Permanently delete the ZigZag account for {email} on all devices?",
                    email = a.email
                ));
                note(ui, tr("This removes cloud designs, shared links, connected devices, history and any remaining credits. Files saved on this Mac stay here. This cannot be undone."));
            }
            DeleteTarget::Guest(_) => {
                note(ui, tr("Permanently delete the guest account created when you shared from this Mac? Its online designs and links will be removed. Local files stay here. This cannot be undone."));
            }
        }
        row(ui, "", |ui, _| {
            if ui.button(tr("Cancel")).clicked() {
                self.account.confirm_delete = None;
            }
            let label = egui::RichText::new(tr("Delete Permanently")).color(crate::theme::pal_ui(ui).error);
            if ui.button(label).clicked() {
                self.account_job(move |base| target.delete(base));
            }
        });
    }
}
