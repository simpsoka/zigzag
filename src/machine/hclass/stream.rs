//! The stitches as the H|Class takes them: one part for each color, each
//! starting on a packet of its own.
//!
//! A part is ten bytes (a number that says which machine it's for, the
//! hoop, the tension, whether it sews or only moves, where it starts), then
//! its moves: a stitch is two bytes, a jump five. Between them are codes to
//! set the speed, to stop and go on, and to end.
//!
//! [`encode`] reads back what it wrote with [`decode`], which shares
//! nothing with the writer, and hands over only what the machine would sew
//! as it was meant.

use super::{At, DEFAULT_RPM, Hoop, LONGEST_MM, MAX_BYTES, MAX_PARTS, PART_STITCHES, STEP};
use crate::design::{Block, Design, Run};
use crate::formats::{ExportOptions, Op, StreamOptions, commands};
use crate::geom::P;
use anyhow::{Result, bail, ensure};

/// What a packet carries.
pub const PAYLOAD: usize = 124;

/// Says a design is for this machine. (10000 to 10999 and 40000 to 40999
/// are an older one's, whose parts start differently.)
const FOR_600E: u16 = 15000;
/// Usual tension: the machine works out its own from it, and the buttons
/// on it still change it.
const TENSION: u8 = 30;
const SEWS: u8 = 0;
const MOVES: u8 = 2;

const GO: u8 = 0xbd;
const HALT: u8 = 0xbe;
const END: u8 = 0xbf;
const SPEED: u8 = 0xc0;
const SPEED_LAST: u8 = 0xf7;
const JUMP: u8 = 0xff;

/// Stitches a minute for each speed the codes name; the last is the one it
/// slows to before it stops.
pub const RPM: [u16; 8] = [250, 300, 350, 400, 500, 600, 600, 150];
const STOPPING: u8 = 7;
/// The longest stitch, in steps, sewn at each speed from 300 up. Longer
/// ones are sewn at 250.
const LONGEST_AT: [i64; 5] = [30, 25, 21, 16, 12];

/// Seconds a jump takes, about: it stops, moves and starts.
const JUMP_S: f64 = 1.5;

/// How to sew it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// In the middle of the hoop, rather than where it is in the design's.
    pub centered: bool,
    /// The fastest it may go, stitches a minute.
    pub max_rpm: u16,
    /// Longer stitches are sewn as several, mm.
    pub max_stitch_mm: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { centered: false, max_rpm: DEFAULT_RPM, max_stitch_mm: 5.6 }
    }
}

/// One color, as the machine counts it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub color: [u8; 3],
    /// For each place the machine counts (where it starts, then each stitch
    /// and jump), how many of the stitches of [`Job::design`] are sewn by then,
    /// this part's only.
    pub sewn: Vec<usize>,
    /// About how long it takes to sew.
    pub seconds: f64,
}

impl Part {
    pub fn stitches(&self) -> usize {
        self.sewn.last().copied().unwrap_or(0)
    }
}

/// A design ready to send.
#[derive(Clone, Debug)]
pub struct Job {
    pub bytes: Vec<u8>,
    /// Where in them each part starts.
    pub(super) starts: Vec<usize>,
    /// The smallest hoop it fits. The machine sews it in that or a larger.
    pub hoop: Hoop,
    pub parts: Vec<Part>,
    /// What the machine will sew, read back from the bytes: a block for
    /// each part, where it will be in the hoop.
    pub design: Design,
}

impl Job {
    pub fn stitches(&self) -> usize {
        self.parts.iter().map(Part::stitches).sum()
    }

    pub fn seconds(&self) -> f64 {
        self.parts.iter().map(|p| p.seconds).sum()
    }

    /// How many stitches are sewn when the machine is at `point` (from 1)
    /// of part `part` (from 0).
    pub fn sewn(&self, part: usize, point: usize) -> usize {
        let before: usize = self.parts.iter().take(part).map(Part::stitches).sum();
        before + self.parts.get(part).map_or(0, |p| {
            p.sewn.get(point.saturating_sub(1)).copied().unwrap_or_else(|| p.stitches())
        })
    }

    /// Only the way round the outside of it, without sewing: what the
    /// machine does with this in place of the design.
    pub fn outline(&self) -> Job {
        let b = self.design.bounds();
        let (min, max) = (step_of(b.min), step_of(b.max));
        // (The design's y points down, the machine's up.)
        let (a, c) = ((min.0, max.1), (max.0, min.1));
        let round = [a, (c.0, a.1), c, (a.0, c.1), a];
        let mut out = head(self.hoop, MOVES, a);
        for w in round.windows(2) {
            out.push(JUMP);
            push_wide(&mut out, sub(w[1], w[0]));
        }
        out.push(END);
        pad(&mut out);
        Job {
            bytes: out,
            starts: vec![0],
            hoop: self.hoop,
            parts: vec![Part { color: [0; 3], sewn: vec![0; round.len()], seconds: JUMP_S * 4.0 }],
            design: self.design.clone(),
        }
    }
}

/// Where a place in a design (0.1 mm, y down, from the hoop's center) is
/// for the machine.
fn step_of(p: P) -> At {
    let c = Hoop::CENTER;
    ((p.x / STEP).round() as i32 + c.0, (-p.y / STEP).round() as i32 + c.1)
}

/// [`step_of`]'s inverse.
fn place_of((x, y): At) -> P {
    let c = Hoop::CENTER;
    P::new(f64::from(x - c.0) * STEP, f64::from(c.1 - y) * STEP)
}

fn sub(a: At, b: At) -> At {
    (a.0 - b.0, a.1 - b.1)
}

/// `d` as the machine will sew it, packed to send.
pub fn encode(d: &Design, export: &ExportOptions, o: &Options) -> Result<Job> {
    ensure!((1.0..=LONGEST_MM).contains(&o.max_stitch_mm), "the longest stitch must be from 1 to {LONGEST_MM} mm");
    ensure!(o.max_rpm >= RPM[0], "the slowest it sews is {} stitches a minute", RPM[0]);
    let fastest = (0..6).rev().find(|&k| RPM[k as usize] <= o.max_rpm).unwrap_or(0);
    let colors = colors(d, export, o);
    ensure!(!colors.is_empty(), "there's nothing to sew");
    ensure!(colors.len() <= MAX_PARTS, "{} changes of thread: this machine takes {MAX_PARTS}", colors.len());
    let Some(hoop) = Hoop::ALL.into_iter().find(|h| colors.iter().flat_map(|c| &c.runs).flatten().all(|&p| h.holds(p))) else {
        bail!("the design goes outside the machine's largest hoop, 160 × 260 mm");
    };
    let (mut bytes, mut starts) = (Vec::new(), Vec::new());
    for c in &colors {
        starts.push(bytes.len());
        write_part(&mut bytes, c, hoop, fastest);
    }
    ensure!(bytes.len() <= MAX_BYTES, "the design is too big for the machine's memory");

    // Read it back: that, and nothing else, is what will be sewn.
    let read = decode(&bytes)?;
    ensure!(read.len() == colors.len(), "the packed design doesn't read back");
    let longest = (o.max_stitch_mm / 0.2).round() as i32 + 1;
    let (mut parts, mut design) = (Vec::new(), Design { name: d.name.clone(), ..Default::default() });
    for (r, c) in read.iter().zip(&colors) {
        ensure!(r.hoop == hoop.code() && r.sews && reads_as(r, c, longest), "the packed design doesn't read back");
        ensure!(std::iter::once(r.start).chain(r.moves.iter().map(|m| m.to)).all(|p| hoop.holds(p)), "the packed design goes outside the hoop");
        let (part, block) = as_sewn(r, c.color);
        parts.push(part);
        design.blocks.push(block);
    }
    Ok(Job { bytes, starts, hoop, parts, design })
}

/// One color's runs in the machine's steps. No run is empty, and no two
/// needle points in a row are the same.
struct Color {
    color: [u8; 3],
    runs: Vec<Vec<At>>,
}

/// The design's colors with their lock stitches, long stitches split, and
/// what's too long for one part in several.
fn colors(d: &Design, export: &ExportOptions, o: &Options) -> Vec<Color> {
    let limit = (o.max_stitch_mm * 10.0 / STEP).floor() * STEP;
    let center = if o.centered && !d.bounds().is_empty() { d.bounds().center() } else { P::default() };
    let mut blocks: Vec<Block> = Vec::new();
    for (bi, b) in d.blocks.iter().enumerate() {
        let mut part = Block { color: b.color, runs: Vec::new() };
        let mut count = 0;
        for (ri, r) in b.runs.iter().enumerate() {
            let pts: Vec<P> = r.pts.iter().filter(|p| p.x.is_finite() && p.y.is_finite()).map(|&p| p - center).collect();
            // The machine has no cut inside a color: each loose thread is
            // one to snip by hand, so it's tied off wherever it jumps.
            let mut run = Run { pts: Vec::new(), trim_before: r.trim_before || d.tie_before_jump(bi, ri) };
            for p in pts {
                let sewn = run.pts.last().map_or(1, |&q: &P| ((p - q).len() / limit).ceil().max(1.0) as usize);
                // (Room left for the locks at its ends.)
                if count + sewn > PART_STITCHES - 500 && count > 0 {
                    // It goes on from the hole it stopped in.
                    let again = run.pts.last().copied();
                    if !run.pts.is_empty() {
                        part.runs.push(std::mem::replace(&mut run, Run { pts: Vec::new(), trim_before: false }));
                    }
                    run.pts.extend(again);
                    blocks.push(std::mem::replace(&mut part, Block { color: b.color, runs: Vec::new() }));
                    count = 0;
                }
                run.pts.push(p);
                count += sewn;
            }
            if !run.pts.is_empty() {
                // (Its locks.)
                count += 2 * export.lock.count as usize;
                part.runs.push(run);
            }
        }
        if !part.runs.is_empty() {
            blocks.push(part);
        }
    }
    let colors: Vec<[u8; 3]> = blocks.iter().map(|b| b.color).collect();
    let tied = Design { name: d.name.clone(), blocks, ..Default::default() };
    let mut out: Vec<Color> = colors.into_iter().map(|color| Color { color, runs: Vec::new() }).collect();
    let (mut at, mut fresh) = (0, true);
    for c in commands(&tied, &StreamOptions::new(export, limit)) {
        match c.op {
            Op::Jump | Op::Trim => fresh = true,
            Op::ColorChange => (at, fresh) = (at + 1, true),
            Op::End => break,
            Op::Stitch => {
                let Some(color) = out.get_mut(at) else { break };
                let p = step_of(P::new(c.x, c.y));
                // (A cut with nowhere to go is no jump.)
                let here = color.runs.last().and_then(|r| r.last()) == Some(&p);
                match color.runs.last_mut() {
                    Some(run) if !fresh || here => {
                        if !here {
                            run.push(p);
                        }
                    }
                    _ => color.runs.push(vec![p]),
                }
                fresh = false;
            }
        }
    }
    out.retain(|c| !c.runs.is_empty());
    out
}

fn push_wide(out: &mut Vec<u8>, (x, y): At) {
    out.extend((x as i16).to_le_bytes());
    out.extend((y as i16).to_le_bytes());
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(PAYLOAD), 0);
}

fn head(hoop: Hoop, mode: u8, start: At) -> Vec<u8> {
    let mut out = FOR_600E.to_le_bytes().to_vec();
    out.extend([hoop.code(), TENSION, 0, mode]);
    push_wide(&mut out, start);
    out
}

/// A stitch's half: below zero is counted on from 0x40.
fn short(v: i32) -> u8 {
    if v < 0 { (0x40 - v) as u8 } else { v as u8 }
}

fn speed(from: u8, to: u8) -> u8 {
    SPEED | from << 3 | to
}

fn write_part(bytes: &mut Vec<u8>, c: &Color, hoop: Hoop, fastest: u8) {
    let mut at = c.runs[0][0];
    let mut out = head(hoop, SEWS, at);
    for (k, run) in c.runs.iter().enumerate() {
        if k > 0 {
            // Stop, move there, go on.
            out.push(HALT);
            push_wide(&mut out, sub(run[0], at));
            out.push(JUMP);
            push_wide(&mut out, (0, 0));
            at = run[0];
        }
        // The needle goes down where the run starts, then along it.
        let mut steps = vec![(0, 0)];
        steps.extend(run.windows(2).map(|w| sub(w[1], w[0])));
        let end = *run.last().unwrap_or(&at);
        // A code for the speed only ever follows a stitch that moves in y
        // (see `speeds`), the last one before a stop too: one that doesn't
        // ends a step off, and a run of one point gets a second.
        if steps.last().is_some_and(|s| s.1 == 0) {
            let off = if hoop.holds((end.0, end.1 - 1)) { -1 } else { 1 };
            match steps.last_mut() {
                Some(s) if s.0 != 0 => s.1 = off,
                _ => steps.push((0, off)),
            }
            at = (end.0, end.1 + off);
        } else {
            at = end;
        }
        let speeds = speeds(&steps, fastest);
        let mut now = speeds[0];
        out.extend([GO, speed(0, now)]);
        for (s, &to) in steps.iter().zip(&speeds) {
            if to != now {
                out.push(speed(now, to));
                now = to;
            }
            out.extend([short(s.0), short(s.1)]);
        }
        out.push(speed(now, STOPPING));
        out.extend([0; 4]);
    }
    out.push(END);
    pad(&mut out);
    bytes.extend(out);
}

/// How fast to sew each step: as its length allows, slowing two stitches
/// before a long one and speeding up two after it, and not for a few
/// stitches only. It changes only after a stitch that moves in y, as in
/// every design the maker's software sends.
fn speeds(steps: &[At], fastest: u8) -> Vec<u8> {
    const AHEAD: usize = 2;
    const WORTH_IT: usize = 8;
    let allowed: Vec<u8> = steps.iter().map(|&(x, y)| {
        let l2 = i64::from(x).pow(2) + i64::from(y).pow(2);
        (LONGEST_AT.iter().take_while(|&&l| l2 <= l * l).count() as u8).min(fastest)
    }).collect();
    let n = steps.len();
    let mut v: Vec<u8> = (0..n).map(|k| {
        allowed[k.saturating_sub(AHEAD)..(k + AHEAD + 1).min(n)].iter().copied().min().unwrap_or(0)
    }).collect();
    // Slow down sooner, where the code can't go.
    for k in (1..n).rev() {
        if v[k] < v[k - 1] && steps[k - 1].1 == 0 {
            v[k - 1] = v[k];
        }
    }
    // Speed up later, or not at all.
    for k in 1..n {
        if v[k] > v[k - 1] && (steps[k - 1].1 == 0 || v[k..].iter().take(WORTH_IT).take_while(|&&s| s > v[k - 1]).count() < WORTH_IT) {
            v[k] = v[k - 1];
        }
    }
    v
}

/// One stitch or jump, as read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub to: At,
    pub sews: bool,
    /// The speed it's sewn at, stitches a minute.
    pub rpm: u16,
}

/// One part, as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub hoop: u8,
    pub sews: bool,
    pub start: At,
    pub moves: Vec<Move>,
}

/// Read a stream as the machine does. Anything it wouldn't understand, or
/// might take for something else, is an error.
pub fn decode(bytes: &[u8]) -> Result<Vec<Read>> {
    let byte = |k: usize| bytes.get(k).copied().ok_or_else(|| anyhow::anyhow!("the design stops short"));
    let wide = |k: usize| Ok::<_, anyhow::Error>(i32::from(i16::from_le_bytes([byte(k)?, byte(k + 1)?])));
    let mut out = Vec::new();
    let mut k = 0;
    while k < bytes.len() {
        ensure!(k.is_multiple_of(PAYLOAD), "a part doesn't start on a packet");
        let id = u16::from_le_bytes([byte(k)?, byte(k + 1)?]);
        ensure!(!matches!(id, 10000..=10999 | 40000..=40999), "a part is for an older machine");
        let (hoop, mode) = (byte(k + 2)?, byte(k + 5)?);
        ensure!(Hoop::from_code(hoop).is_some() && matches!(mode, SEWS | MOVES), "a part has a wrong start");
        let start = (wide(k + 6)?, wide(k + 8)?);
        k += 10;
        let (mut at, mut rpm, mut moves, mut halted) = (start, RPM[0], Vec::new(), true);
        loop {
            let c = byte(k)?;
            match c {
                0..0x80 => {
                    let d = byte(k + 1)?;
                    ensure!(d < 0x80 && c != 0x40 && d != 0x40, "a stitch can't be read");
                    ensure!(!halted && mode == SEWS, "a stitch where the machine is stopped");
                    let long = |v: u8| if v > 0x40 { 0x40 - i32::from(v) } else { i32::from(v) };
                    at = (at.0 + long(c), at.1 + long(d));
                    moves.push(Move { to: at, sews: true, rpm });
                    k += 2;
                }
                GO => (halted, k) = (false, k + 1),
                HALT | JUMP => {
                    at = (at.0 + wide(k + 1)?, at.1 + wide(k + 3)?);
                    moves.push(Move { to: at, sews: false, rpm });
                    (halted, k) = (true, k + 5);
                }
                END => {
                    k += 1;
                    break;
                }
                SPEED..=SPEED_LAST => {
                    rpm = RPM[usize::from(c & 7)];
                    k += 1;
                }
                _ => bail!("a code the machine doesn't know: 0x{c:02x}"),
            }
        }
        while !k.is_multiple_of(PAYLOAD) {
            ensure!(byte(k)? == 0, "something after the end of a part");
            k += 1;
        }
        out.push(Read { hoop, sews: mode == SEWS, start, moves });
    }
    Ok(out)
}

/// The needle points of a part as runs, without the stitches that stay in
/// the hole they're in.
fn runs(r: &Read) -> Vec<Vec<At>> {
    let mut out: Vec<Vec<At>> = vec![Vec::new()];
    for m in &r.moves {
        match out.last_mut() {
            Some(run) if m.sews => {
                if run.last() != Some(&m.to) {
                    run.push(m.to);
                }
            }
            Some(run) if run.is_empty() => {}
            _ => out.push(Vec::new()),
        }
    }
    out.retain(|r| !r.is_empty());
    out
}

/// Whether `r` sews `c`: every needle point, in order, but that the end of
/// a run may be a step off. And no stitch is longer than `longest`.
fn reads_as(r: &Read, c: &Color, longest: i32) -> bool {
    let close = |a: At, b: At| a.0 == b.0 && (a.1 - b.1).abs() <= 1;
    let got = runs(r);
    got.len() == c.runs.len()
        && r.start == c.runs[0][0]
        && got.iter().zip(&c.runs).all(|(g, w)| {
            let n = w.len().min(g.len());
            (g.len() == w.len() || g.len() == w.len() + 1)
                && g[..n - 1] == w[..n - 1]
                && g[n - 1..].iter().all(|&p| close(p, w[w.len() - 1]))
                && g.windows(2).all(|s| {
                    let d = sub(s[1], s[0]);
                    d.0.abs() <= longest && d.1.abs() <= longest
                })
        })
}

/// A part read back, as the block it sews and as the machine counts it.
fn as_sewn(r: &Read, color: [u8; 3]) -> (Part, Block) {
    let mut block = Block { color, runs: Vec::new() };
    let (mut sewn, mut count, mut seconds) = (vec![0], 0, 0.0);
    let (mut moved, mut last) = (true, None);
    for m in &r.moves {
        if m.sews {
            seconds += 60.0 / f64::from(m.rpm);
            if moved || last != Some(m.to) {
                if std::mem::take(&mut moved) {
                    block.runs.push(Run { pts: Vec::new(), trim_before: true });
                }
                if let Some(run) = block.runs.last_mut() {
                    run.pts.push(place_of(m.to));
                }
                count += 1;
                last = Some(m.to);
            }
        } else if last != Some(m.to) {
            seconds += JUMP_S;
            (moved, last) = (true, Some(m.to));
        }
        sewn.push(count);
    }
    (Part { color, sewn, seconds }, block)
}
