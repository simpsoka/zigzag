//! A Wi-Fi USB stick reached directly on the local network, by address
//! and access code. No account and no cloud: every call goes to the stick.
mod settings;
mod setup;
mod ui;
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use zigzag::cloud::{self, Api, Refused};

const CODE_HEADER: &str = "X-Access-Code";
const RENAMES: usize = 9;
const BUTTON_POLL: Duration = Duration::from_secs(2);
const BUTTON_WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LocalStick {
    pub id: String,
    pub name: String,
    pub host: String,
    pub code: String,
    /// The machine profile it's assigned to.
    pub machine: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LocalStatus {
    pub online: bool,
    pub usb_host: bool,
    pub busy: bool,
    pub board: String,
}

/// A stick that answered at an address.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spotted {
    pub host: String,
    pub name: String,
    pub board: String,
}

/// What a stick holds, as last listed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StickFiles {
    pub total: u64,
    pub free: u64,
    pub files: Vec<(String, u64)>,
    pub truncated: bool,
}

enum Reply {
    Added(LocalStick, LocalStatus),
    Status(Vec<(String, LocalStatus)>),
    Files(String, StickFiles),
    Deleted(String, StickFiles),
    Checked(Spotted),
    Failed(String),
    Cancelled,
}

/// What a request is for, so each part of the UI waits only on its own.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Status,
    Check,
    Add,
    Files,
}

/// How long a look at a stick's status may take: a stick that is off
/// shouldn't hold a spinner for long.
const LOOK: Duration = Duration::from_secs(4);

/// An Add that waits for the stick's button. The thread clears `waiting`
/// when it ends, and stops at its next look once `cancel` is set.
#[derive(Clone, Default)]
struct Pairing {
    cancel: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct LocalPanel {
    pub sticks: Vec<LocalStick>,
    pub status: HashMap<String, LocalStatus>,
    pub files: HashMap<String, StickFiles>,
    pub error: Option<String>,
    /// The last send's refusal, before anything was written.
    pub send_error: Option<String>,
    /// The stick the running send is writing to.
    pub sending: Option<String>,
    asked: bool,
    form: settings::Form,
    setup: setup::Flow,
    /// The last address that answered, for setup to take.
    checked: Option<Spotted>,
    pairing: Option<Pairing>,
    pending: Vec<(Kind, mpsc::Receiver<Reply>)>,
}
pub(super) use LocalPanel as Panel;

fn api(host: &str) -> Api {
    Api::new(&format!("http://{}", zigzag::machine::wlan::clean_host(host)))
}

fn look(host: &str) -> Api {
    api(host).with_max_time(LOOK)
}

pub(crate) fn local_error(e: &Refused, host: &str) -> String {
    match e.status {
        0 => tr!("Couldn't reach the stick at {host}", host = host),
        401 => tr("Wrong access code").into(),
        409 => tr("Name already on the stick").into(),
        413 => tr("File too large for the stick").into(),
        503 => tr("The stick is busy. Try again.").into(),
        507 => tr("Not enough room on the stick").into(),
        status => tr!("The stick refused the file ({status})", status = status),
    }
}

/// A delete that failed. A file already gone is not a failure.
fn delete_error(e: &Refused, host: &str, path: &str) -> String {
    match e.status {
        0 | 401 | 503 => local_error(e, host),
        _ => tr!("Couldn't delete {path} from the stick", path = path),
    }
}

fn read_status(v: &Value) -> LocalStatus {
    LocalStatus {
        online: true,
        usb_host: v["usbHost"].as_bool().unwrap_or(false),
        busy: v["busy"].as_bool().unwrap_or(false),
        board: v["board"].as_str().unwrap_or("").into(),
    }
}

fn read_files(v: &Value) -> StickFiles {
    StickFiles {
        total: v["total"].as_u64().unwrap_or(0),
        free: v["free"].as_u64().unwrap_or(0),
        files: v["files"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| Some((f["path"].as_str()?.to_owned(), f["size"].as_u64()?)))
                    .collect()
            })
            .unwrap_or_default(),
        truncated: v["truncated"].as_bool().unwrap_or(false),
    }
}

fn status(host: &str) -> Result<LocalStatus, String> {
    look(host)
        .call("GET", "/api/status", None, &[])
        .map(|v| read_status(&v))
        .map_err(|e| local_error(&e, host))
}

fn list(host: &str, code: &str) -> Result<StickFiles, String> {
    api(host)
        .call("GET", "/api/files", None, &[(CODE_HEADER, code)])
        .map(|v| read_files(&v))
        .map_err(|e| local_error(&e, host))
}

fn file_url(path: &str) -> String {
    format!("/files?path={}", cloud::encode(path))
}

fn delete(host: &str, code: &str, path: &str) -> Result<(), String> {
    api(host)
        .call("DELETE", &file_url(path), None, &[(CODE_HEADER, code)])
        .map(|_| ())
        .or_else(|e| if e.status == 404 { Ok(()) } else { Err(delete_error(&e, host, path)) })
}

/// The stick's name for a host the user typed, if it tells us one.
fn probe(host: &str, code: &str) -> Result<(String, LocalStatus), String> {
    let v = look(host)
        .call("GET", "/api/status", None, &[])
        .map_err(|e| local_error(&e, host))?;
    list(host, code)?;
    Ok((stick_name(&v, host), read_status(&v)))
}

/// What the stick calls itself: its display name, else its hostname, else the address.
fn stick_name(status: &Value, host: &str) -> String {
    ["name", "hostname"]
        .iter()
        .find_map(|k| status[*k].as_str().filter(|n| !n.is_empty()))
        .unwrap_or(zigzag::machine::wlan::clean_host(host))
        .into()
}

/// The code a stick shows while its button's window is open: now, or
/// within `limit`. `None` when told to stop.
fn wait_for_code(host: &str, every: Duration, limit: Duration, pairing: &Pairing) -> Result<Option<String>, String> {
    let code = |v: &Value| v["code"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
    let ask = || look(host).call("GET", "/api/status", None, &[]);
    let first = ask().map_err(|e| local_error(&e, host))?;
    if let Some(code) = code(&first) {
        return Ok(Some(code));
    }
    pairing.waiting.store(true, Ordering::Relaxed);
    let end = Instant::now() + limit;
    loop {
        let next = Instant::now() + every;
        while Instant::now() < next {
            if pairing.cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            std::thread::sleep(every.min(Duration::from_millis(20)));
        }
        if pairing.cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // A stick that drops off for a moment is still worth waiting for.
        if let Some(code) = ask().ok().as_ref().and_then(code) {
            return Ok(Some(code));
        }
        if Instant::now() >= end {
            return Err(tr("The stick's button wasn't pressed in time. Try again.").into());
        }
    }
}

/// Write a design and its companions to a stick, and say where it went.
/// A name taken on the stick is tried again as `Name-2` to `Name-9`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn upload(
    host: &str,
    code: &str,
    folder: &str,
    stem: &str,
    ext: &str,
    bytes: &[u8],
    companions: &[(&str, Vec<u8>)],
    stop: &SendStop,
) -> Result<String, String> {
    let api = api(host);
    let put = |name: &str, ext: &str, body: &[u8]| {
        let path = format!("{folder}{name}.{ext}");
        api.call(
            "POST",
            &file_url(&path),
            Some(("application/octet-stream", body)),
            &[(CODE_HEADER, code)],
        )
        .map(|_| path)
    };
    let mut chosen = None;
    for n in 1..=RENAMES {
        if stop.requested() {
            return Err(tr("Stopped").into());
        }
        let name = if n == 1 {
            stem.to_owned()
        } else {
            format!("{stem}-{n}")
        };
        match put(&name, ext, bytes) {
            Ok(path) => {
                chosen = Some((name, path));
                break;
            }
            Err(e) if e.status == 409 && n < RENAMES => {}
            Err(e) => return Err(local_error(&e, host)),
        }
    }
    let (name, path) = chosen.ok_or_else(|| tr("Name already on the stick").to_owned())?;
    for (ext, body) in companions {
        if stop.requested() {
            return Err(tr("Stopped").into());
        }
        put(&name, ext, body).map_err(|e| local_error(&e, host))?;
    }
    Ok(path)
}

impl LocalPanel {
    pub(super) fn load() -> Self {
        Self {
            sticks: serde_json::from_value(stored()["local"].clone()).unwrap_or_default(),
            ..Default::default()
        }
    }

    fn save(&self) {
        let sticks = self.sticks.clone();
        store(|v| v["local"] = serde_json::to_value(sticks).unwrap_or(Value::Null));
    }

    fn next_id(&self) -> String {
        let n = (1..)
            .find(|n| !self.sticks.iter().any(|s| s.id == format!("local-{n}")))
            .unwrap_or(1);
        format!("local-{n}")
    }

    fn run(&mut self, kind: Kind, ctx: &egui::Context, request: impl FnOnce() -> Reply + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending.push((kind, rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(request());
            ctx.request_repaint();
        });
    }

    fn waiting_on(&self, kind: Kind) -> bool {
        self.pending.iter().any(|(k, _)| *k == kind)
    }

    /// Asking the sticks how they are.
    pub(crate) fn refreshing(&self) -> bool {
        self.waiting_on(Kind::Status)
    }

    /// Asking an address whether a stick is there.
    pub(super) fn checking(&self) -> bool {
        self.waiting_on(Kind::Check)
    }

    /// Adding a stick, including the wait for its button.
    pub(crate) fn adding(&self) -> bool {
        self.waiting_on(Kind::Add)
    }

    /// Listing or deleting files on a stick.
    pub(crate) fn listing(&self) -> bool {
        self.waiting_on(Kind::Files)
    }

    pub(crate) fn waiting_for_button(&self) -> bool {
        self.pairing.as_ref().is_some_and(|p| p.waiting.load(Ordering::Relaxed))
    }

    /// Stop an Add at once. Its thread ends at its next look, and anything
    /// it says after this is lost with its receiver.
    pub(crate) fn cancel_add(&mut self) {
        if let Some(p) = self.pairing.take() {
            p.cancel.store(true, Ordering::Relaxed);
            p.waiting.store(false, Ordering::Relaxed);
        }
        self.pending.retain(|(k, _)| *k != Kind::Add);
    }

    /// Forget an address check still under way.
    pub(super) fn cancel_check(&mut self) {
        self.pending.retain(|(k, _)| *k != Kind::Check);
    }

    /// Ask the sticks how they are, once for as long as a window shows them.
    pub(super) fn ask_once(&mut self, ctx: &egui::Context) {
        if !self.asked {
            self.asked = true;
            self.send_error = None;
            self.refresh_status(ctx);
        }
    }

    /// No window shows the sticks now: ask again when one does.
    pub(super) fn rest(&mut self) {
        self.asked = false;
    }

    pub(crate) fn poll(&mut self) {
        let mut replies = Vec::new();
        self.pending.retain(|(kind, rx)| match rx.try_recv() {
            Ok(r) => {
                replies.push((*kind, r));
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => {
                replies.push((*kind, Reply::Failed(tr("The stick didn't answer.").into())));
                false
            }
        });
        for (kind, reply) in replies {
            match reply {
                Reply::Added(stick, status) => {
                    self.pairing = None;
                    self.error = None;
                    self.status.insert(stick.id.clone(), status);
                    let same = |s: &LocalStick| {
                        let host = |s: &str| zigzag::machine::wlan::clean_host(s).to_ascii_lowercase();
                        host(&s.host) == host(&stick.host)
                    };
                    match self.sticks.iter_mut().find(|s| same(s)) {
                        Some(old) => old.code = stick.code,
                        None => self.sticks.push(stick),
                    }
                    self.save();
                }
                Reply::Status(all) => {
                    self.status.extend(all);
                }
                Reply::Files(id, files) | Reply::Deleted(id, files) => {
                    self.error = None;
                    self.files.insert(id, files);
                }
                Reply::Failed(e) => {
                    if kind == Kind::Add {
                        self.pairing = None;
                    }
                    self.error = Some(e);
                }
                Reply::Checked(found) => {
                    self.error = None;
                    self.checked = Some(found);
                }
                Reply::Cancelled => {}
            }
        }
    }

    /// Check an address and code, then save the stick. With no code,
    /// wait for one: a press of the stick's button shows it.
    pub(crate) fn add(&mut self, ctx: &egui::Context, host: String, code: String) {
        self.add_within(ctx, host, code, BUTTON_POLL, BUTTON_WAIT);
    }

    fn add_within(&mut self, ctx: &egui::Context, host: String, code: String, every: Duration, limit: Duration) {
        self.cancel_add();
        self.error = None;
        let id = self.next_id();
        let pairing = Pairing::default();
        self.pairing = Some(pairing.clone());
        self.run(Kind::Add, ctx, move || {
            let code = if code.trim().is_empty() {
                let found = wait_for_code(&host, every, limit, &pairing);
                pairing.waiting.store(false, Ordering::Relaxed);
                match found {
                    Ok(Some(code)) => code,
                    Ok(None) => return Reply::Cancelled,
                    Err(e) => return Reply::Failed(e),
                }
            } else {
                code.trim().to_owned()
            };
            match probe(&host, &code) {
                Ok((name, status)) => Reply::Added(
                    LocalStick {
                        id,
                        name,
                        host: zigzag::machine::wlan::clean_host(&host).into(),
                        code,
                        machine: None,
                    },
                    status,
                ),
                Err(e) => Reply::Failed(e),
            }
        });
    }

    /// Ask an address for its status: is a stick there?
    pub(super) fn check(&mut self, ctx: &egui::Context, host: String) {
        self.error = None;
        self.checked = None;
        self.cancel_check();
        self.run(Kind::Check, ctx, move || {
            match look(&host).call("GET", "/api/status", None, &[]) {
                Ok(v) => Reply::Checked(Spotted {
                    name: stick_name(&v, &host),
                    board: read_status(&v).board,
                    host,
                }),
                Err(e) => Reply::Failed(local_error(&e, &host)),
            }
        });
    }

    pub(crate) fn rename(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if let Some(s) = self.sticks.iter_mut().find(|s| s.id == id)
            && !name.is_empty()
        {
            s.name = name.into();
            self.save();
        }
    }

    pub(crate) fn assign(&mut self, id: &str, machine: Option<String>) {
        if let Some(s) = self.sticks.iter_mut().find(|s| s.id == id) {
            s.machine = machine;
            self.save();
        }
    }

    pub(crate) fn remove(&mut self, id: &str) {
        self.sticks.retain(|s| s.id != id);
        self.status.remove(id);
        self.files.remove(id);
        self.save();
    }

    /// Ask every stick how it is. Only on request: nothing asks by itself.
    pub(crate) fn refresh_status(&mut self, ctx: &egui::Context) {
        let sticks = self.sticks.clone();
        if sticks.is_empty() || self.refreshing() {
            return;
        }
        self.run(Kind::Status, ctx, move || {
            let handles: Vec<_> = sticks
                .into_iter()
                .map(|s| {
                    std::thread::spawn(move || {
                        let now = status(&s.host).unwrap_or_default();
                        (s.id, now)
                    })
                })
                .collect();
            Reply::Status(handles.into_iter().filter_map(|h| h.join().ok()).collect())
        });
    }

    pub(crate) fn list_files(&mut self, ctx: &egui::Context, id: &str) {
        let Some(s) = self.sticks.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.run(Kind::Files, ctx, move || match list(&s.host, &s.code) {
            Ok(files) => Reply::Files(s.id, files),
            Err(e) => Reply::Failed(e),
        });
    }

    /// Delete these paths, then list again.
    pub(crate) fn delete_files(&mut self, ctx: &egui::Context, id: &str, paths: Vec<String>) {
        let Some(s) = self.sticks.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.run(Kind::Files, ctx, move || {
            for path in &paths {
                if let Err(e) = delete(&s.host, &s.code, path) {
                    return Reply::Failed(e);
                }
            }
            match list(&s.host, &s.code) {
                Ok(files) => Reply::Deleted(s.id, files),
                Err(e) => Reply::Failed(e),
            }
        });
    }

    pub(crate) fn sticks_for<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a LocalStick> {
        self.sticks
            .iter()
            .filter(move |s| s.machine.as_deref() == Some(profile))
    }
}

impl Studio {
    /// The local stick's own answer (201) is the receipt: there's no
    /// account and nothing to ask again.
    pub(crate) fn send_to_local(&mut self, ctx: egui::Context, id: String) -> Result<(), String> {
        if crate::teach::rehearse::stops_at("a design sent to a machine") || self.teach.acting() {
            return Err(tr("Cancel").into());
        }
        let stick = self
            .wlan
            .local
            .sticks
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| tr("Not connected").to_owned())?;
        let profile = self.send_profile().map(|p| p.id.clone());
        if stick.machine.is_none() || stick.machine != profile {
            return Err(tr("Not connected").into());
        }
        let ext = self
            .connect_format()
            .ok_or_else(|| tr("This machine has no file format to send.").to_owned())?;
        self.require_plan().map_err(|e| couldnt_write(true, &e))?;
        if let Some(e) = self.wlan_problem_shown(None) {
            return Err(e);
        }
        let bytes = self.fitting_file(ext, None, true)?;
        let beside = zigzag::formats::companions(&self.ed.design, ext);
        let stem = usb::machine_name(&self.file_stem());
        let name = format!("{stem}.{ext}");
        let label = tr!("Local stick · {name}", name = stick.name);
        let shared = self.wlan.shared.clone();
        let stop = shared.lock().unwrap().begin_send(name.clone(), true)?;
        self.wlan.local.sending = Some(id.clone());
        std::thread::spawn(move || {
            let folder = connect::folder_for(ext);
            let result = upload(&stick.host, &stick.code, folder, &stem, ext, &bytes, &beside, &stop);
            let mut s = shared.lock().unwrap();
            s.sending = None;
            s.sent = Some(Sent {
                finished: Instant::now(),
                to: Dest::Local(id),
                label,
                name: result.as_ref().cloned().unwrap_or(name),
                result: result.map(Some),
            });
            ctx.request_repaint();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    type Step = (&'static str, String, u16, Value);
    pub(super) type Seen = Arc<std::sync::Mutex<Vec<(String, String, Vec<u8>)>>>;

    /// Stops the server it came with when dropped.
    pub(super) struct Stop(Arc<AtomicBool>);

    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    /// A stick that answers anything, with the code `12345678`, and
    /// remembers what it was asked.
    pub(super) fn stick_server() -> (String, Seen, Stop) {
        stick_server_with(false)
    }

    /// `pairing` for a stick whose button was just pressed.
    pub(super) fn stick_server_with(pairing: bool) -> (String, Seen, Stop) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let host = server.server_addr().to_ip().unwrap().to_string();
        let seen = Seen::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (log, done) = (seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                let Ok(Some(mut req)) = server.recv_timeout(Duration::from_millis(50)) else {
                    continue;
                };
                let mut body = Vec::new();
                req.as_reader().read_to_end(&mut body).unwrap();
                let (method, url) = (req.method().as_str().to_owned(), req.url().to_owned());
                log.lock().unwrap().push((method.clone(), url.clone(), body));
                let (status, reply) = match (method.as_str(), url.as_str()) {
                    ("GET", "/api/status") if pairing => (200, pairing_status().to_string()),
                    ("GET", "/api/status") => (200, status_reply().to_string()),
                    ("GET", "/api/files") => (200, files_reply().to_string()),
                    ("POST", _) => (201, "{}".into()),
                    _ => (204, String::new()),
                };
                req.respond(tiny_http::Response::from_string(reply).with_status_code(status)).unwrap();
            }
        });
        (host, seen, Stop(stop))
    }

    fn serve(steps: Vec<Step>) -> (String, std::thread::JoinHandle<Vec<Vec<u8>>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let host = server.server_addr().to_ip().unwrap().to_string();
        let worker = std::thread::spawn(move || {
            let mut bodies = Vec::new();
            for (method, url, status, reply) in steps {
                let mut req = server.recv_timeout(Duration::from_secs(6)).unwrap().unwrap();
                assert_eq!((req.method().as_str(), req.url()), (method, url.as_str()));
                let has_code = req.headers().iter().any(|h| {
                    h.field.equiv(CODE_HEADER) && h.value.as_str() == "12345678"
                });
                if url != "/api/status" {
                    assert!(has_code, "{url} sent without the code");
                }
                let mut body = Vec::new();
                req.as_reader().read_to_end(&mut body).unwrap();
                bodies.push(body);
                let text = if reply.is_null() { String::new() } else { reply.to_string() };
                req.respond(tiny_http::Response::from_string(text).with_status_code(status))
                    .unwrap();
            }
            bodies
        });
        (host, worker)
    }

    fn step(method: &'static str, url: &str, status: u16, reply: Value) -> Step {
        (method, url.into(), status, reply)
    }

    fn error(message: &str) -> Value {
        serde_json::json!({ "error": message })
    }

    fn up(host: &str, stem: &str, ext: &str, beside: &[(&str, Vec<u8>)]) -> Result<String, String> {
        upload(host, "12345678", connect::folder_for(ext), stem, ext, b"data", beside, &SendStop::default())
    }

    pub(super) fn files_reply() -> Value {
        serde_json::json!({"total": 1000, "free": 400, "files": [{"path": "EMB/Embf/a.jef", "size": 123}], "truncated": false})
    }

    pub(super) fn status_reply() -> Value {
        serde_json::json!({"board": "s3", "storage": "sd", "ip": "x", "hostname": "workshop", "usbHost": true, "busy": false, "net": "online"})
    }

    #[test]
    fn probe_names_the_stick_from_its_hostname() {
        let (host, worker) = serve(vec![
            step("GET", "/api/status", 200, status_reply()),
            step("GET", "/api/files", 200, files_reply()),
        ]);
        let (name, status) = probe(&host, "12345678").unwrap();
        assert_eq!(name, "workshop");
        assert!(status.online && status.usb_host && !status.busy);
        assert_eq!(status.board, "s3");
        worker.join().unwrap();
    }

    #[test]
    fn probe_prefers_the_display_name() {
        let mut reply = status_reply();
        reply["name"] = "Embroidery Connect".into();
        let (host, worker) = serve(vec![
            step("GET", "/api/status", 200, reply),
            step("GET", "/api/files", 200, files_reply()),
        ]);
        assert_eq!(probe(&host, "12345678").unwrap().0, "Embroidery Connect");
        worker.join().unwrap();
    }

    #[test]
    fn probe_without_a_hostname_uses_the_address() {
        let (host, worker) = serve(vec![
            step("GET", "/api/status", 200, serde_json::json!({"hostname": ""})),
            step("GET", "/api/files", 200, files_reply()),
        ]);
        assert_eq!(probe(&format!("http://{host}/"), "12345678").unwrap().0, host);
        worker.join().unwrap();
    }

    #[test]
    fn wrong_code_is_said() {
        let (host, worker) = serve(vec![
            step("GET", "/api/status", 200, status_reply()),
            step("GET", "/api/files", 401, error("bad code")),
        ]);
        assert_eq!(probe(&host, "12345678").unwrap_err(), tr("Wrong access code"));
        worker.join().unwrap();
    }

    #[test]
    fn closed_port_is_unreachable() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let host = format!("127.0.0.1:{port}");
        assert_eq!(
            probe(&host, "12345678").unwrap_err(),
            tr!("Couldn't reach the stick at {host}", host = host)
        );
    }

    #[test]
    fn jef_goes_in_its_folder() {
        let (host, worker) = serve(vec![step(
            "POST",
            "/files?path=EMB%2FEmbf%2FBadge.jef",
            201,
            serde_json::json!({"path": "EMB/Embf/Badge.jef", "size": 4}),
        )]);
        assert_eq!(up(&host, "Badge", "jef", &[]).unwrap(), "EMB/Embf/Badge.jef");
        assert_eq!(worker.join().unwrap(), vec![b"data".to_vec()]);
    }

    #[test]
    fn a_taken_name_falls_through_to_the_next() {
        let (host, worker) = serve(vec![
            step("POST", "/files?path=Badge.pes", 409, error("exists")),
            step("POST", "/files?path=Badge-2.pes", 201, serde_json::json!({})),
        ]);
        assert_eq!(up(&host, "Badge", "pes", &[]).unwrap(), "Badge-2.pes");
        worker.join().unwrap();
    }

    #[test]
    fn names_run_out_after_nine() {
        let mut steps = vec![step("POST", "/files?path=Badge.pes", 409, error("exists"))];
        steps.extend((2..=9).map(|n| step("POST", &format!("/files?path=Badge-{n}.pes"), 409, error("exists"))));
        let (host, worker) = serve(steps);
        assert_eq!(up(&host, "Badge", "pes", &[]).unwrap_err(), tr("Name already on the stick"));
        worker.join().unwrap();
    }

    #[test]
    fn refusals_are_said_plainly() {
        for (status, said) in [
            (507, tr("Not enough room on the stick").to_owned()),
            (413, tr("File too large for the stick").to_owned()),
            (503, tr("The stick is busy. Try again.").to_owned()),
            (400, tr!("The stick refused the file ({status})", status = 400)),
        ] {
            let (host, worker) = serve(vec![step("POST", "/files?path=Badge.pes", status, error("no"))]);
            assert_eq!(up(&host, "Badge", "pes", &[]).unwrap_err(), said);
            worker.join().unwrap();
        }
    }

    #[test]
    fn exp_is_sent_with_its_inf() {
        let (host, worker) = serve(vec![
            step("POST", "/files?path=Badge.exp", 201, serde_json::json!({})),
            step("POST", "/files?path=Badge.inf", 201, serde_json::json!({})),
        ]);
        let beside = [("inf", b"info".to_vec())];
        assert_eq!(up(&host, "Badge", "exp", &beside).unwrap(), "Badge.exp");
        assert_eq!(worker.join().unwrap(), vec![b"data".to_vec(), b"info".to_vec()]);
    }

    #[test]
    fn companion_follows_a_renamed_design() {
        let (host, worker) = serve(vec![
            step("POST", "/files?path=Badge.exp", 409, error("exists")),
            step("POST", "/files?path=Badge-2.exp", 201, serde_json::json!({})),
            step("POST", "/files?path=Badge-2.inf", 201, serde_json::json!({})),
        ]);
        let beside = [("inf", b"info".to_vec())];
        assert_eq!(up(&host, "Badge", "exp", &beside).unwrap(), "Badge-2.exp");
        worker.join().unwrap();
    }

    #[test]
    fn a_stop_is_honoured() {
        let stop = SendStop::default();
        stop.request();
        let err = upload("127.0.0.1:1", "x", "", "Badge", "pes", b"", &[], &stop).unwrap_err();
        assert_eq!(err, tr("Stopped"));
    }

    #[test]
    fn files_are_listed() {
        let (host, worker) = serve(vec![step("GET", "/api/files", 200, files_reply())]);
        let files = list(&host, "12345678").unwrap();
        assert_eq!(files.free, 400);
        assert_eq!(files.files, vec![("EMB/Embf/a.jef".to_owned(), 123)]);
        assert!(!files.truncated);
        worker.join().unwrap();
    }

    #[test]
    fn delete_accepts_an_empty_204() {
        let (host, worker) = serve(vec![
            step("DELETE", "/files?path=EMB%2FEmbf%2Fa.jef", 204, Value::Null),
            step("DELETE", "/files?path=gone.pes", 404, error("missing")),
        ]);
        assert!(delete(&host, "12345678", "EMB/Embf/a.jef").is_ok());
        assert!(delete(&host, "12345678", "gone.pes").is_ok(), "already gone");
        worker.join().unwrap();
    }

    #[test]
    fn a_refused_delete_names_the_file() {
        let (host, worker) = serve(vec![step("DELETE", "/files?path=a.pes", 500, error("no"))]);
        assert_eq!(
            delete(&host, "12345678", "a.pes").unwrap_err(),
            tr!("Couldn't delete {path} from the stick", path = "a.pes")
        );
        worker.join().unwrap();
    }

    pub(super) fn pairing_status() -> Value {
        serde_json::json!({"hostname": "workshop", "usbHost": true, "pairing": true, "code": "12345678"})
    }

    #[test]
    fn button_press_code_is_picked_up_on_the_second_look() {
        let (host, worker) = serve(vec![
            step("GET", "/api/status", 200, status_reply()),
            step("GET", "/api/status", 200, pairing_status()),
            step("GET", "/api/status", 200, pairing_status()),
            step("GET", "/api/files", 200, files_reply()),
        ]);
        let mut panel = LocalPanel::default();
        panel.add_within(&egui::Context::default(), host, String::new(), Duration::from_millis(20), Duration::from_secs(5));
        for _ in 0..500 {
            panel.poll();
            if !panel.sticks.is_empty() || panel.error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(panel.error, None);
        assert_eq!(panel.sticks[0].code, "12345678");
        assert!(!panel.waiting_for_button());
        worker.join().unwrap();
    }

    #[test]
    fn a_waiting_add_says_so_and_can_be_cancelled() {
        let (host, _seen, _server) = stick_server();
        let mut panel = LocalPanel::default();
        panel.add_within(&egui::Context::default(), host, String::new(), Duration::from_millis(20), Duration::from_secs(30));
        for _ in 0..200 {
            if panel.waiting_for_button() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(panel.waiting_for_button());
        panel.cancel_add();
        assert!(!panel.waiting_for_button());
        for _ in 0..200 {
            panel.poll();
            if !panel.adding() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!panel.adding());
        assert!(panel.sticks.is_empty() && panel.error.is_none());
    }

    fn wait_until(panel: &mut LocalPanel, done: impl Fn(&LocalPanel) -> bool) {
        for _ in 0..300 {
            panel.poll();
            if done(panel) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never happened");
    }

    #[test]
    fn cancelling_a_button_wait_frees_the_panel_at_once_and_ignores_a_late_reply() {
        let (host, _seen, _server) = stick_server_with(true);
        let ctx = egui::Context::default();
        let mut panel = LocalPanel::default();
        panel.add_within(&ctx, host, String::new(), Duration::from_millis(20), Duration::from_secs(30));
        assert!(panel.adding());
        panel.cancel_add();
        assert!(!panel.adding());
        std::thread::sleep(Duration::from_millis(400));
        panel.poll();
        assert!(panel.sticks.is_empty() && panel.error.is_none());
    }

    #[test]
    fn pairing_again_leaves_one_add_and_stops_the_first() {
        let (host, _seen, _server) = stick_server();
        let ctx = egui::Context::default();
        let mut panel = LocalPanel::default();
        panel.add_within(&ctx, host.clone(), String::new(), Duration::from_millis(20), Duration::from_secs(30));
        let first = panel.pairing.clone().unwrap();
        panel.add_within(&ctx, host, String::new(), Duration::from_millis(20), Duration::from_secs(30));
        assert_eq!(panel.pending.iter().filter(|(k, _)| *k == Kind::Add).count(), 1);
        assert!(first.cancel.load(Ordering::Relaxed));
        assert!(!panel.pairing.as_ref().unwrap().cancel.load(Ordering::Relaxed));
        panel.cancel_add();
    }

    #[test]
    fn refresh_finishes_while_a_button_wait_goes_on() {
        let (host, _seen, _server) = stick_server();
        let ctx = egui::Context::default();
        let mut panel = LocalPanel::default();
        panel.sticks.push(LocalStick {
            id: "local-1".into(),
            name: "workshop".into(),
            host: host.clone(),
            code: "12345678".into(),
            machine: None,
        });
        panel.add_within(&ctx, host, String::new(), Duration::from_millis(20), Duration::from_secs(30));
        panel.refresh_status(&ctx);
        panel.refresh_status(&ctx);
        assert_eq!(panel.pending.iter().filter(|(k, _)| *k == Kind::Status).count(), 1);
        wait_until(&mut panel, |p| !p.refreshing());
        assert!(panel.status["local-1"].online);
        assert!(panel.adding());
        panel.cancel_add();
    }

    #[test]
    fn no_button_press_times_out() {
        let (host, _seen, _server) = stick_server();
        let pairing = Pairing::default();
        let started = Instant::now();
        let err = wait_for_code(&host, Duration::from_millis(10), Duration::from_millis(60), &pairing).unwrap_err();
        assert_eq!(err, tr("The stick's button wasn't pressed in time. Try again."));
        assert!(started.elapsed() >= Duration::from_millis(60));
    }

    #[test]
    fn ids_are_numbered_and_assigned() {
        let mut p = LocalPanel::default();
        let stick = |id: &str| LocalStick {
            id: id.into(),
            name: "a".into(),
            host: "h".into(),
            code: "c".into(),
            machine: None,
        };
        p.sticks = vec![stick("local-1"), stick("local-3")];
        assert_eq!(p.next_id(), "local-2");
        p.assign("local-3", Some("brother-4x4".into()));
        assert_eq!(p.sticks_for("brother-4x4").count(), 1);
        p.rename("local-1", " Shop ");
        assert_eq!(p.sticks[0].name, "Shop");
        p.remove("local-1");
        assert_eq!(p.sticks.len(), 1);
    }
}
