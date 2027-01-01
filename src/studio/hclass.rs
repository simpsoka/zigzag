//! The window of a Husqvarna Viking H|Class 600E on its USB cable. It
//! shares the Skitch's presentation (`sew.rs`), not its commands: this
//! machine only takes a design and says how it's doing. Every press of a
//! button is on the machine, so there's nothing here to start or stop it.
//!
//! A worker thread keeps the connection, as `machine.rs` does the Skitch's.

use crate::app::Studio;
use crate::icons::Icon;
use crate::machine::Link;
use crate::sew::{self, GOOD, Preview, Session, SessionChip, Step, ThreadProgress, card, numbered, primary, title};
use crate::theme::{caption, pal_ui};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zigzag::geom::Bounds;
use zigzag::i18n::tr;
use zigzag::machine::hclass::session::{Info, Link as Wire, NotFound, Report, Session as Talk, State};
use zigzag::machine::hclass::sim::Sim;
use zigzag::machine::hclass::stream::{self, Job};
use zigzag::machine::hclass::{Hoop, notice_help};
use zigzag::tr;

/// What the window and its chip are called.
pub(crate) const NAME: &str = "H|Class";

/// The machine as last heard from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    pub link: Link,
    /// Talking to the simulated machine.
    pub sim: bool,
    pub info: Info,
    pub report: Option<Report>,
    /// Sending a design: how far.
    pub upload: Option<f32>,
    /// What's on it is the way round the design, sent before it.
    pub tracing: bool,
    /// The design that was sent is the one on it.
    pub ours: bool,
    pub problem: Option<String>,
}

enum Cmd {
    /// Connect, to the simulated machine when given one, and pick up the
    /// job sent before, if any.
    Connect(Option<Sim>, Option<Arc<Job>>),
    Disconnect,
    /// Send a design, or first the way round it.
    Send(Arc<Job>, bool),
    /// What's on it may be this, sent before ZigZag last closed.
    Follow(Arc<Job>),
    /// Forget what was sent.
    Forget,
}

/// What was last sent: the machine's progress is shown on the design as it
/// was sent, even if it's edited since.
#[derive(Clone)]
pub(crate) struct Sent {
    pub job: Arc<Job>,
    bounds: Bounds,
    generation: u64,
}

impl Sent {
    fn new(job: Job) -> Sent {
        let id = crate::machine::new_uuid();
        Sent {
            bounds: job.design.bounds(),
            generation: u64::from_le_bytes(std::array::from_fn(|k| id[k])),
            job: Arc::new(job),
        }
    }
}

pub(crate) struct HClass {
    tx: Option<Sender<Cmd>>,
    shared: Arc<Mutex<Snapshot>>,
    pub sent: Option<Sent>,
    /// The simulated machine, when that's what's connected.
    pub sim: Option<Sim>,
    pub checked: [bool; 5],
    pub open: bool,
    pub trace_first: bool,
    pub centered: bool,
    /// Bring the window back when the machine needs you.
    auto_show: bool,
    last: Option<(State, u8)>,
    /// Looked for the open design on the machine since it connected.
    looked: bool,
}

impl Default for HClass {
    fn default() -> Self {
        HClass {
            tx: None,
            shared: Default::default(),
            sent: None,
            sim: None,
            checked: [false; 5],
            open: false,
            trace_first: false,
            centered: false,
            auto_show: true,
            last: None,
            looked: false,
        }
    }
}

impl HClass {
    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().unwrap().clone()
    }

    fn ask(&mut self, cmd: Cmd, ctx: &egui::Context) {
        if self.tx.is_none() {
            let (tx, rx) = mpsc::channel();
            let (shared, ctx) = (self.shared.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("hclass".into()).spawn(move || worker(rx, shared, ctx));
            self.tx = Some(tx);
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn connect(&mut self, sim: bool, ctx: &egui::Context) {
        self.sim = sim.then(|| self.sim.take().unwrap_or_else(|| Sim::new(Default::default())));
        self.looked = false;
        self.shared.lock().unwrap().link = Link::Searching;
        let job = self.sent.as_ref().map(|s| s.job.clone());
        self.ask(Cmd::Connect(self.sim.clone(), job), ctx);
    }

    fn send(&mut self, job: Job, ctx: &egui::Context) {
        let sent = Sent::new(job);
        {
            let mut s = self.shared.lock().unwrap();
            (s.upload, s.problem, s.ours) = (Some(0.0), None, false);
        }
        self.checked = [false; 5];
        self.ask(Cmd::Send(sent.job.clone(), self.trace_first), ctx);
        self.sent = Some(sent);
    }

    fn end(&mut self, ctx: &egui::Context) {
        self.sent = None;
        self.ask(Cmd::Forget, ctx);
    }

    /// What was sent, if it's what the machine has.
    pub fn ours(&self, s: &Snapshot) -> Option<&Sent> {
        self.sent.as_ref().filter(|_| s.ours && s.link == Link::Connected)
    }

    /// The thread the machine is on, how many of the design's stitches
    /// are sewn, and of how many.
    pub fn progress(&self, s: &Snapshot) -> Option<(usize, usize, usize)> {
        let (sent, r) = (self.ours(s)?, s.report?);
        let all = sent.job.stitches();
        Some(match r.state {
            _ if s.tracing => (0, 0, all),
            State::Done => (sent.job.parts.len() - 1, all, all),
            _ => (r.part, sent.job.sewn(r.part, r.point), all),
        })
    }
}

/// Where in the job things are.
pub(crate) fn step(s: &Snapshot) -> Step {
    match s.report {
        _ if s.link != Link::Connected => Step::Connect,
        None => Step::Connect,
        Some(_) if s.upload.is_some() || !s.ours => Step::Send,
        Some(_) if s.tracing => Step::Trace,
        Some(r) if r.state == State::Done => Step::Done,
        Some(_) => Step::Sew,
    }
}

/// Someone has to do something at the machine before it goes on.
fn needs_you(s: &Snapshot) -> bool {
    s.link == Link::Connected && s.report.is_some_and(|r| {
        r.notice != 0 || r.fault != 0 || (s.ours && matches!(r.state, State::Ready | State::ThreadChange | State::Paused))
    })
}

fn state_label(s: &Snapshot) -> &'static str {
    match (&s.link, s.report) {
        (Link::Connected, _) if s.upload.is_some() => tr("Sending…"),
        (Link::Connected, Some(r)) => match r.state {
            State::NoUnit | State::Empty => tr("Connected"),
            State::Sewing if s.tracing => tr("Trial run…"),
            State::Ready if s.tracing => tr("Waiting to start the trial run"),
            State::Ready => tr("Ready to sew"),
            State::Sewing => tr("Sewing"),
            State::ThreadChange => tr("Waiting for a thread change"),
            State::Paused => tr("Paused"),
            State::Done => tr("Finished"),
        },
        (Link::Connected, None) | (Link::Searching, _) => tr("Connecting…"),
        (Link::Lost(_), _) => tr("Connection lost"),
        _ => tr("Not connected"),
    }
}

fn open(sim: Option<Sim>) -> anyhow::Result<Talk> {
    let wire: Box<dyn Wire> = match sim {
        Some(s) => Box::new(s),
        None => cable()?,
    };
    Talk::open(wire)
}

#[cfg(feature = "usb-link")]
fn cable() -> anyhow::Result<Box<dyn Wire>> {
    anyhow::ensure!(!crate::teach::rehearse::stops_at("a machine on its USB cable"), "a lesson's rehearsal connects to no machine");
    Ok(Box::new(zigzag::machine::hclass::usb::Cable::connect()?))
}

#[cfg(not(feature = "usb-link"))]
fn cable() -> anyhow::Result<Box<dyn Wire>> {
    anyhow::bail!("This build can't use USB cables. Rebuild with --features gui,usb-link.")
}

fn worker(rx: Receiver<Cmd>, shared: Arc<Mutex<Snapshot>>, ctx: egui::Context) {
    let mut talk: Option<Talk> = None;
    // The design sent, and whether the way round it is what's on now.
    let mut job: Option<Arc<Job>> = None;
    let mut outline: Option<Job> = None;
    let update = |f: &mut dyn FnMut(&mut Snapshot)| {
        f(&mut shared.lock().unwrap());
        ctx.request_repaint();
    };
    loop {
        let quick = shared.lock().unwrap().report.is_some_and(|r| matches!(r.state, State::Sewing | State::Ready));
        let cmd = match rx.recv_timeout(Duration::from_millis(if quick { 400 } else { 1000 })) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut send: Option<Arc<Job>> = None;
        match cmd {
            Some(Cmd::Connect(sim, before)) => {
                talk = None;
                let simulated = sim.is_some();
                update(&mut |s| *s = Snapshot { link: Link::Searching, sim: simulated, ..Default::default() });
                // (A trial run's outline is still that after a lost link.)
                if before.is_none() {
                    outline = None;
                }
                job = before;
                match open(sim) {
                    Ok(mut t) => {
                        if let Some(j) = outline.as_ref().or(job.as_deref()) {
                            t.resume(j);
                        }
                        update(&mut |s| (s.link, s.info) = (Link::Connected, t.info.clone()));
                        talk = Some(t);
                    }
                    Err(e) => {
                        let link = if e.is::<NotFound>() { Link::NotFound } else { Link::Failed(format!("{e:#}")) };
                        update(&mut |s| s.link = link.clone());
                    }
                }
            }
            Some(Cmd::Disconnect) => {
                talk = None;
                update(&mut |s| *s = Snapshot::default());
            }
            Some(Cmd::Send(j, trace)) => {
                outline = trace.then(|| j.outline());
                job = Some(j.clone());
                send = Some(j);
            }
            Some(Cmd::Follow(j)) => {
                if let Some(t) = &mut talk {
                    t.resume(&j);
                }
                (job, outline) = (Some(j), None);
            }
            Some(Cmd::Forget) => (job, outline) = (None, None),
            None => {}
        }
        let Some(t) = &mut talk else {
            if send.is_some() {
                update(&mut |s| (s.upload, s.problem) = (None, Some(tr("Not connected to the machine.").into())));
            }
            continue;
        };
        if let Some(j) = send {
            put(t, outline.as_ref().unwrap_or(&j), &update);
        }
        let mut r = t.report();
        if r.is_err() {
            // (Once may be a knock to the plug.)
            r = t.report();
        }
        match r {
            Ok(r) => {
                // Once round the outline: now the design itself. That
                // moves nothing either; it waits for Start.
                if r.state == State::Done && outline.take_if(|o| o.is_on(&r)).is_some()
                    && let Some(j) = &job
                {
                    put(t, j, &update);
                    continue;
                }
                let on = outline.as_ref().or(job.as_deref());
                let ours = on.is_some_and(|j| j.is_on(&r));
                let tracing = outline.is_some();
                update(&mut |s| (s.report, s.ours, s.tracing) = (Some(r), ours, tracing));
            }
            Err(e) => {
                talk = None;
                let why = format!("{e:#}");
                update(&mut |s| (s.link, s.upload) = (Link::Lost(why.clone()), None));
            }
        }
    }
}

/// Send `job`, showing how far it is and what went wrong.
fn put(t: &mut Talk, job: &Job, update: &dyn Fn(&mut dyn FnMut(&mut Snapshot))) {
    update(&mut |s| (s.upload, s.problem) = (Some(0.0), None));
    let mut last = 0.0;
    let r = t.send(job, |f| {
        if f - last >= 0.02 || f >= 1.0 {
            last = f;
            update(&mut |s| s.upload = Some(f));
        }
    });
    let problem = r.err().map(|e| format!("{e:#}"));
    update(&mut |s| (s.upload, s.problem) = (None, problem.clone()));
}

/// The hoop in the units in use.
fn hoop_size(h: Hoop) -> String {
    let (w, l) = h.size_mm();
    crate::units::fmt_size(w * 10.0, l * 10.0)
}

impl Studio {
    /// Open (or close) the window; opening connects if it isn't.
    pub(crate) fn toggle_hclass(&mut self) {
        self.hclass.open = !self.hclass.open;
        let s = self.hclass.snapshot();
        let can = cfg!(feature = "usb-link") || self.hclass.sim.is_some();
        if self.hclass.open && can && matches!(s.link, Link::Off | Link::NotFound | Link::Lost(_)) {
            let ctx = self.egui_ctx.clone().unwrap_or_default();
            let sim = self.hclass.sim.is_some();
            self.hclass.connect(sim, &ctx);
        }
    }

    pub(crate) fn hclass_window(&mut self, ctx: &egui::Context) {
        if !self.hclass.open {
            return;
        }
        let s = self.hclass.snapshot();
        self.hclass_look(&s, ctx);
        self.session_window(ctx, Session::HClass(&s));
    }

    /// A machine that has a design ZigZag doesn't know it sent, from before
    /// it was last closed: if it's the one that's open, it's followed.
    fn hclass_look(&mut self, s: &Snapshot, ctx: &egui::Context) {
        let Some(r) = s.report.filter(|_| s.link == Link::Connected) else { return };
        if std::mem::replace(&mut self.hclass.looked, true) || self.hclass.sent.is_some() || matches!(r.state, State::Done | State::Empty | State::NoUnit) {
            return;
        }
        let found = [false, true].into_iter().find_map(|centered| self.hclass_job(centered).ok().filter(|j| j.is_on(&r)).map(|j| (j, centered)));
        if let Some((job, centered)) = found {
            let sent = Sent::new(job);
            self.hclass.ask(Cmd::Follow(sent.job.clone()), ctx);
            (self.hclass.sent, self.hclass.centered) = (Some(sent), centered);
        }
    }

    fn hclass_job(&self, centered: bool) -> Result<Job, String> {
        let o = stream::Options { centered, ..Default::default() };
        stream::encode(&self.ed.design, &self.ed.doc.settings.export_options(), &o).map_err(|e| format!("{e:#}"))
    }

    /// Why the design can't be sent as it is.
    fn hclass_problem(&self, s: &Snapshot) -> Option<String> {
        let (w, h) = Hoop::Large.size_mm();
        if let Some(why) = self.placement_problem(Some((w * 10.0, h * 10.0)), self.hclass.centered) {
            return Some(why);
        }
        match s.report?.state {
            State::NoUnit => Some(tr("Put the embroidery unit on the machine.").into()),
            State::Sewing => Some(tr("The machine is sewing: wait until it's done, or press Stop on it.").into()),
            _ => None,
        }
    }

    pub(crate) fn try_send_hclass(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.plan_now();
        let s = self.hclass.snapshot();
        if let Some(why) = self.plan_problem().or_else(|| self.hclass_problem(&s)) {
            return Err(why);
        }
        let job = self.hclass_job(self.hclass.centered)?;
        self.hclass.send(job, ctx);
        Ok(())
    }

    fn send_hclass(&mut self, ctx: &egui::Context) {
        if let Err(why) = self.try_send_hclass(ctx) {
            self.ws.status = why;
        }
    }

    pub(crate) fn hclass_header(&self, s: &Snapshot, p: crate::theme::Pal) -> (String, egui::Color32, bool, Step) {
        let dot = match s.link {
            Link::Connected if s.report.is_some_and(|r| r.notice != 0 || r.fault != 0) => p.error,
            Link::Connected if needs_you(s) => p.warning,
            Link::Connected => GOOD,
            Link::Searching => p.warning,
            Link::Lost(_) => p.error,
            _ => p.tertiary,
        };
        (format!("{NAME} 600E · {}", state_label(s)), dot, s.link == Link::Searching || s.upload.is_some(), step(s))
    }

    pub(crate) fn hclass_menu(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let ctx = ui.ctx().clone();
        if s.link == Link::Connected {
            if ui.button(tr("Disconnect")).clicked() {
                self.hclass.ask(Cmd::Disconnect, &ctx);
            }
        } else if s.link != Link::Searching && ui.button(tr("Connect")).clicked() {
            self.hclass.connect(false, &ctx);
        }
        if ui.button(tr("Connect to a Simulated Machine")).clicked() {
            self.hclass.connect(true, &ctx);
        }
        ui.separator();
        ui.add(egui::Checkbox::new(&mut self.hclass.auto_show, tr("Show this when the machine needs you")));
        if self.hclass.ours(s).is_some() {
            ui.separator();
            if ui.button(tr("Send Again")).clicked() {
                self.send_hclass(&ctx);
            }
            if ui.button(tr("End Job")).clicked() {
                self.hclass.end(&ctx);
            }
        }
    }

    pub(crate) fn hclass_preview(&self, s: &Snapshot) -> Preview<'_> {
        let sent = self.hclass.ours(s);
        let sewn = self.hclass.progress(s).filter(|_| !s.tracing);
        // The hoop it will be sewn in: what's on the machine, or else the
        // design's own.
        let on = s.report.and_then(|r| r.hoop).filter(|_| s.link == Link::Connected).map(Hoop::size_mm);
        Preview {
            design: sent.map_or(&self.ed.design, |j| &j.job.design),
            bounds: sent.map_or_else(|| self.design_bounds(), |j| j.bounds),
            hoop: on.unwrap_or(self.ed.doc.settings.hoop),
            // (What was sent is already where it will be sewn.)
            centered: sent.is_none() && self.hclass.centered,
            cloth: self.ed.doc.settings.cloth,
            generation: sent.map_or(self.ed.replans ^ 0x5eed, |j| j.generation),
            sewn: sewn.map(|(_, at, _)| at),
            show_needle: sewn.is_some_and(|(_, at, all)| at < all),
            zoom: sewn.is_some(),
            trial: None,
            upload: s.upload,
        }
    }

    /// The design's threads end to end, and how far along them it is.
    /// Returns whether there was anything to show.
    pub(crate) fn hclass_timeline(&mut self, ui: &mut egui::Ui, s: &Snapshot) -> bool {
        let Some((_, at, all)) = self.hclass.progress(s).filter(|_| !s.tracing) else { return false };
        let Some(sent) = self.hclass.ours(s) else { return false };
        let mut end = 0;
        let parts = sent.job.parts.iter().map(|p| {
            let start = end;
            end += p.stitches();
            (start, end, p.color)
        });
        let speed = all as f64 * 60.0 / sent.job.seconds().max(1.0);
        Self::stitch_timeline(ui, parts, all, at, false, &mut None, speed);
        true
    }

    pub(crate) fn hclass_threads(&self, s: &Snapshot) -> (Vec<([u8; 3], usize)>, Option<ThreadProgress>, bool) {
        let at = step(s);
        let Some(sent) = self.hclass.ours(s) else {
            return (Self::session_threads(&self.ed.design), None, at == Step::Send);
        };
        let threads = sent.job.parts.iter().map(|p| (p.color, p.stitches())).collect();
        let (part, sewn, all) = self.hclass.progress(s).unwrap_or_default();
        let progress = (!s.tracing).then_some(ThreadProgress { current: Some(part), started: sewn > 0, complete: sewn == all });
        (threads, progress, sewn == 0)
    }

    /// What to do now.
    pub(crate) fn hclass_action(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let report = s.report.filter(|_| s.link == Link::Connected);
        if let Some(r) = report {
            if r.fault != 0 {
                if let Some(h) = notice_help(u8::MAX) {
                    sew::error_card(ui, &r.fault.to_string(), &h);
                }
            } else if let Some(h) = notice_help(r.notice) {
                sew::error_card(ui, &format!("E{}", r.notice), &h);
            }
        }
        match step(s) {
            Step::Connect => self.hclass_connect_card(ui, s),
            Step::Send => {
                let problem = self.hclass_problem(s);
                if Self::send_form(ui, s.upload.is_some(), problem.as_deref(), &mut self.hclass.centered, Some(&mut self.hclass.trace_first)) {
                    let ctx = ui.ctx().clone();
                    self.send_hclass(&ctx);
                }
            }
            _ => self.hclass_guide(ui, s),
        }
        if let Some(problem) = &s.problem {
            crate::theme::callout(ui, pal_ui(ui).error, Icon::Warning, problem);
        }
    }

    fn hclass_connect_card(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let p = pal_ui(ui);
        let built = cfg!(feature = "usb-link");
        let (mut connect, mut sim) = (false, false);
        let steps = [tr("Turn the machine on."), tr("Plug its USB cable into this computer."), tr("Put the embroidery unit on the machine.")];
        let mut ask = |ui: &mut egui::Ui, label: &str| {
            ui.horizontal(|ui| {
                connect = primary(ui, label).clicked();
                if !built {
                    sim = ui.button(tr("Use a Simulated Machine")).clicked();
                }
            });
        };
        match &s.link {
            Link::Searching | Link::Connected => card(ui, None, |ui| title(ui, tr("Connecting…"))),
            Link::Failed(why) => card(ui, Some(p.error), |ui| {
                title(ui, tr("Couldn't connect"));
                caption(ui, why);
                ask(ui, tr("Try Again"));
            }),
            Link::Lost(_) => card(ui, Some(p.error), |ui| {
                title(ui, tr("Lost the connection"));
                caption(ui, tr("It keeps sewing; reconnect to follow it."));
                ask(ui, tr("Reconnect"));
            }),
            Link::NotFound => card(ui, Some(p.warning), |ui| {
                title(ui, tr("No machine found"));
                numbered(ui, &steps);
                ask(ui, tr("Try Again"));
            }),
            Link::Off | Link::NotPaired => card(ui, None, |ui| {
                title(ui, &tr!("Connect {name}", name = format!("{NAME} 600E")));
                numbered(ui, &steps);
                ask(ui, tr("Connect"));
            }),
        }
        let ctx = ui.ctx().clone();
        if connect {
            let again = s.sim && matches!(s.link, Link::Lost(_) | Link::Failed(_));
            self.hclass.connect(again || !built, &ctx);
        }
        if sim {
            self.hclass.connect(true, &ctx);
        }
    }

    fn hclass_guide(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        let p = pal_ui(ui);
        let (Some(r), Some(sent)) = (s.report, self.hclass.ours(s).cloned()) else { return };
        let parts = &sent.job.parts;
        let (k, sewn, _) = self.hclass.progress(s).unwrap_or_default();
        let thread = |k: usize| parts.get(k).map(|t| self.thread(t.color));
        let note = tr!("Thread {k} of {total}", k = k + 1, total = parts.len());
        let start = tr("Press Start on the machine.");
        if r.state != State::Done && r.hoop.is_some_and(|h| h < sent.job.hoop) {
            crate::theme::callout(ui, p.warning, Icon::Warning, &tr!("The design needs the {hoop} hoop, or a larger one.", hoop = hoop_size(sent.job.hoop)));
        }
        let mut again = false;
        match r.state {
            State::Ready if s.tracing => card(ui, Some(p.accent), |ui| {
                title(ui, tr("Press Start on the machine"));
                caption(ui, tr("To start the trial run."));
                caption(ui, tr("The needle goes around the outline without sewing, to check where it lands."));
            }),
            _ if s.tracing => card(ui, None, |ui| {
                title(ui, tr("Trial run…"));
                caption(ui, tr("The needle goes around the outline without sewing, to check where it lands."));
            }),
            State::Ready => card(ui, Some(p.accent), |ui| {
                title(ui, tr("Press Start on the machine"));
                caption(ui, sew::hold_the_thread());
                if let Some(t) = thread(0) {
                    self.thread_row(ui, &t, &note);
                }
            }),
            State::ThreadChange if k > 0 && parts[k].color == parts[k - 1].color => card(ui, Some(p.warning), |ui| {
                title(ui, tr("Same thread again"));
                if let Some(t) = thread(k) {
                    self.thread_row(ui, &t, &note);
                }
                caption(ui, start);
            }),
            State::ThreadChange => card(ui, Some(p.warning), |ui| {
                title(ui, tr("Change the thread"));
                if let Some(t) = thread(k) {
                    self.thread_row(ui, &t, &note);
                }
                numbered(ui, &[
                    tr("Cut and pull out the old thread."),
                    tr("Rethread the top thread, with the presser foot up."),
                    tr("Lower the presser foot, and hold the thread's end lightly."),
                    start,
                ]);
            }),
            State::Sewing => self.running_card(ui, thread(k).as_ref(), thread(k + 1).as_ref(), &note),
            State::Done => card(ui, Some(GOOD), |ui| {
                title(ui, tr("Finished"));
                caption(ui, tr("Take the hoop off and trim the jump threads."));
                again = ui.button(tr("Sew Again")).clicked();
            }),
            _ => card(ui, Some(p.warning), |ui| {
                title(ui, tr("Paused"));
                caption(ui, start);
                if sewn > 0 && let Some(t) = thread(k) {
                    self.thread_row(ui, &t, &note);
                }
            }),
        }
        if again {
            // (As it was sent, whatever's become of the design since.)
            let ctx = ui.ctx().clone();
            let trace = std::mem::replace(&mut self.hclass.trace_first, false);
            self.hclass.send((*sent.job).clone(), &ctx);
            self.hclass.trace_first = trace;
        }
    }

    pub(crate) fn hclass_details(&mut self, ui: &mut egui::Ui, s: &Snapshot) {
        Self::machine_details(ui, &mut self.prefs, |row| {
            row(tr("Model"), s.info.model.clone());
            row(tr("Firmware"), s.info.firmware.clone());
            if let Some(h) = s.report.and_then(|r| r.hoop) {
                row(tr("Hoop"), hoop_size(h));
            }
        });
    }

    /// The machine in the status bar, and its window brought back when it
    /// needs someone.
    pub(crate) fn hclass_chip(&mut self, ui: &mut egui::Ui) {
        let s = self.hclass.snapshot();
        let now = s.report.map(|r| (r.state, r.notice));
        if std::mem::replace(&mut self.hclass.last, now) != now
            && self.hclass.auto_show
            && s.ours
            && now.is_some_and(|(state, notice)| notice != 0 || matches!(state, State::ThreadChange | State::Paused | State::Done))
        {
            self.hclass.open = true;
        }
        let p = pal_ui(ui);
        let connected = s.link == Link::Connected;
        let lost = matches!(s.link, Link::Lost(_));
        let progress = self.hclass.progress(&s).filter(|_| !s.tracing);
        let frac = s.upload.or(progress.map(|(_, at, all)| at as f32 / all.max(1) as f32));
        let sewing = connected && s.report.is_some_and(|r| r.state == State::Sewing);
        let working = sewing || s.upload.is_some();
        let attention = needs_you(&s);
        let text = match progress {
            Some((k, ..)) if s.report.is_some_and(|r| r.state == State::ThreadChange) => {
                let name = self.hclass.sent.as_ref().and_then(|j| j.job.parts.get(k)).map(|t| self.thread(t.color).name).unwrap_or_default();
                Some(tr!("Change thread: {thread}", thread = name))
            }
            Some((_, at, all)) if at < all => Some(format!("{} {:.0}%", state_label(&s), at as f32 * 100.0 / all as f32)),
            _ => (s.ours || lost || s.upload.is_some() || s.link == Link::Searching).then(|| state_label(&s).to_string()),
        };
        let tip = if self.hclass.open { tr("Minimize") } else { tr("Show the machine's window") };
        let chip = Self::session_chip(ui, SessionChip {
            label: NAME,
            ink: match () {
                _ if lost => p.error,
                _ if attention => p.warning,
                _ if working => p.accent,
                _ if connected => GOOD,
                _ => p.secondary,
            },
            text,
            frac,
            connected,
            attention,
            working,
            rate: sewing.then_some(if s.tracing { 1.2 } else { 2.6 }),
            window_open: self.hclass.open,
            open: 1.0,
        });
        if chip.on_hover_text([NAME, state_label(&s), tip].join("\n")).clicked() {
            self.toggle_hclass();
        }
    }

    /// The machine's state for agents.
    pub(crate) fn hclass_json(&self) -> serde_json::Value {
        use serde_json::json;
        let s = self.hclass.snapshot();
        let connection = match &s.link {
            Link::Off | Link::NotPaired => "not connected".to_string(),
            Link::Searching => "connecting".into(),
            Link::NotFound => "no machine found on USB".into(),
            Link::Failed(e) => format!("failed: {e}"),
            Link::Connected => "connected".into(),
            Link::Lost(e) => format!("connection lost (it keeps sewing): {e}"),
        };
        let r = s.report.filter(|_| s.link == Link::Connected);
        let mut v = json!({
            "connection": connection,
            "simulated": s.sim,
            "step": sew::step_name(step(&s)),
            "status": r.map(|r| r.state.name()),
            "trial_run": s.tracing,
            "error": r.and_then(|r| r.trouble()),
            "problem": s.problem,
            "model": (!s.info.model.is_empty()).then(|| s.info.model.clone()),
            "hoop_mm": r.and_then(|r| r.hoop).map(|h| [h.size_mm().0, h.size_mm().1]),
            "has_our_design": self.hclass.ours(&s).is_some(),
        });
        if let (Some(sent), Some((k, at, all))) = (self.hclass.ours(&s), self.hclass.progress(&s)) {
            let mut end = 0;
            let threads: Vec<_> = sent.job.parts.iter().map(|p| {
                end += p.stitches();
                json!({
                    "color": format!("#{:02x}{:02x}{:02x}", p.color[0], p.color[1], p.color[2]),
                    "stitches": p.stitches(),
                    "done": at >= end,
                })
            }).collect();
            v["progress"] = json!({ "stitch": at, "of": all, "thread": k + 1, "threads": threads });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use zigzag::machine::hclass::sim::SimConfig;

    /// The badge, for a 600E, with a simulated one to connect to. Nobody's
    /// at it, and it sews only when told how much.
    fn studio() -> (Harness<'static, Studio>, Sim) {
        let path = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
        let mut h = Harness::builder()
            .with_size(egui::Vec2::new(1400.0, 1300.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(Some(path), None));
        let sim = Sim::new(SimConfig { points_per_s: 0.0, person_s: None, ..Default::default() });
        h.state_mut().hclass.sim = Some(sim.clone());
        h.state_mut().choose_machine(Some("viking-hclass-600e"));
        h.run_steps(3);
        (h, sim)
    }

    fn until(h: &mut Harness<'_, Studio>, what: &str, f: impl Fn(&Snapshot) -> bool) {
        for _ in 0..1500 {
            h.run_steps(1);
            if f(&h.state().hclass.snapshot()) {
                h.run_steps(2);
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("never got to: {what} ({:?})", h.state().hclass.snapshot());
    }

    fn is(state: State) -> impl Fn(&Snapshot) -> bool {
        move |s| s.ours && s.upload.is_none() && s.report.is_some_and(|r| r.state == state)
    }

    fn click(h: &mut Harness<'_, Studio>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(4);
    }

    #[test]
    fn a_design_is_sent_and_followed_to_the_end() {
        let (mut h, sim) = studio();
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.link == Link::Connected && s.report.is_some());
        assert!(h.state().hclass.open && !h.state().machine.open);
        assert_eq!(h.state().hclass_json()["status"], "no design");
        // Nothing to start, stop or move it with from here.
        for label in ["Pause", "Stop", "Needle", "Resume"] {
            assert!(h.query_by_label(label).is_none(), "{label}");
        }
        click(&mut h, "Send Design");
        until(&mut h, "ready", is(State::Ready));
        h.get_by_label("Press Start on the machine");
        let parts = h.state().hclass.sent.as_ref().unwrap().job.parts.len();
        assert!(parts > 1);
        assert_eq!(h.state().ed.design.blocks.len(), parts);

        sim.press_start();
        sim.sew_on(40);
        until(&mut h, "sewing", is(State::Sewing));
        let v = h.state().hclass_json();
        assert_eq!((v["progress"]["thread"].as_u64(), v["step"].as_str()), (Some(1), Some("Sew")));
        assert!(v["progress"]["stitch"].as_u64().unwrap() >= 38, "{v}");

        // A thread breaks while the window's away: it comes back.
        click(&mut h, "Minimize");
        assert!(!h.state().hclass.open);
        sim.stop_for(6);
        until(&mut h, "stopped", is(State::Paused));
        assert!(h.state().hclass.open);
        h.get_by_label("Upper thread");
        h.get_by_label("The top thread broke or came out. (error E6)");
        sim.press_start();
        until(&mut h, "sewing again", is(State::Sewing));
        assert!(h.query_by_label("Upper thread").is_none());

        for k in 1..parts {
            sim.finish_part();
            until(&mut h, "the next thread", is(State::ThreadChange));
            let s = h.state().hclass.snapshot();
            assert_eq!(h.state().hclass.progress(&s).unwrap().0, k);
            h.get_by_label("Change the thread");
            sim.press_start();
            until(&mut h, "sewing", is(State::Sewing));
        }
        sim.finish_part();
        until(&mut h, "done", is(State::Done));
        h.get_by_label("Take the hoop off and trim the jump threads.");
        let v = h.state().hclass_json();
        assert_eq!(v["progress"]["stitch"], v["progress"]["of"]);

        click(&mut h, "Sew Again");
        until(&mut h, "ready again", is(State::Ready));
    }

    /// Traced first, the design follows by itself, and nothing sews before
    /// Start is pressed again.
    #[test]
    fn a_trial_run_goes_round_then_the_design_is_sent() {
        let (mut h, sim) = studio();
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.report.is_some());
        click(&mut h, "Trace the outline first");
        click(&mut h, "Send Design");
        until(&mut h, "the outline", |s| s.ours && s.tracing && s.report.is_some_and(|r| r.state == State::Ready));
        assert!(sim.design()[0].holes.is_empty());
        h.get_by_label("To start the trial run.");
        sim.press_start();
        sim.finish_part();
        until(&mut h, "the design", |s| !s.tracing && is(State::Ready)(s));
        assert!(!sim.design()[0].holes.is_empty());
        assert_eq!(h.state().hclass_json()["progress"]["stitch"], 0);
    }

    #[test]
    fn a_lost_cable_says_so_and_the_job_is_found_again() {
        let (mut h, sim) = studio();
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.report.is_some());
        click(&mut h, "Send Design");
        until(&mut h, "ready", is(State::Ready));
        sim.press_start();
        sim.sew_on(10);
        sim.plug_in(false);
        until(&mut h, "lost", |s| matches!(s.link, Link::Lost(_)));
        h.get_by_label("It keeps sewing; reconnect to follow it.");
        sim.finish_part();
        sim.plug_in(true);
        click(&mut h, "Reconnect");
        until(&mut h, "found", is(State::ThreadChange));

        // And by another ZigZag, with the same design open.
        sim.plug_in(false);
        sim.plug_in(true);
        let (mut h, _) = studio();
        h.state_mut().hclass.sim = Some(sim);
        h.state_mut().send_action();
        until(&mut h, "followed", is(State::ThreadChange));
        assert!(h.state().hclass.sent.is_some());
    }

    #[test]
    fn what_wont_fit_or_cant_be_taken_isnt_sent() {
        let (mut h, sim) = studio();
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.report.is_some());
        // A small hoop on the machine is only said: it can be changed.
        let ctx = h.ctx.clone();
        h.state_mut().set_document(
            zigzag::document::Document::from_svg(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="60mm" viewBox="0 0 200 60"><rect width="200" height="60" fill="#0a55a3"/></svg>"##,
                "wide", None).unwrap(),
        );
        h.run_steps(3);
        assert!(h.state_mut().try_send_hclass(&ctx).is_err());
        assert!(sim.design().is_empty());
        let (mut h, sim) = studio();
        sim.put_on(Some(Hoop::Small));
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.report.is_some());
        click(&mut h, "Send Design");
        until(&mut h, "ready", is(State::Ready));
        let needs = h.state().hclass.sent.as_ref().unwrap().job.hoop;
        assert_eq!(h.query_by_label_contains("or a larger one").is_some(), needs > Hoop::Small);
    }

    #[test]
    fn ending_a_job_goes_back_to_the_design() {
        let (mut h, _) = studio();
        h.state_mut().send_action();
        until(&mut h, "connected", |s| s.report.is_some());
        click(&mut h, "Send Design");
        until(&mut h, "ready", is(State::Ready));
        click(&mut h, "More");
        click(&mut h, "End Job");
        until(&mut h, "forgotten", |s| !s.ours);
        h.run_steps(2);
        assert!(h.state().hclass.sent.is_none());
        assert!(h.query_by_label("Send Design").is_some());
    }

    /// With no machine on the cable (or a build without the link) it says
    /// what to do, and the agent is told too.
    #[test]
    fn an_agent_is_told_to_connect_first() {
        let (mut h, _) = studio();
        h.state_mut().hclass.sim = None;
        let none = serde_json::json!({});
        let r = h.state_mut().run_tool("send_to_machine", &none);
        assert!(r.is_error && format!("{:?}", r.content).contains("H|Class window"), "{r:?}");
        assert!(h.state().hclass.open);
        assert!(!h.state_mut().run_tool("machine_status", &none).is_error);
        assert_eq!(h.state().hclass_json()["connection"], "not connected");
    }
}
