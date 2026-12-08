//! Reef: one thread wandering over the picture like coral, in a running
//! stitch. Where the photo is dark the line's loops lie close; where it's
//! light they open out. It never crosses itself, and it ends where it
//! began: one line, no trims. Far fewer stitches than Flash, and far
//! lighter on the cloth.
//!
//! How it's made: points are scattered over the picture, closer together
//! where it's darker; each is joined to some of its neighbours so that
//! they make a tree (no way round in a ring); and the line is the walk all
//! the way round that tree, a little off it, with its corners rounded.
//!
//! A photo object sews it anew whenever its frame or a setting changes
//! ([`Picture::reef`]), so it's made in a time that grows only as the
//! picture's points do, and a picture keeps its last lines for the plans
//! that change nothing of it.

use super::{Lines, MAX_STITCHES, Mask, Photo, Picture, Tone, photo_of, shade, with_svg};
use crate::geom::{P, cross};
use crate::trace::Image;
use anyhow::{Result, bail};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

/// How a photo is sewn as a Reef line. Lengths are millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct ReefOptions {
    /// Width of the sewn picture; its height follows the image's.
    pub width_mm: f64,
    /// How far apart the line's loops lie where the photo is darkest.
    pub loop_mm: f64,
    /// And where it's lightest.
    pub open_mm: f64,
    /// The longest stitch (they're shorter where the loops are close).
    pub stitch_mm: f64,
    /// −100 (flat) to 100 (stark).
    pub contrast: f64,
    /// For dark cloth and a light thread: the thread is the photo's light.
    pub dark_fabric: bool,
    pub thread: [u8; 3],
    /// How wide the thread lies on the cloth.
    pub thread_mm: f64,
    /// Leave the background bare (see [`super::FlashOptions`]).
    pub remove_background: bool,
    pub background_tolerance: f64,
    /// How much what's darker or lighter than its surroundings is made
    /// more so, 0 (as the photo) to 2: features stand out of their shading.
    pub detail: f64,
    /// Which of the many lines that would do: the same number, the same line.
    pub seed: u64,
    /// How the points are joined: 0 into short twigs (coral), 1 into long
    /// winding passages (a maze), or between.
    pub winding: f64,
}

impl Default for ReefOptions {
    fn default() -> Self {
        ReefOptions {
            width_mm: 100.0,
            loop_mm: 0.8,
            open_mm: 10.0,
            stitch_mm: 2.0,
            contrast: 0.0,
            dark_fabric: false,
            thread: [0x1d, 0x22, 0x38],
            thread_mm: 0.35,
            remove_background: false,
            background_tolerance: 0.3,
            detail: 1.0,
            seed: 1,
            winding: 0.0,
        }
    }
}

impl ReefOptions {
    /// How a photo object is sewn as Reef, by its settings (see
    /// [`crate::params::Kind::Photo`]): what isn't said is as a photo
    /// first comes in. `s=` is how far apart its loops are. Its size is
    /// its frame's, and its thread its own.
    pub fn of(p: &crate::params::Params) -> ReefOptions {
        let d = ReefOptions::default();
        ReefOptions {
            loop_mm: p.spacing.unwrap_or(d.loop_mm).clamp(*LOOP_MM.start(), *LOOP_MM.end()),
            contrast: p.contrast.unwrap_or(d.contrast),
            dark_fabric: p.dark.unwrap_or(d.dark_fabric),
            remove_background: p.no_background.unwrap_or(d.remove_background),
            background_tolerance: p.tolerance.unwrap_or(d.background_tolerance),
            detail: p.detail.unwrap_or(d.detail).clamp(0.0, 2.0),
            winding: p.line.unwrap_or_default().winding(),
            ..d
        }
    }

    /// The settings that say this of a photo object: the other way of
    /// [`ReefOptions::of`].
    pub fn params(&self) -> crate::params::Params {
        crate::params::Params {
            kind: Some(crate::params::Kind::Photo),
            photo_style: Some(super::Style::Reef),
            spacing: Some(self.loop_mm),
            contrast: Some(self.contrast),
            dark: Some(self.dark_fabric),
            no_background: Some(self.remove_background),
            tolerance: self.remove_background.then_some(self.background_tolerance),
            detail: Some(self.detail),
            line: Some(Line::of(self.winding)),
            ..Default::default()
        }
    }
}

/// How Reef's line goes: `line=coral`, `line=maze` in an id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Line {
    /// Short twigs branching every way.
    #[default]
    Coral,
    /// Long winding passages.
    Maze,
}

impl Line {
    pub const ALL: [Line; 2] = [Line::Coral, Line::Maze];

    pub fn parse(s: &str) -> Option<Line> {
        match s {
            "coral" => Some(Line::Coral),
            "maze" => Some(Line::Maze),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Line::Coral => "coral",
            Line::Maze => "maze",
        }
    }

    /// How much of the line is long passages (see
    /// [`ReefOptions::winding`]): none of a coral's, most of a maze's.
    pub fn winding(self) -> f64 {
        match self {
            Line::Coral => 0.0,
            Line::Maze => 0.9,
        }
    }

    /// The line nearer to this much winding.
    pub fn of(winding: f64) -> Line {
        if winding >= Line::Maze.winding() / 2.0 { Line::Maze } else { Line::Coral }
    }
}

/// How close the loops may be asked to lie, and how far apart.
pub const LOOP_MM: std::ops::RangeInclusive<f64> = 0.6..=3.0;
pub const OPEN_MM: std::ops::RangeInclusive<f64> = 2.0..=20.0;
/// How far around a point its surroundings go, for [`ReefOptions::detail`].
const AROUND_MM: f64 = 5.0;
/// No stitch is shorter than this.
const SHORTEST_MM: f64 = 0.6;
/// A stitch is this much of the way from one loop to the next, so it can
/// go round the end of a passage.
const STITCH_OF_GAP: f64 = 0.75;
/// How far off its tree the line runs, as a share of how far apart the
/// tree's points are; and how far apart the line's loops then lie, on
/// the same measure (found by measuring: see the test).
const OFF: f64 = 0.3;
const GAP_OF_STEP: f64 = 0.74;
/// A piece of the subject with fewer points than this isn't sewn.
const FEWEST: usize = 6;
/// Two branches from one point are at a sharp angle when their
/// directions' dot product is more than this (55°).
const SHARP: f64 = 0.574;
/// Two points are joined only if they're no further apart than this
/// many of their steps, and no third point is within this much of its
/// step of the way between them.
const FARTHEST: f64 = 1.9;
const BESIDE: f64 = 0.72;
/// Where two branches are close, the line keeps this much of the way
/// between them to itself.
const ROOM: f64 = 0.4;
/// The fewest stitches a point of the tree comes to (the line goes down
/// one side of each branch and back up the other): a picture with more
/// than a third as many points as it may have stitches is refused before
/// they're joined.
const STITCHES_A_POINT: usize = 3;
/// How many of its last Reef lines a picture keeps.
const KEPT: usize = 2;

/// What a picture's Reef lines are kept by: the size they were sewn at
/// (see [`whole_microns`]) and every setting that shapes them.
pub(super) type Key = [u64; 11];

/// A size to the thousandth of a millimetre. The line is made for that
/// size and no finer: a frame's sides measure a hair off what they were
/// set to once it's been moved, turned or saved, and the least
/// difference in the picture's tones is another line altogether. So a
/// photo that hasn't changed is the same line, whenever it's sewn.
fn whole_microns(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}

fn key(size_mm: (f64, f64), o: &ReefOptions) -> Key {
    [
        size_mm.0.to_bits(),
        size_mm.1.to_bits(),
        o.loop_mm.to_bits(),
        o.open_mm.to_bits(),
        o.stitch_mm.to_bits(),
        o.contrast.to_bits(),
        u64::from(o.dark_fabric),
        if o.remove_background { o.background_tolerance.to_bits() } else { u64::MAX },
        o.detail.to_bits(),
        o.seed,
        o.winding.to_bits(),
    ]
}

/// A small deterministic random source (xorshift).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// 0 up to 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The picture as the line needs it: how far apart its loops lie at each
/// point, and where it may go.
struct Field<'a> {
    tone: &'a Tone,
    /// Which of the picture is sewn (of a point, mm from its top left):
    /// all of it, when nothing's said.
    keep: Option<&'a dyn Fn(f64, f64) -> bool>,
    o: &'a ReefOptions,
    close: f64,
    open: f64,
}

impl<'a> Field<'a> {
    fn new(tone: &'a Tone, keep: Option<&'a dyn Fn(f64, f64) -> bool>, o: &'a ReefOptions) -> Field<'a> {
        let close = o.loop_mm.clamp(*LOOP_MM.start(), *LOOP_MM.end());
        let open = o.open_mm.clamp(*OPEN_MM.start(), *OPEN_MM.end()).max(close);
        Field { tone, keep, o, close, open }
    }

    /// How far apart the loops lie at a point: the thread hides as much
    /// of the cloth as the photo is dark there, between the least (loops
    /// far apart) and the most (close) it can.
    fn gap(&self, x: f64, y: f64) -> f64 {
        let c = shade(self.tone.at(x, y), self.o.contrast, self.o.dark_fabric, 1.0);
        let (most, least) = (1.0 / self.close, 1.0 / self.open);
        1.0 / (least + (most - least) * c)
    }

    /// How far apart the tree's points are there.
    fn step(&self, x: f64, y: f64) -> f64 {
        self.gap(x, y) / GAP_OF_STEP
    }

    /// How far from its neighbours a point of the tree there would be,
    /// if one may be there: in the picture and on what's sewn of it, far
    /// enough in for the line round it (which then stays inside a
    /// subject's edge, or a frame's outline, as it does the picture's).
    fn room(&self, x: f64, y: f64) -> Option<f64> {
        /// Eight ways from a point, for looking round it.
        const ROUND: [(f64, f64); 8] =
            [(1.0, 0.0), (0.7, 0.7), (0.0, 1.0), (-0.7, 0.7), (-1.0, 0.0), (-0.7, -0.7), (0.0, -1.0), (0.7, -0.7)];
        let step = self.step(x, y);
        let m = step * OFF * 1.2;
        (x >= m
            && y >= m
            && x <= self.tone.width_mm - m
            && y <= self.tone.height_mm - m
            && self.keep.is_none_or(|k| k(x, y) && ROUND.iter().all(|&(dx, dy)| k(x + dx * m, y + dy * m))))
        .then_some(step)
    }
}

/// A point of the tree: where, and how far from its neighbours.
#[derive(Clone, Copy)]
struct Node {
    p: P,
    step: f64,
}

/// Points over the picture, each as far from the next as the picture
/// asks there (Bridson's scattering, with the distance changing). No
/// more than `most_points` of them: `None`, for a picture that asks more.
fn scatter(f: &Field, rng: &mut Rng, most_points: usize) -> Option<Vec<Node>> {
    const NONE: u32 = u32::MAX;
    let (w, h) = (f.tone.width_mm, f.tone.height_mm);
    let least = f.close / GAP_OF_STEP;
    let most = f.open / GAP_OF_STEP;
    let cell = least;
    let (cols, rows) = ((w / cell).ceil() as usize + 1, (h / cell).ceil() as usize + 1);
    // (A coarser grid, for how far apart the points near a place are.)
    let wide = most / 2.0;
    let (wcols, wrows) = ((w / wide).ceil() as usize + 1, (h / wide).ceil() as usize + 1);
    /// The points so far, and which are in each cell of a grid over the
    /// picture: a cell's last, and for each point the one before it there.
    /// And the widest step of the points in each cell of the coarser grid.
    struct Placed {
        nodes: Vec<Node>,
        last: Vec<u32>,
        before: Vec<u32>,
        widest: Vec<f64>,
    }
    let mut at = Placed {
        nodes: Vec::new(),
        last: vec![NONE; cols * rows],
        before: Vec::new(),
        widest: vec![0.0; wcols * wrows],
    };
    let mut active: Vec<u32> = Vec::new();
    let free = |at: &Placed, p: P, step: f64| -> bool {
        // A point too near is within half its step and this one's: no
        // step is wider than `most`, and none near here wider than the
        // widest the coarser grid has around (far less, where the
        // picture's dark: fewer cells to look in).
        let reach = (step + most) / 2.0;
        let (c0, c1) = (((p.x - reach) / wide).floor().max(0.0) as usize, (((p.x + reach) / wide) as usize).min(wcols - 1));
        let (r0, r1) = (((p.y - reach) / wide).floor().max(0.0) as usize, (((p.y + reach) / wide) as usize).min(wrows - 1));
        let mut widest = 0f64;
        for r in r0..=r1 {
            for &s in &at.widest[r * wcols + c0..=r * wcols + c1] {
                widest = widest.max(s);
            }
        }
        let reach = (step + widest) / 2.0;
        let (c0, c1) = (((p.x - reach) / cell).floor().max(0.0) as usize, (((p.x + reach) / cell) as usize).min(cols - 1));
        let (r0, r1) = (((p.y - reach) / cell).floor().max(0.0) as usize, (((p.y + reach) / cell) as usize).min(rows - 1));
        for r in r0..=r1 {
            for &first in &at.last[r * cols + c0..=r * cols + c1] {
                let mut k = first;
                while k != NONE {
                    let q = at.nodes[k as usize];
                    if q.p.dist(p) < (step + q.step) / 2.0 {
                        return false;
                    }
                    k = at.before[k as usize];
                }
            }
        }
        true
    };
    let put = |at: &mut Placed, active: &mut Vec<u32>, p: P, step: f64| {
        let k = at.nodes.len() as u32;
        at.nodes.push(Node { p, step });
        let c = ((p.y / cell) as usize).min(rows - 1) * cols + ((p.x / cell) as usize).min(cols - 1);
        at.before.push(at.last[c]);
        at.last[c] = k;
        let c = ((p.y / wide) as usize).min(wrows - 1) * wcols + ((p.x / wide) as usize).min(wcols - 1);
        at.widest[c] = at.widest[c].max(step);
        active.push(k);
    };
    // Wherever nothing has reached yet, a new start.
    let mut scan = 0usize;
    loop {
        while let Some(&k) = active.last() {
            let from = at.nodes[k as usize];
            let mut grew = false;
            for _ in 0..18 {
                let (a, d) = (rng.unit() * TAU, from.step * (1.0 + 0.5 * rng.unit()));
                let p = from.p + P::new(a.cos(), a.sin()) * d;
                let Some(step) = f.room(p.x, p.y) else {
                    continue;
                };
                if free(&at, p, step) {
                    put(&mut at, &mut active, p, step);
                    grew = true;
                    break;
                }
            }
            if !grew {
                let gone = active.iter().rposition(|&a| a == k).unwrap();
                active.swap_remove(gone);
            }
            if at.nodes.len() > most_points {
                return None;
            }
        }
        let mut started = false;
        while scan < cols * rows {
            let p = P::new((scan % cols) as f64 * cell + cell / 2.0, (scan / cols) as f64 * cell + cell / 2.0);
            scan += 1;
            if let Some(step) = f.room(p.x, p.y)
                && free(&at, p, step)
            {
                put(&mut at, &mut active, p, step);
                started = true;
                break;
            }
        }
        if !started {
            return Some(at.nodes);
        }
    }
}

/// The triangles between `pts` that have no other point inside the
/// circle through their corners (Delaunay's, by Bowyer and Watson's way,
/// as [`crate::stitch::cat`] finds a shape's). Each point's are looked
/// for from the last point's, not among them all: the points come one
/// near the last (see [`scatter`]), so a big picture's take no longer
/// each than a small one's.
fn triangles(pts: &[P]) -> Vec<[usize; 3]> {
    const NONE: u32 = u32::MAX;
    /// Its corners (anticlockwise as [`cross`] has it), the triangle
    /// across each side (from that corner to the next), and the circle
    /// through its corners.
    struct Tri {
        v: [u32; 3],
        next: [u32; 3],
        c: P,
        r2: f64,
        live: bool,
    }
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let (mut lo, mut hi) = (pts[0], pts[0]);
    for p in pts {
        lo = P::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = P::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    // (A triangle round them all, to start from.)
    let span = (hi.x - lo.x).max(hi.y - lo.y).max(1.0) * 20.0;
    let mid = lo.lerp(hi, 0.5);
    let mut all: Vec<P> = pts.to_vec();
    all.push(P::new(mid.x - span, mid.y - span));
    all.push(P::new(mid.x + span, mid.y - span));
    all.push(P::new(mid.x, mid.y + span));
    let make = |v: [u32; 3], next: [u32; 3]| -> Tri {
        let (a, b, c) = (all[v[0] as usize], all[v[1] as usize], all[v[2] as usize]);
        let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
        if d.abs() < 1e-12 {
            return Tri { v, next, c: a, r2: f64::INFINITY, live: true };
        }
        let (a2, b2, c2) = (a.dot(a), b.dot(b), c.dot(c));
        let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
        let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
        let u = P::new(ux, uy);
        Tri { v, next, c: u, r2: u.dist(a).powi(2), live: true }
    };
    let holds = |t: &Tri, p: P| t.live && t.c.dist(p).powi(2) < t.r2 * (1.0 + 1e-9);
    let mut tris: Vec<Tri> = Vec::with_capacity(n * 2 + 1);
    tris.push(make([n as u32, n as u32 + 1, n as u32 + 2], [NONE; 3]));
    let mut last = 0u32;
    // (Which triangles are the new point's to replace, marked by its number.)
    let mut marked: Vec<u32> = vec![NONE; n * 2 + 1];
    let mut bad: Vec<u32> = Vec::new();
    let mut rim: Vec<(u32, u32, u32)> = Vec::new();
    let mut made: Vec<(u32, u32)> = Vec::new();
    let mut spare: Vec<u32> = Vec::new();
    for (i, &p) in pts.iter().enumerate() {
        // The triangle the point is in: from the last one made, across
        // whichever side the point is beyond.
        let mut at = last;
        let mut steps = 0usize;
        'walk: while steps <= tris.len() {
            let t = &tris[at as usize];
            for e in 0..3 {
                let (a, b) = (all[t.v[e] as usize], all[t.v[(e + 1) % 3] as usize]);
                if t.next[e] != NONE && cross(b - a, p - a) < 0.0 {
                    at = t.next[e];
                    steps += 1;
                    continue 'walk;
                }
            }
            break;
        }
        if !holds(&tris[at as usize], p) {
            // (Lost its way, where points are in a line: any that has it.)
            match tris.iter().position(|t| holds(t, p)) {
                Some(k) => at = k as u32,
                None => continue,
            }
        }
        // Every triangle whose circle the point is in, out from that one.
        let mark = i as u32;
        bad.clear();
        bad.push(at);
        marked[at as usize] = mark;
        let mut k = 0;
        while k < bad.len() {
            let next = tris[bad[k] as usize].next;
            k += 1;
            for u in next {
                if u != NONE && marked[u as usize] != mark && holds(&tris[u as usize], p) {
                    marked[u as usize] = mark;
                    bad.push(u);
                }
            }
        }
        // Their rim: each side with what's across it, outside them.
        rim.clear();
        for &t in &bad {
            let t = &tris[t as usize];
            for e in 0..3 {
                let u = t.next[e];
                if u == NONE || marked[u as usize] != mark {
                    rim.push((t.v[e], t.v[(e + 1) % 3], u));
                }
            }
        }
        spare.extend(bad.iter().copied());
        for &t in &bad {
            tris[t as usize].live = false;
        }
        // A new triangle from each side of the rim to the point.
        made.clear();
        for &(a, b, across) in &rim {
            let t = make([a, b, i as u32], [across, NONE, NONE]);
            let k = match spare.pop() {
                Some(k) => {
                    tris[k as usize] = t;
                    k
                }
                None => {
                    tris.push(t);
                    marked.push(NONE);
                    tris.len() as u32 - 1
                }
            };
            marked[k as usize] = NONE;
            if across != NONE {
                let other = &mut tris[across as usize];
                if let Some(e) = (0..3).find(|&e| other.v[e] == b && other.v[(e + 1) % 3] == a) {
                    other.next[e] = k;
                }
            }
            made.push((a, k));
            last = k;
        }
        // And each new one to the next round the rim.
        for j in 0..made.len() {
            let (_, t) = made[j];
            let b = tris[t as usize].v[1];
            if let Some(&(_, u)) = made.iter().find(|(a, _)| *a == b) {
                tris[t as usize].next[1] = u;
                tris[u as usize].next[2] = t;
            }
        }
    }
    tris.into_iter()
        .filter(|t| t.live && t.v.iter().all(|&v| (v as usize) < n))
        .map(|t| t.v.map(|v| v as usize))
        .collect()
}

/// Which points could be joined: neighbours (the sides of the triangles
/// between them) that aren't too far apart, and don't leave the subject.
fn links(f: &Field, nodes: &[Node]) -> Vec<(u32, u32)> {
    let pts: Vec<P> = nodes.iter().map(|n| n.p).collect();
    let mut out: Vec<(u32, u32)> = Vec::new();
    // (A side with the triangle's third point close beside it is no way
    // to go: the line round that point would be across it.)
    let mut barred: Vec<(u32, u32)> = Vec::new();
    for t in triangles(&pts) {
        for (a, b, c) in [(t[0], t[1], t[2]), (t[1], t[2], t[0]), (t[2], t[0], t[1])] {
            let side = (a.min(b) as u32, a.max(b) as u32);
            let (pa, pb, pc) = (pts[a], pts[b], pts[c]);
            let along = (pb - pa).norm();
            let reach = (pc - pa).dot(along);
            let beside = ((pc - pa).dot(along.perp())).abs();
            if reach > 0.0 && reach < pa.dist(pb) && beside < nodes[c].step * BESIDE {
                barred.push(side);
            } else {
                out.push(side);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    barred.sort_unstable();
    out.retain(|&(a, b)| {
        if barred.binary_search(&(a, b)).is_ok() {
            return false;
        }
        let (a, b) = (nodes[a as usize], nodes[b as usize]);
        if a.p.dist(b.p) > (a.step + b.step) * 0.5 * FARTHEST {
            return false;
        }
        f.keep.is_none_or(|k| {
            [0.25, 0.5, 0.75].iter().all(|&t| {
                let m = a.p.lerp(b.p, t);
                k(m.x, m.y)
            })
        })
    });
    out
}

fn find(up: &mut [u32], mut k: u32) -> u32 {
    while up[k as usize] != k {
        up[k as usize] = up[up[k as usize] as usize];
        k = up[k as usize];
    }
    k
}

/// Join the points into trees, one for each piece of the picture that
/// hangs together: each point's neighbours in the tree, in order round it.
fn trees(nodes: &[Node], links: &[(u32, u32)], winding: f64, rng: &mut Rng) -> Vec<Vec<u32>> {
    let n = nodes.len();
    let mut next: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(a, b) in links {
        next[a as usize].push(b);
        next[b as usize].push(a);
    }
    let mut tree: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut up: Vec<u32> = (0..n as u32).collect();
    // (Two branches from one point at a sharp angle leave the line no
    // room between them: not while there's another way to join up.)
    let sharp = |tree: &[Vec<u32>], a: u32, b: u32| -> bool {
        let d = (nodes[b as usize].p - nodes[a as usize].p).norm();
        tree[a as usize].iter().any(|&c| (nodes[c as usize].p - nodes[a as usize].p).norm().dot(d) > SHARP)
    };
    let join = |tree: &mut Vec<Vec<u32>>, up: &mut Vec<u32>, a: u32, b: u32, any: bool| -> bool {
        let (ra, rb) = (find(up, a), find(up, b));
        if ra == rb || !any && (sharp(tree, a, b) || sharp(tree, b, a)) {
            return false;
        }
        up[ra as usize] = rb;
        tree[a as usize].push(b);
        tree[b as usize].push(a);
        true
    };
    // Winding passages first: walks that go on as far as they can, each
    // from a point not yet in a tree, over a share of the points.
    let mut seen = vec![false; n];
    if winding > 0.0 {
        for start in 0..n {
            if seen[start] || rng.unit() >= winding {
                continue;
            }
            seen[start] = true;
            let mut here = start as u32;
            loop {
                let ways: Vec<u32> = next[here as usize].iter().copied().filter(|&k| !seen[k as usize]).collect();
                if ways.is_empty() || rng.unit() >= 0.6 + 0.4 * winding {
                    break;
                }
                let to = ways[(rng.unit() * ways.len() as f64) as usize % ways.len()];
                seen[to as usize] = true;
                join(&mut tree, &mut up, here, to, false);
                here = to;
            }
        }
    }
    // Then whatever joins what's left, in any order.
    let mut order: Vec<(u64, u32, u32)> = links.iter().map(|&(a, b)| (rng.next(), a, b)).collect();
    order.sort_unstable();
    for any in [false, true] {
        for &(_, a, b) in &order {
            join(&mut tree, &mut up, a, b, any);
        }
    }
    // Round each point, its neighbours by their bearing.
    for (k, list) in tree.iter_mut().enumerate() {
        let p = nodes[k].p;
        list.sort_by(|&a, &b| {
            let (a, b) = (nodes[a as usize].p - p, nodes[b as usize].p - p);
            a.y.atan2(a.x).total_cmp(&b.y.atan2(b.x))
        });
    }
    tree
}

/// The walk all the way round the tree `start` is in, a little off it:
/// a ring of corners.
fn round(nodes: &[Node], tree: &[Vec<u32>], start: u32) -> Vec<P> {
    let bearing = |at: u32, k: u32| {
        let d = nodes[k as usize].p - nodes[at as usize].p;
        d.y.atan2(d.x)
    };
    // How far the line may be from the branch `at`–`k`, on the side it
    // goes along it, for the branch next to it at `k` on that side (the
    // one before it round `k`, or the one after).
    let room = |at: u32, k: u32, after: bool| -> f64 {
        let list = &tree[k as usize];
        if list.len() < 2 {
            return f64::INFINITY;
        }
        let i = list.iter().position(|&n| n == at).unwrap();
        let other = list[if after { (i + 1) % list.len() } else { (i + list.len() - 1) % list.len() }];
        let turn = if after { bearing(k, other) - bearing(k, at) } else { bearing(k, at) - bearing(k, other) }.rem_euclid(TAU);
        if turn >= FRAC_PI_2 {
            return f64::INFINITY;
        }
        ROOM * nodes[at as usize].p.dist(nodes[k as usize].p) * turn.sin()
    };
    let mut out: Vec<P> = Vec::new();
    let (mut from, mut at) = (tree[start as usize][0], start);
    let first = (from, at);
    loop {
        let here = nodes[at as usize];
        let list = &tree[at as usize];
        let i = list.iter().position(|&k| k == from).unwrap();
        let to = list[(i + 1) % list.len()];
        let a = bearing(at, from);
        // Round from the way it came to the way it goes: all the way
        // round, at the end of a twig.
        let mut turn = (bearing(at, to) - a).rem_euclid(TAU);
        if to == from || turn < 1e-9 {
            turn = TAU;
        }
        let off = here.step * OFF;
        let (came, goes) = (off.min(room(at, from, false)), off.min(room(at, to, true)));
        if turn <= PI {
            // An inside corner: one point, where the two sides' lines meet
            // (not past twice as far, where the angle is sharp).
            let r = (came.min(goes) / (turn / 2.0).sin().max(1e-6)).min(off * 2.0);
            let b = a + turn / 2.0;
            out.push(here.p + P::new(b.cos(), b.sin()) * r);
        } else {
            // An outside corner, or a twig's end: round the point.
            let parts = ((turn - PI) / FRAC_PI_2).ceil().max(1.0) as usize;
            for j in 0..=parts {
                let b = a + FRAC_PI_2 + (turn - PI) * j as f64 / parts as f64;
                let r = if j == 0 { came } else if j == parts { goes } else { off };
                out.push(here.p + P::new(b.cos(), b.sin()) * r);
            }
        }
        (from, at) = (at, to);
        if (from, at) == first {
            return out;
        }
    }
}

/// A ring with its corners cut, twice over: rounded.
fn rounded(ring: &[P]) -> Vec<P> {
    let mut ring = ring.to_vec();
    for _ in 0..2 {
        let n = ring.len();
        let mut cut = Vec::with_capacity(n * 2);
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            cut.push(a.lerp(b, 0.25));
            cut.push(a.lerp(b, 0.75));
        }
        ring = cut;
    }
    ring
}

/// Needle points along a ring, from its first point round to it again:
/// stitches as long as the loops there allow, and no longer than asked.
fn sewn(f: &Field, ring: &[P]) -> Vec<(f64, f64)> {
    let longest = f.o.stitch_mm.clamp(SHORTEST_MM, 6.0);
    let mut out = vec![(ring[0].x, ring[0].y)];
    let mut last = ring[0];
    let n = ring.len();
    for i in 1..=n {
        let p = ring[i % n];
        let len = (f.gap(p.x, p.y) * STITCH_OF_GAP).clamp(SHORTEST_MM, longest);
        if last.dist(p) >= len {
            out.push((p.x, p.y));
            last = p;
        }
    }
    // Back to where it began: not by a stitch too short to sew, if the
    // one before can reach instead.
    let end = (ring[0].x, ring[0].y);
    if out.len() > 2 && last.dist(ring[0]) < SHORTEST_MM * 0.5 {
        let before = out[out.len() - 2];
        if (before.0 - end.0).hypot(before.1 - end.1) <= longest {
            out.pop();
        }
    }
    out.push(end);
    out
}

/// The Reef line over a picture: needle points in millimetres from its
/// top left, one line for each piece of it that hangs together (one, for
/// a whole picture; its subject's pieces, with a `mask`).
pub fn reef_lines(tone: &Tone, mask: Option<&Mask>, o: &ReefOptions) -> Vec<Vec<(f64, f64)>> {
    let keep = |x: f64, y: f64| mask.is_none_or(|m| m.at(x, y));
    let keep: Option<&dyn Fn(f64, f64) -> bool> = mask.is_some().then_some(&keep);
    lines_where(tone, keep, o, usize::MAX).expect("no limit to its stitches")
}

/// [`reef_lines`] of the picture wherever `keep` says (of a point, mm
/// from its top left), and of no more than `max_stitches`: a picture that
/// would come to more is refused while its points are scattered, before
/// the work of joining them.
fn lines_where(
    tone: &Tone,
    keep: Option<&dyn Fn(f64, f64) -> bool>,
    o: &ReefOptions,
    max_stitches: usize,
) -> Result<Lines> {
    let too_many = || anyhow::anyhow!("that's over {max_stitches} stitches: sew it smaller, or with its loops further apart");
    let f = Field::new(tone, keep, o);
    let mut rng = Rng::new(o.seed);
    let Some(nodes) = scatter(&f, &mut rng, max_stitches / STITCHES_A_POINT) else {
        return Err(too_many());
    };
    if nodes.len() < FEWEST {
        return Ok(Vec::new());
    }
    let links = links(&f, &nodes);
    let tree = trees(&nodes, &links, o.winding.clamp(0.0, 1.0), &mut rng);
    // Each tree once, biggest first.
    let mut up: Vec<u32> = (0..nodes.len() as u32).collect();
    for (a, list) in tree.iter().enumerate() {
        for &b in list {
            let (ra, rb) = (find(&mut up, a as u32), find(&mut up, b));
            if ra != rb {
                up[ra as usize] = rb;
            }
        }
    }
    let mut pieces: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
    for k in 0..nodes.len() as u32 {
        pieces.entry(find(&mut up, k)).or_default().push(k);
    }
    let mut pieces: Vec<Vec<u32>> = pieces.into_values().filter(|p| p.len() >= FEWEST).collect();
    pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut lines = Vec::new();
    let mut count = 0usize;
    for piece in pieces {
        // From its top left, so it starts (and ends) at an edge.
        let start = *piece
            .iter()
            .min_by(|&&a, &&b| {
                let (a, b) = (nodes[a as usize].p, nodes[b as usize].p);
                (a.x + a.y).total_cmp(&(b.x + b.y))
            })
            .unwrap();
        let ring = rounded(&round(&nodes, &tree, start));
        // Finer than the shortest stitch, so a stitch ends where it should.
        let mut fine: Vec<P> = Vec::with_capacity(ring.len() * 2);
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let parts = (a.dist(b) / 0.15).ceil().max(1.0) as usize;
            for j in 0..parts {
                fine.push(a.lerp(b, j as f64 / parts as f64));
            }
        }
        let line = sewn(&f, &fine);
        count += line.len();
        if count > max_stitches {
            return Err(too_many());
        }
        lines.push(line);
    }
    Ok(lines)
}

impl Picture {
    /// The picture sewn `size_mm` (across, down, to the thousandth of a
    /// millimetre) as a Reef line: each line of sewing's needle points
    /// (mm from its top left). Only what's `inside` is sewn, where that's
    /// said. A whole picture's lines are kept, for the next plan that
    /// changes neither its size nor `o`.
    pub(super) fn reef(
        &self,
        size_mm: (f64, f64),
        o: &ReefOptions,
        inside: Option<&dyn Fn(f64, f64) -> bool>,
    ) -> Result<Arc<Lines>> {
        if !(size_mm.0.is_finite()
            && size_mm.1.is_finite()
            && size_mm.0.min(size_mm.1) >= 5.0
            && size_mm.0.max(size_mm.1) <= 1000.0)
        {
            bail!("a photo is sewn 5 to 1000 mm across");
        }
        let size_mm = (whole_microns(size_mm.0), whole_microns(size_mm.1));
        let key = key(size_mm, o);
        let kept = |lines: Option<Arc<Lines>>| -> Option<Arc<Lines>> {
            let mut all = self.reefs.lock().unwrap_or_else(|e| e.into_inner());
            let at = all.iter().position(|(k, _)| *k == key);
            let lines = match (at, lines) {
                (Some(i), _) => all.remove(i).1,
                (None, Some(lines)) => lines,
                (None, None) => return None,
            };
            if all.len() >= KEPT {
                all.remove(0);
            }
            all.push((key, lines.clone()));
            Some(lines)
        };
        if inside.is_none()
            && let Some(lines) = kept(None)
        {
            return Ok(lines);
        }
        let cell = (o.loop_mm.clamp(*LOOP_MM.start(), *LOOP_MM.end()) / 2.0).max(0.4);
        let toned = self.toned(size_mm, cell, o.remove_background.then_some(o.background_tolerance));
        let tone = toned.tone.emphasized(AROUND_MM, o.detail.clamp(0.0, 2.0));
        let keep = |x: f64, y: f64| toned.mask.as_ref().is_none_or(|m| m.at(x, y)) && inside.is_none_or(|f| f(x, y));
        let keep: Option<&dyn Fn(f64, f64) -> bool> = (toned.mask.is_some() || inside.is_some()).then_some(&keep);
        let lines = lines_where(&tone, keep, o, MAX_STITCHES)?;
        if lines.is_empty() {
            if toned.mask.is_some() {
                bail!("with its background gone there's nothing of the photo left to sew");
            }
            if inside.is_some() {
                bail!("there's too little inside its frame to sew");
            }
            bail!("the photo is too small to sew like this: sew it bigger, or with its loops closer");
        }
        let lines = Arc::new(lines);
        // (Made outside the lock, as a picture's tones are.)
        Ok(if inside.is_none() { kept(Some(lines.clone())).unwrap_or(lines) } else { lines })
    }
}

/// Sew `picture` as a Reef line with no SVG written: for the window's
/// preview, as [`super::flash_preview`] is.
pub fn reef_preview(picture: &Picture, o: &ReefOptions) -> Result<(Photo, Vec<Vec<P>>)> {
    if !(o.width_mm.is_finite() && (5.0..=1000.0).contains(&o.width_mm)) {
        bail!("a photo is sewn 5 to 1000 mm wide");
    }
    let size_mm = (o.width_mm, o.width_mm * picture.aspect());
    let lines = picture.reef(size_mm, o, None)?;
    Ok(photo_of(&lines, o.thread, 0, size_mm))
}

/// Sew a photo as a Reef line.
pub fn reef(img: &Image, o: &ReefOptions) -> Result<Photo> {
    Ok(with_svg(reef_preview(&Picture::of(img), o)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(dark: f32, w: f64) -> Tone {
        Tone::from_values(4, 4, vec![dark; 16], w)
    }

    fn length(line: &[(f64, f64)]) -> f64 {
        line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
    }

    /// The pairs of a line's stitches that cross one another.
    fn crossed(line: &[(f64, f64)]) -> Vec<(usize, usize)> {
        let cell = 4.0;
        let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (i, w) in line.windows(2).enumerate() {
            let (x0, x1) = (w[0].0.min(w[1].0), w[0].0.max(w[1].0));
            let (y0, y1) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
            for gx in (x0 / cell) as i64..=(x1 / cell) as i64 {
                for gy in (y0 / cell) as i64..=(y1 / cell) as i64 {
                    grid.entry((gx, gy)).or_default().push(i);
                }
            }
        }
        let side = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let mut found = std::collections::HashSet::new();
        for list in grid.values() {
            for (k, &i) in list.iter().enumerate() {
                for &j in &list[k + 1..] {
                    let (i, j) = (i.min(j), i.max(j));
                    if j - i < 2 || (i == 0 && j == line.len() - 2) {
                        continue;
                    }
                    let (a, b, c, d) = (line[i], line[i + 1], line[j], line[j + 1]);
                    if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
                        found.insert((i, j));
                    }
                }
            }
        }
        let mut found: Vec<(usize, usize)> = found.into_iter().collect();
        found.sort_unstable();
        found
    }

    fn ramp() -> Tone {
        // Light at the left to dark at the right, 90 × 60 mm.
        let (w, h) = (90, 60);
        Tone::from_values(w, h, (0..w * h).map(|k| (k % w) as f32 / (w - 1) as f32).collect(), 90.0)
    }

    /// How much thread lies between two x's, mm.
    fn thread(line: &[(f64, f64)], from: f64, to: f64) -> f64 {
        line.windows(2)
            .filter(|w| (from..to).contains(&((w[0].0 + w[1].0) / 2.0)))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    }

    #[test]
    fn the_loops_lie_as_far_apart_as_asked_closer_where_its_darker() {
        for (dark, lp, open, want) in [(1.0, 1.0, 5.0, 1.0), (1.0, 0.7, 5.0, 0.7), (1.0, 2.0, 5.0, 2.0), (0.0, 1.0, 5.0, 5.0), (0.0, 1.0, 3.0, 3.0)] {
            let o = ReefOptions { loop_mm: lp, open_mm: open, ..Default::default() };
            let lines = reef_lines(&flat(dark, 80.0), None, &o);
            assert_eq!(lines.len(), 1);
            // (The picture's area over the line's length: how far apart
            // it lies from itself.)
            let got = 80.0 * 80.0 / length(&lines[0]);
            assert!((got / want - 1.0).abs() < 0.12, "{got} for {want}");
        }
        // And in one picture: several times the thread where it's dark.
        let lines = reef_lines(&ramp(), None, &ReefOptions::default());
        let (light, dark) = (thread(&lines[0], 0.0, 30.0), thread(&lines[0], 60.0, 90.0));
        assert!(dark > light * 3.0, "{dark} against {light}");
        // On dark cloth it's the other way about.
        let lines = reef_lines(&ramp(), None, &ReefOptions { dark_fabric: true, ..Default::default() });
        let (light, dark) = (thread(&lines[0], 0.0, 30.0), thread(&lines[0], 60.0, 90.0));
        assert!(light > dark * 3.0, "{light} against {dark}");
    }

    #[test]
    fn its_one_line_that_never_crosses_itself_and_ends_where_it_began() {
        for seed in 1..=4 {
            for winding in [0.0, 0.8] {
                for tone in [ramp(), flat(1.0, 60.0), flat(0.3, 60.0)] {
                    let o = ReefOptions { seed, winding, ..Default::default() };
                    let lines = reef_lines(&tone, None, &o);
                    assert_eq!(lines.len(), 1, "one line, no trims");
                    let line = &lines[0];
                    assert_eq!(line.first(), line.last());
                    assert_eq!(crossed(line), vec![], "seed {seed}, winding {winding}");
                    // In the picture, and no stitch too long or too short.
                    assert!(line.iter().all(|&(x, y)| x > 0.0 && y > 0.0 && x < tone.width_mm && y < tone.height_mm));
                    let stitches: Vec<f64> = line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect();
                    let (short, long) = stitches.iter().fold((f64::MAX, 0f64), |(a, b), &l| (a.min(l), b.max(l)));
                    assert!(long <= o.stitch_mm + 0.2, "{long}");
                    assert!(short >= SHORTEST_MM * 0.45, "{short}");
                }
            }
        }
    }

    #[test]
    fn the_same_seed_is_the_same_line() {
        let o = ReefOptions::default();
        assert_eq!(reef_lines(&ramp(), None, &o), reef_lines(&ramp(), None, &o));
        assert_ne!(reef_lines(&ramp(), None, &o), reef_lines(&ramp(), None, &ReefOptions { seed: 2, ..o.clone() }));
    }

    #[test]
    fn with_the_background_gone_each_piece_of_the_subject_is_a_line_of_its_own() {
        // Two discs, well apart, in a picture 100 × 50 mm.
        let (w, h) = (200, 100);
        let disc = |x: f64, y: f64| (x - 25.0).hypot(y - 25.0) < 18.0 || (x - 75.0).hypot(y - 25.0) < 12.0;
        let keep: Vec<bool> = (0..w * h).map(|k| disc((k % w) as f64 / 2.0 + 0.25, (k / w) as f64 / 2.0 + 0.25)).collect();
        let mask = Mask::from_values(w, h, keep, 100.0);
        let tone = Tone::from_values(4, 2, vec![0.8; 8], 100.0);
        let lines = reef_lines(&tone, Some(&mask), &ReefOptions::default());
        assert_eq!(lines.len(), 2);
        // The bigger first, and nothing sewn outside them.
        assert!(lines[0].len() > lines[1].len());
        for (line, (cx, r)) in lines.iter().zip([(25.0, 18.0), (75.0, 12.0)]) {
            assert_eq!(crossed(line), vec![]);
            assert!(line.iter().all(|&(x, y)| (x - cx).hypot(y - 25.0) < r + 0.5), "outside its disc");
        }
        // With nothing of it kept, nothing.
        let none = Mask::from_values(2, 1, vec![false; 2], 100.0);
        assert!(reef_lines(&tone, Some(&none), &ReefOptions::default()).is_empty());
    }

    #[test]
    fn detail_makes_a_feature_stand_out_of_its_shading() {
        // A darker spot on a face that shades from light to dark.
        let (w, h) = (120, 80);
        let spot = |x: usize, y: usize| (x as f64 - 60.0).hypot(y as f64 - 40.0) < 4.0;
        let v: Vec<f32> = (0..w * h)
            .map(|k| {
                let (x, y) = (k % w, k / w);
                0.3 + 0.3 * x as f32 / w as f32 + if spot(x, y) { 0.15 } else { 0.0 }
            })
            .collect();
        let tone = Tone::from_values(w, h, v, 60.0);
        let more = tone.emphasized(AROUND_MM, 1.0);
        let stands = |t: &Tone| t.at(30.25, 20.25) - t.at(36.0, 20.25);
        assert!(stands(&more) > stands(&tone) * 1.7, "{} from {}", stands(&more), stands(&tone));
        // Its shading, away from the spot, is as it was; and none at all
        // is the picture as it was.
        assert!((more.at(10.0, 10.0) - tone.at(10.0, 10.0)).abs() < 0.03);
        assert_eq!(tone.emphasized(AROUND_MM, 0.0).at(30.25, 20.25), tone.at(30.25, 20.25));
    }

    #[test]
    fn the_triangles_between_points_have_no_other_point_in_their_circle() {
        // Points as a picture scatters them, and points in no order at all.
        let tone = ramp();
        let o = ReefOptions::default();
        let nodes = scatter(&Field::new(&tone, None, &o), &mut Rng::new(1), usize::MAX).unwrap();
        let scattered: Vec<P> = nodes.iter().map(|n| n.p).collect();
        let mut rng = Rng::new(9);
        let anyhow: Vec<P> = (0..1500).map(|_| P::new(rng.unit() * 100.0, rng.unit() * 60.0)).collect();
        for pts in [scattered, anyhow] {
            let tris = triangles(&pts);
            // (Every point is a corner of some, and they cover the points'
            // hull once: 2n − 2 − h of them, for h points on the hull.)
            let mut used = vec![false; pts.len()];
            for t in &tris {
                t.iter().for_each(|&v| used[v] = true);
            }
            assert!(used.iter().all(|&u| u));
            let mut sides: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
            for t in &tris {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    *sides.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
            let hull = sides.values().filter(|&&n| n == 1).count();
            assert!(sides.values().all(|&n| n <= 2));
            assert_eq!(tris.len(), 2 * pts.len() - 2 - hull);
            for t in &tris {
                let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
                let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
                let (a2, b2, c2) = (a.dot(a), b.dot(b), c.dot(c));
                let u = P::new(
                    (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
                    (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d,
                );
                let r = u.dist(a);
                assert!(pts.iter().all(|p| u.dist(*p) > r * (1.0 - 1e-7)), "a point inside {t:?}'s circle");
            }
        }
        // Too few to make one, or all in a line: none, and no harm.
        assert!(triangles(&[P::new(0.0, 0.0), P::new(1.0, 0.0)]).is_empty());
        let _ = triangles(&(0..50).map(|k| P::new(k as f64, 0.0)).collect::<Vec<_>>());
        let _ = triangles(&(0..400).map(|k| P::new((k % 20) as f64, (k / 20) as f64)).collect::<Vec<_>>());
    }

    /// A face of sorts, 240 × 180 pixels: a dark disc shading to light at
    /// its right, on a plain light ground.
    fn face() -> Image {
        let raster = vectorcraft_trace::Raster::from_fn(240, 180, |x, y| {
            let on = (f64::from(x) - 120.0).hypot(f64::from(y) - 90.0) < 70.0;
            let v = if on { 30 + (x / 3) as u8 } else { 245 };
            [v, v, v, 255]
        });
        Image::decode(&raster.encode_png()).unwrap()
    }

    #[test]
    fn a_picture_is_sewn_as_one_line_at_the_size_asked() {
        let o = ReefOptions { width_mm: 80.0, ..Default::default() };
        let photo = reef(&face(), &o).unwrap();
        assert_eq!((photo.width_mm, photo.height_mm, photo.trims), (80.0, 60.0, 0));
        assert!(photo.stitches > 1500, "{}", photo.stitches);
        assert!(photo.svg.contains("<path"));
        // The window's preview is the same stitches, with no SVG written.
        let pic = Picture::of(&face());
        let (preview, runs) = reef_preview(&pic, &o).unwrap();
        assert_eq!((preview.stitches, runs.len()), (photo.stitches, 1));
        assert!(preview.svg.is_empty());
        // Its subject alone, with the background gone: fewer, all on the disc.
        let bare = ReefOptions { remove_background: true, ..o.clone() };
        let (subject, runs) = reef_preview(&pic, &bare).unwrap();
        assert!(subject.stitches < photo.stitches, "{} of {}", subject.stitches, photo.stitches);
        // (To the mask's nearest cell, 0.4 mm.)
        assert!(runs.iter().flatten().all(|p| (p.x - 400.0).hypot(p.y - 300.0) < 233.4 + 5.0));
        // And only what's inside a frame's outline, where one's said.
        let left = |x: f64, _: f64| x < 40.0;
        let half = pic.reef((80.0, 60.0), &o, Some(&left)).unwrap();
        assert!(half.iter().flatten().all(|&(x, _)| x < 40.0));
        assert!(pic.reef((80.0, 60.0), &o, Some(&|_, _| false)).is_err());
        // Too small to sew, or no size at all.
        assert!(reef(&face(), &ReefOptions { width_mm: 3.0, ..Default::default() }).is_err());
        assert!(reef(&face(), &ReefOptions { width_mm: f64::NAN, ..Default::default() }).is_err());
    }

    #[test]
    fn a_picture_keeps_its_last_lines_for_a_plan_that_changes_nothing() {
        let pic = Picture::of(&face());
        let o = ReefOptions::default();
        let first = pic.reef((80.0, 60.0), &o, None).unwrap();
        // The same again, and a frame that's only been turned (its sides
        // measured a hair off): the lines it has, not made anew.
        assert!(Arc::ptr_eq(&first, &pic.reef((80.0, 60.0), &o, None).unwrap()));
        assert!(Arc::ptr_eq(&first, &pic.reef((80.000002, 59.9999998), &o, None).unwrap()));
        // (And made anew at a size a hair off, as when its design is
        // opened again, it's the same line: not another, as the least
        // difference in its tones would make it.)
        let opened = Picture::of(&face()).reef((80.000002, 59.9999998), &o, None).unwrap();
        assert_eq!(*opened, *first);
        // Another size, or another setting: other lines.
        let bigger = pic.reef((100.0, 75.0), &o, None).unwrap();
        assert!(bigger.iter().map(Vec::len).sum::<usize>() > first.iter().map(Vec::len).sum::<usize>());
        let maze = pic.reef((80.0, 60.0), &ReefOptions { winding: 1.0, ..o.clone() }, None).unwrap();
        assert_ne!(*maze, *first);
        // (The last two are kept: the first is made again, the same.)
        let again = pic.reef((80.0, 60.0), &o, None).unwrap();
        assert!(!Arc::ptr_eq(&first, &again));
        assert_eq!(*first, *again);
        // What a frame's outline leaves of it isn't kept as the whole is.
        let all = |_: f64, _: f64| true;
        let within = pic.reef((80.0, 60.0), &o, Some(&all)).unwrap();
        assert!(!Arc::ptr_eq(&again, &within));
        assert!(Arc::ptr_eq(&again, &pic.reef((80.0, 60.0), &o, None).unwrap()));
    }

    #[test]
    fn a_picture_that_would_be_too_many_stitches_is_refused() {
        let tone = flat(1.0, 200.0);
        let o = ReefOptions::default();
        let whole = lines_where(&tone, None, &o, usize::MAX).unwrap();
        let count: usize = whole.iter().map(Vec::len).sum();
        // (No fewer stitches than three a point: what it's refused by
        // before its points are joined.)
        let points = scatter(&Field::new(&tone, None, &o), &mut Rng::new(o.seed), usize::MAX).unwrap().len();
        assert!(count >= points * STITCHES_A_POINT, "{count} stitches, {points} points");
        assert!(lines_where(&tone, None, &o, count).is_ok());
        for most in [count - 1, count / 2, 100] {
            let why = lines_where(&tone, None, &o, most).unwrap_err().to_string();
            assert!(why.contains("loops further apart"), "{why}");
        }
    }

    /// A design with the face as a photo, 80 by 60 mm in the middle of
    /// the hoop, sewn as `o` says.
    fn design(o: &ReefOptions) -> crate::document::Document {
        use base64::Engine;
        let face = face();
        let (width, height) = face.size();
        let png = vectorcraft_trace::Raster { width, height, rgba: face.rgba().to_vec() }.encode_png();
        let uri = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png));
        let mut d = crate::document::Document::empty();
        d.add_photo(uri.into(), (80., 60.), (0., 0.), &o.params(), [0x1d, 0x22, 0x38]).unwrap();
        d
    }

    /// The lines a design's photo is sewn in.
    fn planned(d: &crate::document::Document) -> Vec<Vec<P>> {
        let plan = d.plan();
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        plan.shape_stitches(0)
    }

    fn count(lines: &[Vec<P>]) -> usize {
        lines.iter().map(Vec::len).sum()
    }

    #[test]
    fn a_photo_object_is_sewn_as_a_reef_line_when_thats_its_style() {
        use crate::geom::{rotate_about, scale_about};
        use crate::params::Kind;
        let o = ReefOptions { width_mm: 80.0, ..Default::default() };
        let d = design(&o);
        assert_eq!((d.shapes[0].params.kind, super::super::Style::of(&d.shapes[0].params)), (Some(Kind::Photo), super::super::Style::Reef));
        // The line Reef makes of the picture 80 mm wide, put where the
        // frame is: one line, no trims.
        let (_, runs) = reef_preview(&Picture::of(&face()), &o).unwrap();
        let was = planned(&d);
        assert_eq!(was.len(), 1);
        // (As planned it has its tie stitches too, and none too short.)
        let at: std::collections::HashSet<(i64, i64)> = was[0].iter().map(|p| (p.x as i64, p.y as i64)).collect();
        let there = runs[0].iter().filter(|p| at.contains(&(p.x as i64 - 400, p.y as i64 - 300))).count();
        assert!(there * 100 > runs[0].len() * 95, "{there} of {}", runs[0].len());
        assert!(count(&was).abs_diff(runs[0].len()) * 20 < runs[0].len(), "{} for {}", count(&was), runs[0].len());
        // As rows it's another thing altogether: Flash's, and far more stitches.
        let mut rows = design(&o);
        rows.shapes[0].params.photo_style = None;
        rows.shapes[0].params.spacing = None;
        rows.sync().unwrap();
        assert!(count(&planned(&rows)) * 2 > count(&was) * 3, "{} for {}", count(&planned(&rows)), count(&was));

        // Twice the size: sewn anew, its loops as far apart as they were
        // (scaled, they'd be as many stitches, twice as far apart).
        let middle = P::new(0., 0.);
        let mut big = design(&o);
        big.transform(&[0], scale_about(middle, 2.0, 2.0)).unwrap();
        let bigger = planned(&big);
        assert_eq!(bigger.len(), 1);
        assert!((3.4..4.6).contains(&(count(&bigger) as f64 / count(&was) as f64)), "{} from {}", count(&bigger), count(&was));
        // Turned: the same line, turned with its frame.
        let mut turned = design(&o);
        turned.transform(&[0], rotate_about(middle, 90.)).unwrap();
        let quarter = planned(&turned);
        assert!(count(&quarter).abs_diff(count(&was)) * 100 < count(&was), "{} from {}", count(&quarter), count(&was));
        let b = quarter[0].iter().fold(crate::geom::Bounds::empty(), |mut b, &p| {
            b.add(p);
            b
        });
        assert!(b.width() <= 600.0 && b.height() <= 800.0 && b.height() > 700.0, "{b:?}");

        // Its settings: loops further apart are fewer stitches; a maze, or
        // no detail, another line; on dark cloth the thread is its light
        // (the ground round the face, not the face).
        let with = |set: &dyn Fn(&mut crate::params::Params)| {
            let mut d = design(&o);
            set(&mut d.shapes[0].params);
            d.sync().unwrap();
            planned(&d)
        };
        let open = with(&|p| p.spacing = Some(1.6));
        assert!(count(&open) * 3 < count(&was) * 2, "{} from {}", count(&open), count(&was));
        assert!(with(&|p| p.line = Some(Line::Maze)) != was);
        assert!(with(&|p| p.detail = Some(0.0)) != was);
        let on_face = |lines: &[Vec<P>]| lines.iter().flatten().filter(|p| p.x.hypot(p.y) < 230.0).count() as f64 / count(lines) as f64;
        let light = with(&|p| p.dark = Some(true));
        assert!(on_face(&was) > 0.6 && on_face(&light) < 0.4, "{} and {}", on_face(&was), on_face(&light));
        // With its background gone, the face alone.
        let bare = with(&|p| p.no_background = Some(true));
        assert!(bare.iter().flatten().all(|p| p.x.hypot(p.y) < 240.0));

        // Saved and opened again it's the same photo, sewn the same.
        let again = crate::document::Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(again.shapes[0].params.photo_style, Some(super::super::Style::Reef));
        assert_eq!(again.shapes[0].params.line, Some(Line::Coral));
        assert!(planned(&again) == was, "sewn otherwise");
        // And made manual stitches, it's that line's needle points.
        let mut manual = design(&o);
        let k = manual.photo_to_manual(0).unwrap();
        assert_eq!(manual.shapes[k].params.kind, Some(Kind::Manual));
        assert!(manual.shapes[k].photo.is_none());
        assert_eq!(count(&planned(&manual)), count(&was));
    }

    #[test]
    fn a_reef_photos_frame_thats_another_shape_sews_what_of_the_picture_is_inside_it() {
        use crate::svg::Geometry;
        // Its frame made a disc 20 mm across the middle of the picture.
        let o = ReefOptions::default();
        let mut d = design(&o);
        let Geometry::Fill { rings, .. } = &mut d.shapes[0].geometry else { panic!() };
        *rings = vec![(0..48).map(|k| P::new(200.0 * (k as f64 / 48.0 * TAU).cos(), 200.0 * (k as f64 / 48.0 * TAU).sin())).collect()];
        let lines = planned(&d);
        assert_eq!(lines.len(), 1);
        assert!(count(&lines) > 300, "{}", count(&lines));
        assert!(lines.iter().flatten().all(|p| p.x.hypot(p.y) <= 200.0), "outside its outline");
        // (The picture is over the outline's box at its own proportions,
        // so the middle of the disc is the middle of the face: dark.)
        let whole = count(&planned(&design(&o)));
        assert!(count(&lines) * 4 > whole / 2, "{} of {whole}", count(&lines));
    }
}
