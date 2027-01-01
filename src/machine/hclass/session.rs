//! A conversation with an H|Class over any [`Link`]: its USB cable, or the
//! simulated machine. Blocking calls, made from a worker thread.
//!
//! Every command starts with one control transfer, which the machine
//! answers with a byte: 0 to go on. What it reports, or the data it takes,
//! follows over the two bulk endpoints.
//!
//! The machine also knows commands that run its motors for the factory's
//! tests, and that write its firmware. [`Ask`] hasn't got them, so nothing
//! here can send one.

use super::stream::{Job, PAYLOAD};
use super::{Hoop, notice_help};
use anyhow::{Result, anyhow, bail, ensure};
use std::time::{Duration, Instant};

/// Carries the machine's transfers.
pub trait Link: Send {
    /// A control transfer: what the machine answers, a byte.
    fn control(&mut self, request: u8, value: u16, index: u16) -> Result<u8>;
    /// What the machine has to say after one.
    fn read(&mut self) -> Result<Vec<u8>>;
    /// What a control transfer said was coming.
    fn write(&mut self, data: &[u8]) -> Result<()>;
}

/// No machine on the USB cable.
#[derive(Debug)]
pub struct NotFound;

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No Husqvarna Viking H|Class found on USB.")
    }
}

impl std::error::Error for NotFound {}

/// The machine turned a command down.
#[derive(Debug, PartialEq)]
pub struct Refused(pub u8);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let why = match self.0 {
            0xff => "it isn't ready to embroider (is the embroidery unit on?)",
            0xfd | 0xfe | 0xf0 => "it's busy, or not at a point where it can",
            0xfc | 0xef => "it didn't accept the connection: turn it off and on",
            0xfb | 0xfa => "the design didn't arrive whole",
            0xf9 => "the design is too big for its memory",
            0xf8 => "the design has too many colors",
            _ => "it didn't say why",
        };
        write!(f, "the machine turned it down: {why} (0x{:02x})", self.0)
    }
}

impl std::error::Error for Refused {}

/// Everything ZigZag ever asks an H|Class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Who it is, in the packet it then wants back.
    Hello,
    /// That packet, back.
    Login,
    Firmware,
    Series,
    /// What it's doing, and with what hoop.
    Doing,
    /// The number on its display.
    Notice,
    Fault,
    /// The part it's on.
    Part,
    /// The place in the part, and how many there are.
    Point,
    /// Clears its memory for a design.
    Begin,
    /// A packet of one, and whether another follows.
    Packet { more: bool },
}

impl Ask {
    /// Opcode, length of the answer or data, request and value.
    fn code(self) -> (u8, u8, u8, u16) {
        match self {
            Ask::Hello => (0x8e, 13, 0, 0),
            Ask::Login => (0x8f, 1, 0, 13),
            Ask::Firmware => (0xf0, 10, 0, 0),
            Ask::Series => (0xf4, 16, 1, 0),
            Ask::Doing => (0x80, 1, 1, 0),
            Ask::Notice => (0x81, 1, 1, 0),
            Ask::Fault => (0x82, 1, 1, 0),
            Ask::Part => (0x89, 1, 1, 0),
            Ask::Point => (0x8b, 8, 1, 0),
            Ask::Begin => (0x86, 1, 1, 0),
            Ask::Packet { more } => (0x00, 1, 1, if more { 0x0180 } else { 0x0080 }),
        }
    }
}

/// The part number it gives once every part is sewn.
pub(super) const ALL_SEWN: u8 = 0xed;

const PACKET_STARTS: u8 = 0xb9;
const PACKET_MORE: u8 = 0xbb;
const PACKET_ENDS: u8 = 0xba;

/// The two bytes that end a packet: the sum of what's before them.
fn sum(data: &[u8]) -> [u8; 2] {
    data.iter().fold(0u16, |s, &b| s.wrapping_add(b.into())).to_le_bytes()
}

/// A stream as packets. The last of each part is marked, as the maker's
/// software does.
pub fn packets(job: &Job) -> Vec<Vec<u8>> {
    let n = job.bytes.chunks(PAYLOAD).len();
    let ends = |k: usize| {
        // (A part starts on a packet of its own: see `stream`.)
        k + 1 == n || job.starts.contains(&((k + 1) * PAYLOAD))
    };
    job.bytes.chunks(PAYLOAD).enumerate().map(|(k, c)| {
        let mut p = vec![PACKET_STARTS];
        p.extend(c);
        p.push(if ends(k) { PACKET_ENDS } else { PACKET_MORE });
        let s = sum(&p);
        p.extend(s);
        p
    }).collect()
}

/// What it says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub model: String,
    pub firmware: String,
}

/// What it's doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The embroidery unit isn't on it.
    NoUnit,
    #[default]
    Empty,
    /// It has a design and waits for its Start button.
    Ready,
    Sewing,
    /// It waits for the next thread, then Start.
    ThreadChange,
    /// Stopped in the middle, by its button or for what the notice says.
    Paused,
    Done,
}

impl State {
    /// In English, for the command line and agents.
    pub fn name(self) -> &'static str {
        match self {
            State::NoUnit => "the embroidery unit isn't on",
            State::Empty => "no design",
            State::Ready => "ready to sew: press Start on the machine",
            State::Sewing => "sewing",
            State::ThreadChange => "waiting for a thread change",
            State::Paused => "paused",
            State::Done => "finished",
        }
    }
}

/// The machine as it reported itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    /// The hoop that's on, if it knows it.
    pub hoop: Option<Hoop>,
    /// The number on its display (E6): see [`notice_help`].
    pub notice: u8,
    /// Something broken in the machine: its maker's number for it.
    pub fault: u8,
    /// The part it's on, from 0.
    pub part: usize,
    /// The place in that part, from 1, and how many it has.
    pub point: usize,
    pub points: usize,
}

impl Report {
    /// Worked out from its three status bytes, its part number and its
    /// place in the part. `parts`: how many the design has, if known.
    pub(super) fn new(s: [u8; 3], part: u8, point: u32, points: u32, parts: Option<usize>) -> Report {
        let (point, points) = (point as usize, points as usize);
        let unit = s[0] & 0x10 != 0;
        let mut r = Report {
            state: State::Empty,
            hoop: Hoop::from_code(s[0] & 7).filter(|_| unit),
            notice: s[1] >> 3,
            fault: s[2] >> 3,
            part: usize::from(part.saturating_sub(1)),
            point,
            points,
        };
        let sewing = s[0] & 0x40 != 0;
        // At the end of a part it cuts the thread, its motor on and off,
        // before it says anything of the next: that's the next one's wait,
        // and after the last still sewing.
        let ended = point >= points && points > 0 && !sewing;
        let last = parts.is_none_or(|n| r.part + 1 >= n);
        r.state = if !unit {
            State::NoUnit
        } else if points == 0 {
            State::Empty
        } else if part == ALL_SEWN {
            r.part = parts.unwrap_or(1).saturating_sub(1);
            State::Done
        } else if sewing || (ended && last && r.notice == 0) {
            State::Sewing
        } else if point <= 1 && r.part == 0 {
            State::Ready
        } else if point <= 1 {
            State::ThreadChange
        } else if ended && !last && r.notice == 0 {
            (r.part, r.point) = (r.part + 1, 1);
            State::ThreadChange
        } else {
            State::Paused
        };
        r
    }

    /// What it says is wrong, in English, for the command line and agents.
    pub fn trouble(&self) -> Option<String> {
        if self.fault != 0 {
            return Some(format!("the machine reports a fault (number {}): turn it off and on, and have it serviced if it comes back", self.fault));
        }
        let h = notice_help(self.notice)?;
        Some(format!("E{}: {} {}", self.notice, h.description, h.steps.join(" ")))
    }
}

pub struct Session {
    link: Box<dyn Link>,
    pub info: Info,
    /// How many parts the design it was sent has.
    parts: Option<usize>,
}

impl Session {
    /// Start talking over `link`. The machine gives a packet and wants it
    /// back; only once, as it can lock up after wrong answers.
    pub fn open(link: Box<dyn Link>) -> Result<Session> {
        let mut s = Session { link, info: Info::default(), parts: None };
        let hello = s.ask(Ask::Hello)?;
        ensure!(
            hello.len() == 13 && hello[0] == PACKET_STARTS && hello[10] == PACKET_ENDS && hello[11..] == sum(&hello[..11]),
            "this machine doesn't answer as an H|Class 600E does"
        );
        s.tell(Ask::Login, &hello)?;
        let text = |b: Vec<u8>| String::from_utf8_lossy(&b).trim_matches(|c: char| c.is_control() || c.is_whitespace()).to_string();
        s.info = Info { model: text(s.ask(Ask::Series)?), firmware: text(s.ask(Ask::Firmware)?).trim_start_matches('0').to_string() };
        Ok(s)
    }

    fn start(&mut self, ask: Ask) -> Result<()> {
        let (op, len, request, value) = ask.code();
        match self.link.control(request, value, u16::from_be_bytes([op, len]))? {
            0 => Ok(()),
            no => bail!(Refused(no)),
        }
    }

    /// A question, and its answer.
    fn ask(&mut self, ask: Ask) -> Result<Vec<u8>> {
        self.start(ask)?;
        let mut r = self.link.read()?;
        r.truncate(ask.code().1.into());
        ensure!(!r.is_empty(), "the machine sent an empty answer");
        Ok(r)
    }

    fn byte(&mut self, ask: Ask) -> Result<u8> {
        Ok(self.ask(ask)?[0])
    }

    /// Data, and the machine's word that it has it.
    fn tell(&mut self, ask: Ask, data: &[u8]) -> Result<()> {
        self.start(ask)?;
        self.link.write(data)?;
        match self.link.read()?.first() {
            Some(0) => Ok(()),
            Some(&no) => bail!(Refused(no)),
            None => bail!("the machine didn't confirm it"),
        }
    }

    fn point(&mut self) -> Result<(u32, u32)> {
        let r = self.ask(Ask::Point)?;
        let four = |k: usize| r.get(k..k + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
        four(0).zip(four(4)).ok_or_else(|| anyhow!("the machine sent a short answer"))
    }

    /// What it's doing.
    pub fn report(&mut self) -> Result<Report> {
        let s = [self.byte(Ask::Doing)?, self.byte(Ask::Notice)?, self.byte(Ask::Fault)?];
        let part = self.byte(Ask::Part)?;
        let (point, points) = self.point()?;
        Ok(Report::new(s, part, point, points, self.parts))
    }

    /// Put `job` on the machine, in place of the design it has. It doesn't
    /// move: someone presses Start on it.
    pub fn send(&mut self, job: &Job, mut on_progress: impl FnMut(f32)) -> Result<()> {
        let now = self.report()?;
        ensure!(now.state != State::NoUnit, "{}", Refused(0xff));
        ensure!(now.state != State::Sewing, "the machine is sewing");
        let all = packets(job);
        // (Just after a job it can take a while to be ready.)
        let mut tries = 0;
        loop {
            match self.byte(Ask::Begin)? {
                0 => break,
                0xfd | 0xfe if tries < 100 => tries += 1,
                no => bail!(Refused(no)),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.parts = Some(job.parts.len());
        for (k, p) in all.iter().enumerate() {
            self.tell(Ask::Packet { more: k + 1 < all.len() }, p)?;
            on_progress((k + 1) as f32 / all.len() as f32);
        }
        // It counts what it was sent: the same as went, or it isn't whole.
        let want = job.parts.first().map_or(0, |p| p.sewn.len());
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let (at, n) = self.point()?;
            if n as usize == want && at <= 1 {
                return Ok(());
            }
            ensure!(Instant::now() < until, "the machine has {n} places of {want} in the first color: send it again");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The design on the machine is `job`, which another session sent.
    pub fn resume(&mut self, job: &Job) {
        self.parts = Some(job.parts.len());
    }
}

impl Job {
    /// Whether what the machine reports can be this design.
    pub fn is_on(&self, r: &Report) -> bool {
        match r.state {
            State::Empty | State::NoUnit => false,
            State::Done => true,
            // (Waiting for the next thread it still counts the last.)
            _ => [r.part, r.part.saturating_sub(1)].iter().any(|&k| self.parts.get(k).is_some_and(|p| p.sewn.len() == r.points)),
        }
    }
}
