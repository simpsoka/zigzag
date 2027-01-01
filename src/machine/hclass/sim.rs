//! A simulated H|Class: answers as the real one did, and sews what it's
//! sent at some speed, so the whole way can be tried and tested without
//! one. It reads packets and stitches by itself, with nothing from
//! [`super::stream`] or [`super::session`]: a mistake there isn't made
//! again here. It only knows what's known of the real machine.

use super::session::{ALL_SEWN, Link};
use super::{At, Hoop, ORIGIN};
use anyhow::{Result, bail, ensure};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct SimConfig {
    /// Stitches and jumps done a second.
    pub points_per_s: f64,
    /// Seconds the simulated person takes to do each thing at the machine
    /// (press Start, change the thread, rethread). `None`: there's nobody,
    /// and [`Sim::press_start`] does it.
    pub person_s: Option<f64>,
    /// The hoop that's on.
    pub hoop: Option<Hoop>,
    /// The embroidery unit is on.
    pub unit: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        SimConfig { points_per_s: 60.0, person_s: Some(2.5), hoop: Some(Hoop::Large), unit: true }
    }
}

const HELLO: [u8; 13] = [0xb9, b'H', b'C', b'L', b'A', b'S', b'S', b'0', b'0', b'2', 0xba, 0xc3, 0x03];
const SUM_OF_HELLO: usize = 11;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Doing {
    Nothing,
    Waiting,
    Sewing,
    Done,
}

/// One part as the simulated machine understood it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Every hole the needle makes, from the corner of the largest hoop,
    /// in steps.
    pub holes: Vec<At>,
    pub jumps: usize,
    /// What the machine counts: the start, then stitches and jumps.
    pub points: usize,
    hoop: u8,
    outside: [bool; 3],
}

struct State {
    cfg: SimConfig,
    plugged_in: bool,
    logged_in: bool,
    replies: Vec<Vec<u8>>,
    /// What a control transfer said comes next: a login, or a packet and
    /// whether it's the last.
    expects: Option<Expects>,
    incoming: Option<Vec<u8>>,
    parts: Vec<Seen>,
    part: usize,
    point: f64,
    doing: Doing,
    notice: u8,
    fault: u8,
    /// Answers "not ready" to this many more starts of a design.
    busy: u32,
    since: Instant,
    last: Instant,
}

#[derive(Clone, Copy)]
enum Expects {
    Login,
    Packet { last: bool },
}

/// A simulated machine. Clones share it: hand one to the session as its
/// link and keep one to poke at.
#[derive(Clone)]
pub struct Sim(Arc<Mutex<State>>);

impl Sim {
    pub fn new(cfg: SimConfig) -> Sim {
        let now = Instant::now();
        Sim(Arc::new(Mutex::new(State {
            cfg,
            plugged_in: true,
            logged_in: false,
            replies: Vec::new(),
            expects: None,
            incoming: None,
            parts: Vec::new(),
            part: 0,
            point: 1.0,
            doing: Doing::Nothing,
            notice: 0,
            fault: 0,
            busy: 0,
            since: now,
            last: now,
        })))
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.tick();
        f(&mut s)
    }

    /// The Start/Stop button on the machine.
    pub fn press_start(&self) {
        self.with(State::start);
    }

    /// It stops and shows `code`, as for a thread that broke (6).
    pub fn stop_for(&self, code: u8) {
        self.with(|s| {
            s.notice = code;
            s.set(if s.doing == Doing::Sewing { Doing::Waiting } else { s.doing });
        });
    }

    pub fn break_down(&self, code: u8) {
        self.with(|s| s.fault = code);
    }

    /// Attach another hoop, or none.
    pub fn put_on(&self, hoop: Option<Hoop>) {
        self.with(|s| s.cfg.hoop = hoop);
    }

    /// The cable comes out (it sews on), or goes back in.
    pub fn plug_in(&self, on: bool) {
        self.with(|s| (s.plugged_in, s.logged_in) = (on, false));
    }

    pub fn busy_for(&self, times: u32) {
        self.with(|s| s.busy = times);
    }

    /// Sew up to the end of this part, all at once.
    pub fn finish_part(&self) {
        self.with(|s| {
            if s.doing == Doing::Sewing {
                s.sew(f64::INFINITY);
            }
        });
    }

    /// Sew `n` more stitches and jumps, all at once.
    pub fn sew_on(&self, n: usize) {
        self.with(|s| {
            if s.doing == Doing::Sewing {
                s.sew(n as f64);
            }
        });
    }

    /// The design it has, as it understood it.
    pub fn design(&self) -> Vec<Seen> {
        self.with(|s| s.parts.clone())
    }
}

impl State {
    fn set(&mut self, doing: Doing) {
        self.doing = doing;
        self.since = Instant::now();
    }

    fn points(&self) -> usize {
        self.parts.get(self.part).map_or(0, |p| p.points)
    }

    fn start(&mut self) {
        match self.doing {
            Doing::Sewing => self.set(Doing::Waiting),
            Doing::Waiting => {
                let design = self.parts.get(self.part).map_or(0, |p| p.hoop);
                // (A design for a hoop is sewn in that or a larger one.)
                match self.cfg.hoop {
                    Some(h) if h.code() >= design && !self.parts.get(self.part).is_some_and(|p| p.outside[h as usize]) => {
                        self.notice = 0;
                        self.set(Doing::Sewing);
                    }
                    _ => self.notice = 12,
                }
            }
            _ => {}
        }
    }

    fn sew(&mut self, points: f64) {
        self.point += points;
        if self.point >= self.points() as f64 {
            if self.part + 1 < self.parts.len() {
                (self.part, self.point) = (self.part + 1, 1.0);
                self.set(Doing::Waiting);
            } else {
                self.point = self.points() as f64;
                self.set(Doing::Done);
            }
        }
    }

    fn tick(&mut self) {
        let dt = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        if self.doing == Doing::Sewing {
            self.sew(dt * self.cfg.points_per_s);
        } else if self.doing == Doing::Waiting
            && self.cfg.person_s.is_some_and(|s| self.since.elapsed().as_secs_f64() > s)
        {
            self.start();
        }
    }

    fn status(&self) -> u8 {
        let hoop = self.cfg.hoop.map_or(0, Hoop::code);
        let on = |b: bool, bit: u8| u8::from(b) << bit;
        let begun = self.part > 0 || self.point > 1.0;
        on(self.notice != 0 || self.fault != 0, 7)
            | on(self.doing == Doing::Sewing, 6)
            | on(self.incoming.is_some() || self.doing == Doing::Done || (self.doing == Doing::Waiting && !begun), 5)
            | if self.cfg.unit { 0x10 | hoop } else { 0 }
            | on(self.doing == Doing::Waiting && self.part > 0 && self.point <= 1.0, 3)
    }

    fn packet(&mut self, p: &[u8], last: bool) -> u8 {
        let Some(mut design) = self.incoming.take() else { return 0xfb };
        let whole = p.len() == 128 && p[0] == 0xb9 && matches!(p[125], 0xba | 0xbb) && (!last || p[125] == 0xba);
        let sum = p.iter().take(126).map(|&b| u32::from(b)).sum::<u32>() as u16;
        if !whole || p[126..] != sum.to_le_bytes() {
            self.incoming = Some(design);
            return 0xfa;
        }
        design.extend(&p[1..125]);
        if design.len() > 1 << 20 {
            return 0xf9;
        }
        if last {
            // (The real one takes anything here, and goes wrong later.)
            let Ok(parts) = understand(&design) else { return 0xf0 };
            self.parts = parts;
            (self.part, self.point) = (0, 1.0);
            self.set(Doing::Waiting);
        } else {
            self.incoming = Some(design);
        }
        0
    }
}

/// What the machine makes of a design.
fn understand(m: &[u8]) -> Result<Vec<Seen>> {
    let wide = |k: usize| -> Result<i32> {
        ensure!(k + 1 < m.len(), "short");
        let v = i32::from(m[k]) + 256 * i32::from(m[k + 1]);
        Ok(if v < 32768 { v } else { v - 65536 })
    };
    let near = |b: u8| if b > 64 { 64 - i32::from(b) } else { i32::from(b) };
    let mut parts = Vec::new();
    let mut k = 0;
    while k < m.len() {
        ensure!(wide(k)? == 15000, "not for this machine");
        let mut p = Seen { hoop: m[k + 2], points: 1, ..Default::default() };
        ensure!((1..=3).contains(&p.hoop), "no such hoop");
        let (mut x, mut y) = (wide(k + 6)? + ORIGIN.0, wide(k + 8)? + ORIGIN.1);
        k += 10;
        let mut stopped = true;
        loop {
            ensure!(k < m.len(), "no end");
            match m[k] {
                0xbf => break,
                0xbd => (stopped, k) = (false, k + 1),
                0xc0..=0xf7 => k += 1,
                0xbe | 0xff => {
                    (x, y) = (x + wide(k + 1)?, y + wide(k + 3)?);
                    (stopped, k) = (true, k + 5);
                    p.jumps += 1;
                    p.points += 1;
                }
                dx if dx < 0x80 => {
                    ensure!(!stopped && k + 1 < m.len(), "a stitch while stopped");
                    (x, y) = (x + near(dx), y + near(m[k + 1]));
                    k += 2;
                    p.holes.push((x, y));
                    p.points += 1;
                }
                _ => bail!("no such code"),
            }
            for (out, [l, b, r, t]) in p.outside.iter_mut().zip([[150, 400, 650, 900], [75, 200, 725, 1100], [0, 0, 800, 1300]]) {
                *out |= x < l || x > r || y < b || y > t;
            }
        }
        parts.push(p);
        // The rest of the packet means nothing.
        k = (k / 124 + 1) * 124;
    }
    Ok(parts)
}

impl Link for Sim {
    fn control(&mut self, request: u8, value: u16, index: u16) -> Result<u8> {
        self.with(|s| {
            ensure!(s.plugged_in, "the simulated machine is unplugged");
            let (op, len) = ((index >> 8) as u8, usize::from(index as u8));
            ensure!(request == u8::from(!matches!(op, 0x8e | 0x8f | 0xf0)), "a wrong request for 0x{op:02x}");
            let four = |v: usize| (v as u32).to_be_bytes();
            let mut say: Vec<u8> = match op {
                0x8e => HELLO.to_vec(),
                0xf0 => b"0001.09.02".to_vec(),
                0xf4 => b"HCLASS0020\0\0\0\0\0\0".to_vec(),
                0x80 => vec![s.status()],
                0x81 => vec![s.notice << 3],
                0x82 => vec![s.fault << 3],
                0x89 => vec![if s.doing == Doing::Done { ALL_SEWN } else { s.part as u8 + 1 }],
                0x8b => [four(s.point as usize), four(s.points())].concat(),
                0x86 => vec![if !s.cfg.unit {
                    0xff
                } else if !s.logged_in {
                    0xfc
                } else if s.busy > 0 {
                    s.busy -= 1;
                    0xfe
                } else {
                    s.incoming = Some(Vec::new());
                    s.parts.clear();
                    s.set(Doing::Nothing);
                    0
                }],
                0x8f => {
                    ensure!(value == 13, "a wrong login");
                    s.expects = Some(Expects::Login);
                    return Ok(0);
                }
                0x00 => {
                    ensure!(matches!(value, 0x0080 | 0x0180), "a wrong packet");
                    s.expects = Some(Expects::Packet { last: value == 0x0080 });
                    return Ok(0);
                }
                _ => bail!("a command that must never be sent: 0x{op:02x}"),
            };
            say.truncate(len);
            s.replies.push(say);
            Ok(0)
        })
    }

    fn read(&mut self) -> Result<Vec<u8>> {
        self.with(|s| {
            ensure!(s.plugged_in && !s.replies.is_empty(), "the simulated machine has nothing to say");
            Ok(s.replies.remove(0))
        })
    }

    fn write(&mut self, data: &[u8]) -> Result<()> {
        self.with(|s| {
            ensure!(s.plugged_in, "the simulated machine is unplugged");
            let code = match s.expects.take() {
                Some(Expects::Login) => {
                    s.logged_in = data == HELLO && data[SUM_OF_HELLO..] == [0xc3, 0x03];
                    if s.logged_in { 0 } else { 0xef }
                }
                Some(Expects::Packet { last }) => s.packet(data, last),
                None => bail!("data the machine didn't ask for"),
            };
            s.replies.push(vec![code]);
            Ok(())
        })
    }
}
