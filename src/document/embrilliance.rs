//! Opening an Embrilliance working file (.be) as the objects in it: its
//! lettering as text in the same font, its drawn runs and satin columns as
//! runs and satins. What can't be made an object of comes in as its stitches,
//! as the whole file does where nothing can.
//!
//! Embrilliance takes the stitches hidden under later objects out of the
//! stitches it saves. The objects made here are whole again, and the
//! document's own overlap removal is what trims them.

use super::lettering::{Align, TextSpec};
use super::{Document, GROUP_NAME_ATTR, MIN_STITCH_MM, Placement, SETTINGS_ATTR, placed_group_id, xml_escape};
use crate::formats::bx::{self, BxFont, Glyph, SPACE, UNIT_MM};
use crate::formats::read::be::{self, Design, Object, Sewing};
use crate::formats::read::{StitchBlock, path_d};
use crate::geom::P;
use crate::params::{Kind, Params, fmt_num, underlay};
use anyhow::Result;
use std::fmt::Write;
use std::sync::Arc;

/// A result, or why something can't be an object, in plain words.
type Reason<T> = Result<T, String>;

/// Open a .be as objects. `None` where that says no more than its stitches do.
pub(super) fn open(bytes: &[u8], name: &str) -> Result<Option<Document>> {
    let Some(made) = Made::of(bytes)? else {
        return Ok(None);
    };
    let mut d = Document::from_svg(&made.svg(None), name, None)?;
    // (As any machine file is: what's in it as stitches is sewn as it came.)
    d.settings.min_stitch_mm = *MIN_STITCH_MM.start();
    d.hoop_to_fit = true;
    d.incomplete = made.incomplete;
    d.notes = made.notes;
    Ok(Some(d))
}

/// Place a .be's objects in `doc`, in a group named `name`. `None` as for
/// [`open`].
pub(super) fn place(doc: &mut Document, bytes: &[u8], name: &str, at: Placement) -> Result<Option<Vec<usize>>> {
    let Some(made) = Made::of(bytes)? else {
        return Ok(None);
    };
    let added = doc.add_svg(&made.svg(Some(name.trim())), at)?;
    doc.incomplete = made.incomplete;
    doc.notes = made.notes;
    Ok(Some(added))
}

// ---------------------------------------------------------------------
// What's made of a file.

/// Something to sew, in the file's order.
#[derive(Debug)]
enum Item {
    Text(Lettering),
    Shape(Shape),
    Stitches(Vec<StitchBlock>),
}

/// Lettering, and where its origin goes (mm, y down).
#[derive(Clone, Debug)]
struct Lettering {
    spec: TextSpec,
    at: P,
    thread: StitchBlock,
}

/// A drawn shape: its path (mm) and how it's sewn.
#[derive(Clone, Debug)]
struct Shape {
    name: String,
    d: String,
    params: Params,
    thread: StitchBlock,
}

#[derive(Debug, Default)]
struct Made {
    /// Each with the name of the group it's in, if it's in one.
    items: Vec<(Option<String>, Vec<Item>)>,
    notes: Vec<String>,
    incomplete: bool,
}

impl Made {
    /// `None` where the file is only stitches.
    fn of(bytes: &[u8]) -> Result<Option<Made>> {
        let file = be::document(bytes)?;
        let made = Made::from_designs(&file.designs);
        // (Lettering left as stitches is grouped and named, which the
        // plain stitches can't be.)
        let more = made
            .items
            .iter()
            .any(|(group, items)| group.is_some() || items.iter().any(|i| !matches!(i, Item::Stitches(_))));
        Ok(more.then(|| Made { incomplete: be::stitch_file(&file).incomplete, ..made }))
    }

    /// By what each design says it is, never by what else it holds: one
    /// that's `Expanded` can still have the text it was made from, which
    /// needn't be what's sewn any more.
    fn from_designs(designs: &[Design]) -> Made {
        let mut made = Made::default();
        for d in designs {
            match d.props.text("sTyp").as_str() {
                _ if d.objects.is_empty() => {}
                "MGM" => made.lettering(d),
                "Digitizer" => made.drawn(d),
                _ => made.stitches(None, &d.objects),
            }
        }
        made
    }

    fn stitches(&mut self, group: Option<String>, objects: &[Object]) {
        let mut sewing = Sewing::default();
        objects.iter().for_each(|o| sewing.add(o));
        let blocks = sewing.finish();
        if !blocks.is_empty() {
            self.items.push((group, vec![Item::Stitches(blocks)]));
        }
    }

    fn note(&mut self, note: String) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    fn lettering(&mut self, d: &Design) {
        let text = d.props.lines("text").split_whitespace().collect::<Vec<_>>().join(" ");
        let named = bx::plain_name(&d.props.text("font"));
        let font = installed(&named);
        let made = match &font {
            Some(font) => lettering(d, font),
            None => Err(format!("the font “{named}” isn't installed. Add it and open the file again to edit the text")),
        };
        match made {
            Ok(texts) => {
                let group = (texts.len() > 1).then(|| text.clone());
                self.items.push((group, texts.into_iter().map(Item::Text).collect()));
            }
            Err(why) => {
                self.note(format!("“{text}” is stitches, not text: {why}."));
                let state = if font.is_none() { ", not installed" } else { "" };
                self.stitches(Some(format!("“{text}” in {named}{state}")), &d.objects);
            }
        }
    }

    fn drawn(&mut self, d: &Design) {
        for o in &d.objects {
            let kind = o.props.text("GenType");
            // Only these two have been seen in a file and checked against
            // their stitches. Fills, satin borders, Embrilliance's own
            // appliqué and the rest stay the stitches they were saved as.
            let shape = match kind.to_ascii_lowercase().as_str() {
                "run" => run(o),
                "column" => column(o),
                _ => Err(format!("ZigZag can't read “{}” shapes yet", kind)),
            };
            match shape {
                Ok(s) => self.items.push((None, vec![Item::Shape(s)])),
                Err(why) => {
                    self.note(format!("A drawn shape is stitches: {why}."));
                    self.stitches(None, std::slice::from_ref(o));
                }
            }
        }
    }
}

/// An object's thread, as a block with nothing in it.
fn thread_of(o: &Object) -> StitchBlock {
    let (color, thread) = o.thread.clone().unwrap_or_default();
    StitchBlock { color, thread, given: o.thread.is_some(), ..Default::default() }
}

// ---------------------------------------------------------------------
// Drawn shapes.

/// The flags of an `outline`'s points.
const HANDLE: u32 = 64;
const SAMPLE: u32 = 256;
/// A knot sewing lands on. Alone, it's an end of a column's start cap.
const FIXED: u32 = 32;

type Cubic = [P; 4];

/// An `outline`: knots (with their flags) and the cubics between them. The
/// points are in-handle, knot, out-handle, samples of the curve, in-handle…:
/// the first and last handles belong to nothing, and the samples say nothing
/// the cubics don't.
fn outline(points: &[P], flags: &[u32]) -> Reason<(Vec<u32>, Vec<Cubic>)> {
    let mut knots = Vec::new();
    let mut cubics = Vec::new();
    let mut from: Option<P> = None;
    let mut handles: Vec<P> = Vec::new();
    for (&p, &flag) in points.iter().zip(flags) {
        if flag & SAMPLE != 0 {
            continue;
        }
        if flag & HANDLE != 0 {
            handles.push(p);
            continue;
        }
        if let Some(a) = from {
            let [h, k] = handles[..] else {
                return Err("its outline isn't one ZigZag knows".into());
            };
            cubics.push([a, h, k, p]);
        }
        knots.push(flag);
        from = Some(p);
        handles.clear();
    }
    if cubics.is_empty() {
        return Err("it has no outline".into());
    }
    Ok((knots, cubics))
}

fn outline_of(o: &Object) -> Reason<(Vec<u32>, Vec<Cubic>)> {
    let b = o.block("outline").ok_or("it hasn't one outline")?;
    outline(&b.points, &b.flags)
}

/// Points along each cubic, for measuring.
const STEPS: usize = 40;

/// The cubics as one line: [`STEPS`] points each, after the first.
fn flat(cubics: &[Cubic]) -> Vec<P> {
    let mut out: Vec<P> = cubics.first().map(|c| c[0]).into_iter().collect();
    for [a, b, c, d] in cubics {
        for k in 1..=STEPS {
            let t = k as f64 / STEPS as f64;
            let u = 1.0 - t;
            out.push(*a * (u * u * u) + *b * (3.0 * u * u * t) + *c * (3.0 * u * t * t) + *d * (t * t * t));
        }
    }
    out
}

/// How far along `line` each of its points is.
fn distances(line: &[P]) -> Vec<f64> {
    let mut s = 0.0;
    let mut out = vec![0.0];
    for w in line.windows(2) {
        s += w[0].dist(w[1]);
        out.push(s);
    }
    out
}

/// How far along `line` the point nearest `p` is, and how far off it is.
fn nearest(line: &[P], along: &[f64], p: P) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    for (k, w) in line.windows(2).enumerate() {
        let d = w[1] - w[0];
        let long = d.dot(d);
        let t = if long > 0.0 { ((p - w[0]).dot(d) / long).clamp(0.0, 1.0) } else { 0.0 };
        let off = w[0].lerp(w[1], t).dist(p);
        if off < best.1 {
            best = (along[k] + t * (along[k + 1] - along[k]), off);
        }
    }
    best
}

/// Cubics as path data (mm).
fn path_of(cubics: &[Cubic]) -> String {
    let n = |p: P| format!("{},{}", fmt_num(p.x / 10.0), fmt_num(p.y / 10.0));
    let mut d = format!("M{}", n(cubics[0][0]));
    for [_, b, c, e] in cubics {
        let _ = write!(d, " C{} {} {}", n(*b), n(*c), n(*e));
    }
    d
}

/// A shape's settings that aren't known, or that ZigZag has nothing like: it
/// can only be told as its stitches.
fn only(o: &Object, props: &[&str], usual: i32) -> Reason<()> {
    match props.iter().find(|p| o.props.int(p).is_some_and(|v| v != usual)) {
        Some(p) => Err(format!("ZigZag can't read its “{p}” setting")),
        None => Ok(()),
    }
}

/// A setting in 0.1 mm as mm, where it's been set.
fn mm(o: &Object, prop: &str) -> Option<f64> {
    o.props.float(prop).filter(|v| *v > 0.0).map(|v| v / 10.0)
}

fn shape(o: &Object, d: String, params: Params) -> Shape {
    let name = o.props.text("Tag");
    Shape { name, d, params, thread: thread_of(o) }
}

/// Ends this near (0.1 mm) are one point: the runs seen go round closed
/// shapes, 0.07 to 0.22 mm short of closing.
const CLOSES: f64 = 3.0;

fn run(o: &Object) -> Reason<Shape> {
    let repeats = match o.props.int("RunType") {
        None | Some(0) => None,
        Some(1) => Some(2),
        Some(t) => return Err(format!("ZigZag can't read runs of type {t}")),
    };
    let (_, cubics) = outline_of(o)?;
    let mut line = flat(&cubics);
    let mut d = path_of(&cubics);
    if line[0].dist(line[line.len() - 1]) <= CLOSES {
        d.push('Z');
        line.push(line[0]);
    }
    let along = distances(&line);
    let total = along[along.len() - 1];
    // Where sewing starts and stops, as a share of the outline. (All of it
    // is 0.9999: 1 is the start again.)
    let share = |p: P| (total > 0.0).then(|| (nearest(&line, &along, p).0 / total).min(0.9999));
    let closed = line.len() > cubics.len() * STEPS + 1;
    let ends = [line[0], line[line.len() - 1]];
    let (start, end) = match o.block("ss").map(|b| b.points.as_slice()) {
        // Embrilliance goes on round a closed line, over what it's sewn, to
        // an end elsewhere on it. ZigZag would cross the middle to get
        // there: it ends where it began instead.
        Some(&[a, b]) if closed => (share(a), if a.dist(b) <= CLOSES { share(b) } else { share(a) }),
        // (Nor can it start or end part way along an open one.)
        Some(&[a, b]) if [a, b].iter().all(|p| ends.iter().any(|e| e.dist(*p) <= CLOSES)) => (share(a), share(b)),
        _ => (None, None),
    };
    let params = Params { kind: Some(Kind::Run), len: mm(o, "StitchLength"), repeats, start, end, ..Default::default() };
    Ok(shape(o, d, params))
}

/// How far off the outline a rung's end can be (0.1 mm). (All seen are on it.)
const FOOT: f64 = 2.0;
/// A rung is run on this far (0.1 mm) past the rails, to be sure to cross them.
const PAST: f64 = 3.0;

/// A satin column as two rails and its rungs: its outline is side A, the end
/// cap, side B backwards, then the start cap.
fn column(o: &Object) -> Reason<Shape> {
    only(o, &["Fill", "FL", "FR", "FRL", "FRR"], 0)?;
    only(o, &["SplitSegments"], 1)?;
    let (knots, cubics) = outline_of(o)?;
    let incl = o.block("incl").ok_or("it has no stitch lines")?;
    let (a, b, rungs) = sides(&knots, &cubics, &incl.points)?;
    let mut d = format!("{} {}", path_of(&a), path_of(&b));
    for (p, q) in rungs {
        let on = (q - p).norm() * PAST;
        let n = |p: P| format!("{},{}", fmt_num(p.x / 10.0), fmt_num(p.y / 10.0));
        let _ = write!(d, " M{} L{}", n(p - on), n(q + on));
    }
    let on = |prop| o.props.int(prop).is_some_and(|v| v != 0);
    let mut passes = 0;
    // (`ER` is an older name for `FE`.)
    for (set, pass) in [
        (on("TC"), underlay::CENTER),
        (on("FE") || on("ER"), underlay::CONTOUR),
        (on("US"), underlay::ZIGZAG),
    ] {
        if set {
            passes |= pass;
        }
    }
    let params = Params {
        kind: Some(Kind::Satin),
        rails: Some((1, 2)),
        even: Some(false),
        spacing: mm(o, "Density"),
        short_stitches: Some(on("SS")),
        pull: Some(mm(o, "Comp").unwrap_or(0.0)),
        satin_underlay: Some(passes),
        underlay_inset: mm(o, "EdgeWalkInset"),
        underlay_spacing: mm(o, "UnderSatinDens"),
        ..Default::default()
    };
    Ok(shape(o, d, params))
}

type Sides = (Vec<Cubic>, Vec<Cubic>, Vec<(P, P)>);

/// A column's sides, running the same way, and its rungs.
fn sides(knots: &[u32], cubics: &[Cubic], incl: &[P]) -> Reason<Sides> {
    let unknown = || String::from("its outline isn't a column ZigZag knows");
    // The start cap is the last cubic, between knots that are only fixed.
    let n = cubics.len();
    let caps: Vec<usize> = (0..knots.len()).filter(|&k| knots[k] == FIXED).collect();
    if n < 4 || caps != [0, n - 1, n] {
        return Err(unknown());
    }
    let body = &cubics[..n - 1];
    let line = flat(body);
    let along = distances(&line);
    let (pairs, []) = incl.as_chunks::<2>() else {
        return Err(unknown());
    };
    let mut feet = Vec::new();
    for [p, q] in pairs {
        let ((a, off_a), (b, off_b)) = (nearest(&line, &along, *p), nearest(&line, &along, *q));
        if off_a > FOOT || off_b > FOOT {
            return Err(unknown());
        }
        feet.push((a, b));
    }
    // (Each further along both sides than the one before.)
    if feet.windows(2).any(|w| w[1].0 < w[0].0 || w[1].1 > w[0].1) {
        return Err(unknown());
    }
    let (Some(&(a, b)), Some([p, q])) = (feet.last(), pairs.last()) else {
        return Err("it has no stitch lines".into());
    };
    // The end cap isn't marked: it's the cubic between the last rung's feet
    // that runs most nearly along that rung.
    let across = (*q - *p).norm();
    let cap = (0..body.len())
        .filter(|&k| along[k * STEPS] >= a - 1.0 && along[(k + 1) * STEPS] <= b + 1.0)
        .map(|k| (k, (body[k][3] - body[k][0]).norm().dot(across)))
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(k, _)| k)
        .filter(|&k| k > 0 && k + 1 < body.len())
        .ok_or_else(unknown)?;
    let back = body[cap + 1..].iter().rev().map(|&[a, b, c, d]| [d, c, b, a]).collect();
    Ok((body[..cap].to_vec(), back, pairs.iter().map(|&[p, q]| (p, q)).collect()))
}

// ---------------------------------------------------------------------
// Lettering.

/// The installed font `name` names, when its installer wrote its numbers
/// differently: "Rivermill Shelley 1 Inch" in the file and "Rivermill
/// Shelley One Inch" in ZigZag are the same font. The letters are still
/// checked against the font's own before any text is made of them.
fn installed(name: &str) -> Option<Arc<BxFont>> {
    bx::font(name).or_else(|| {
        let want = spelled(name);
        bx::names().into_iter().find(|n| spelled(n) == want).and_then(|n| bx::font(&n))
    })
}

/// A font name for comparing two: lower case, number words as digits, `and`
/// dropped, punctuation and runs of space gone. ("1 and a Half" and "One
/// and a Half" both come out "1 a half".)
fn spelled(name: &str) -> String {
    let mut out = String::new();
    for word in name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let lower = word.to_lowercase();
        let word = match lower.as_str() {
            "one" => "1",
            "two" => "2",
            "three" => "3",
            "four" => "4",
            "five" => "5",
            "six" => "6",
            "seven" => "7",
            "eight" => "8",
            "nine" => "9",
            "ten" => "10",
            "and" => continue,
            _ => lower.as_str(),
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// A letter's stitches and its font's can be this far apart (0.1 mm): both
/// are rounded in the file.
const SAME: f64 = 5.0;
/// `xfrm` is a 10 mm square, rounded to 0.1 mm: how far off a scale (or a
/// slope) read from it can be.
const ROUNDED: f64 = 0.015;
/// Lines whose baselines, or edges, are this near (mm) are in line.
const IN_LINE: f64 = 0.5;
/// A letter this far (mm) or less from where the tracking puts it isn't
/// kerned: it's the file's rounding.
const NUDGE: f64 = 0.1;

/// A letter in the file.
struct Letter {
    /// Which character of the text it is, and on which line.
    at: usize,
    line: usize,
    /// Its left edge and its baseline (mm).
    left: f64,
    base: f64,
    thread: StitchBlock,
}

/// A design's lettering as text in `font`, if that's just what it is. In
/// letters of several threads, one text for each stretch in one.
fn lettering(d: &Design, font: &BxFont) -> Reason<Vec<Lettering>> {
    let set = |props: &[&str], usual: &[&str]| {
        props.iter().any(|p| {
            let v = d.props.text(p);
            !v.is_empty() && !usual.iter().any(|u| v.eq_ignore_ascii_case(u))
        })
    };
    // (The scales of these aren't known.)
    if set(&["style"], &["Normal"])
        || set(&["TopType", "BotType"], &["Curve"])
        || ["TopCurve", "BotCurve"].iter().any(|p| d.props.int(p).is_some_and(|v| v != 10))
        || d.props.float("Slant").is_some_and(|v| v.abs() > 1e-6)
    {
        return Err("it's on a circle, slanted or in a shape, which ZigZag can't read yet".into());
    }
    let text: Vec<char> = d.props.lines("text").chars().collect();
    let (letters, scale) = letters(d, &text, font)?;
    let align = match d.props.int("alignment") {
        Some(0) => Align::Left,
        Some(2) => Align::Right,
        _ => Align::Center,
    };
    let mut out = Vec::new();
    let mut rest = letters.as_slice();
    let mut from = 0;
    while let Some(first) = rest.first() {
        let same = |l: &&Letter| l.thread.color == first.thread.color && l.thread.thread == first.thread.thread;
        let n = rest.iter().take_while(same).count();
        // (All the text's spaces, where it's one piece.)
        let to = if n == rest.len() { text.len() } else { rest[n - 1].at + 1 };
        out.push(set_text(&text[from..to], from, &rest[..n], font, scale, align)?);
        rest = &rest[n..];
        from = rest.first().map_or(to, |l| l.at);
    }
    Ok(out)
}

/// Each object with the character it is, and the scale they're all at:
/// checked to be the font's own letters, stitch for stitch.
fn letters(d: &Design, text: &[char], font: &BxFont) -> Reason<(Vec<Letter>, (f64, f64))> {
    // (A character the font hasn't got has no object, as a space hasn't.)
    let mut line = 0;
    let mut wanted = Vec::new();
    for (at, &c) in text.iter().enumerate() {
        match font.glyph(c) {
            _ if c == '\n' => line += 1,
            Some(g) if !c.is_whitespace() => wanted.push((at, line, g)),
            _ => {}
        }
    }
    if wanted.len() != d.objects.len() {
        return Err(format!(
            "it has {} letters, and its text has {} in the font installed",
            d.objects.len(),
            wanted.len()
        ));
    }
    let changed = || String::from("its letters aren't the font's own (changed by hand, or another version of the font)");
    let mut out = Vec::new();
    let mut pairs = Vec::new();
    let mut squares = Vec::new();
    for (o, &(at, line, glyph)) in d.objects.iter().zip(&wanted) {
        if o.props.int("ln").is_some_and(|l| l != line as i32) {
            return Err("its letters aren't on the lines its text has".into());
        }
        squares.push(square(o)?);
        let original = o.block("original").ok_or_else(changed)?;
        pairs.push(against(&original.points, glyph).ok_or_else(changed)?);
        let Some(&[a, b]) = o.block("ltrbase").map(|b| b.points.as_slice()) else {
            return Err("where its letters stand isn't in the file".into());
        };
        if (a.y - b.y).abs() > IN_LINE * 10.0 {
            return Err("its letters are turned".into());
        }
        out.push(Letter { at, line, left: a.x.min(b.x) / 10.0, base: (a.y + b.y) / 20.0, thread: thread_of(o) });
    }
    // One scale for them all, from the stitches: `xfrm` says it too, but
    // only to a hundredth.
    let scale = |of: fn(P) -> f64, said: fn(&(f64, f64)) -> f64| -> Reason<f64> {
        let (mut both, mut own) = (0.0, 0.0);
        for (theirs, ours) in pairs.iter().flatten() {
            both += of(*theirs) * of(*ours);
            own += of(*ours) * of(*ours);
        }
        let s = if own > 0.0 { both / own } else { said(&squares[0]) };
        let (lo, hi) = squares.iter().map(said).fold((f64::MAX, 0f64), |(lo, hi), v| (lo.min(v), hi.max(v)));
        if hi - lo > 2.0 * ROUNDED {
            return Err("its letters aren't all one size".into());
        }
        // (Not the scale it says: they aren't these letters' stitches.)
        if hi - s > ROUNDED || s - lo > ROUNDED {
            return Err(changed());
        }
        // (Not scaled, but for the rounding: its stitches are the font's.)
        Ok(if (s - 1.0).abs() < 0.002 { 1.0 } else { s })
    };
    let s = (scale(|p| p.x, |q| q.0)?, scale(|p| p.y, |q| q.1)?);
    let fits = |(theirs, ours): &(P, P)| {
        (theirs.x / s.0 - ours.x).abs() <= SAME && (theirs.y / s.1 - ours.y).abs() <= SAME
    };
    if !pairs.iter().flatten().all(fits) {
        return Err(changed());
    }
    Ok((out, s))
}

/// A letter's scale across and up, from its `xfrm`: where a 10 mm square
/// ended up. (One that was never moved has none.)
fn square(o: &Object) -> Reason<(f64, f64)> {
    let Some(b) = o.block("xfrm") else {
        return Ok((1.0, 1.0));
    };
    let [p, q, _, r, ..] = b.points[..] else {
        return Err("the size of its letters isn't in the file".into());
    };
    let (u, v) = ((q - p) * 0.01, (r - p) * 0.01);
    if u.x <= 0.0 || v.y <= 0.0 || u.y.abs() > ROUNDED || v.x.abs() > ROUNDED {
        return Err("its letters are turned or mirrored".into());
    }
    Ok((u.x, v.y))
}

/// A letter's points beside its glyph's, each from its first (0.1 mm, y
/// down). None if there aren't as many.
fn against(original: &[P], glyph: &Glyph) -> Option<Vec<(P, P)>> {
    let mut skip = glyph.left_out.iter().copied().peekable();
    let theirs: Vec<P> = original
        .iter()
        .enumerate()
        .filter(|(k, _)| skip.next_if_eq(k).is_none())
        .map(|(_, &p)| p)
        .collect();
    let units = UNIT_MM * 10.0;
    let ours: Vec<P> = glyph
        .runs
        .iter()
        .flatten()
        .map(|&(x, y)| P::new(f64::from(x) * units, f64::from(-y) * units))
        .collect();
    if theirs.len() != ours.len() || skip.next().is_some() {
        return None;
    }
    let (a, b) = (*theirs.first()?, *ours.first()?);
    Some(theirs.iter().zip(&ours).map(|(&p, &q)| (p - a, q - b)).collect())
}

/// `text` (which starts `from` characters into the design's) set so that its
/// letters are where the file has them. The file's own spacing is in percent
/// of gaps fitted to the letters' shapes, so it's measured instead: the usual
/// gap is the tracking, and the rest is kerning.
fn set_text(
    text: &[char],
    from: usize,
    letters: &[Letter],
    font: &BxFont,
    (sx, sy): (f64, f64),
    align: Align,
) -> Reason<Lettering> {
    let size = font.cap * UNIT_MM * sy;
    // Everything across is drawn this much wider than it's set.
    let wide = sx / sy;
    if size < 1.0 || !(0.2..=4.0).contains(&wide) {
        return Err("it's scaled more than ZigZag's text can be".into());
    }
    let round = |v: f64, to: f64| (v * to).round() / to;
    let width = |c: char| match font.glyph(c) {
        Some(g) => g.width() * UNIT_MM * sy,
        None if c.is_whitespace() => SPACE * size,
        None => 0.0,
    };
    let first = &letters[0];
    let lines: Vec<&[char]> = text.split(|&c| c == '\n').collect();
    // (The line of the design's text this one's first is.)
    let top = first.line - text[..first.at - from].iter().filter(|&&c| c == '\n').count();

    // Baselines, a steady distance apart.
    let last = &letters[letters.len() - 1];
    let step = if last.line > first.line {
        (last.base - first.base) / (last.line - first.line) as f64
    } else {
        1.5 * size
    };
    let leading = round(step / size, 1000.0);
    if letters.iter().any(|l| (first.base + (l.line - first.line) as f64 * step - l.base).abs() > IN_LINE) {
        return Err("its letters were moved off their lines".into());
    }
    if !(0.5..=5.0).contains(&leading) {
        return Err("its lines are closer or further apart than ZigZag's text can be".into());
    }

    // The gap there most often is between neighbors.
    let mut gaps: Vec<f64> = letters
        .windows(2)
        .filter(|w| w[1].at == w[0].at + 1)
        .map(|w| (w[1].left - w[0].left) / wide - width(text[w[0].at - from]))
        .collect();
    gaps.sort_by(f64::total_cmp);
    let spacing = round(gaps.get(gaps.len() / 2).copied().unwrap_or(0.0), 100.0);

    let mut spec = TextSpec {
        text: text.iter().collect(),
        font: font.name.clone(),
        size_mm: size,
        spacing_mm: spacing,
        bold: false,
        color: first.thread.color,
        // (The font's stitches are sewn whatever this is. As a satin, columns
        // would be worked out from the letters' outlines, slowly, only to
        // know what they cover; a fill covers its outlines.)
        kind: Kind::Fill,
        leading,
        align,
        h_scale: 100.0 * wide,
        ..TextSpec::default()
    };

    // Each line's letters, kerned to where they are; then where each line
    // begins, if it's aligned as the design is.
    let mut begins: Vec<(usize, f64, f64)> = Vec::new();
    let mut start = 0;
    for (k, line) in lines.iter().enumerate() {
        let own: Vec<&Letter> = letters.iter().filter(|l| l.line - top == k).collect();
        if let Some(lead) = own.first() {
            let advances = |to: &[char]| to.iter().map(|&c| width(c) + spacing).sum::<f64>();
            let lead_in = advances(&text[start..lead.at - from]);
            let mut kerned = 0.0;
            for l in &own[1..] {
                let set = lead_in + advances(&text[lead.at - from..l.at - from]) + kerned;
                let off = lead_in + (l.left - lead.left) / wide - set;
                if off.abs() > NUDGE {
                    let off = round(off, 100.0);
                    spec.set_kern(l.at - from, off);
                    kerned += off;
                }
            }
            // (Spaces at its end don't count, as lettering is set.)
            let shown = line.iter().rposition(|c| !c.is_whitespace()).map_or(0, |n| n + 1);
            let across = advances(&line[..shown]) + kerned;
            begins.push((start, lead.left / wide - lead_in, across));
        }
        start += line.len() + 1;
    }
    let part = |a: Align| match a {
        Align::Left => 0.0,
        Align::Center => 0.5,
        Align::Right => 1.0,
    };
    let origin = |a: Align, (_, left, across): (usize, f64, f64)| left + across * part(a);
    // (Which way the file's alignment goes is only known for the left: lines
    // that aren't where it would have them are set from the left.)
    let lead = begins[0];
    if begins.iter().any(|&b| (origin(align, b) - origin(align, lead)).abs() > IN_LINE) {
        spec.align = Align::Left;
    }
    let x = origin(spec.align, lead);
    for &b in &begins[1..] {
        let off = x - origin(spec.align, b);
        // (A centered line moves by half of what's put before it. One set
        // from the right doesn't move.)
        let give = 1.0 - part(spec.align);
        if off.abs() > NUDGE && give > 0.0 {
            let was = spec.kern_at(b.0);
            spec.set_kern(b.0, was - off / give);
        }
    }
    // (The layout has a shift for each character but the line ends, and goes
    // by the count with them in: kerning at the very end of several lines
    // would be lost. Spaces there, which don't show, make room for it.)
    let room = text.len() - (lines.len() - 1);
    if let Some(short) = spec.kern.iter().map(|k| k.0 + 1).max().filter(|&n| n > room) {
        spec.text.extend(std::iter::repeat_n(' ', short - room));
    }
    // (As `TextSpec::element` stacks the lines round its origin.)
    let total = size * leading * (lines.len() - 1) as f64;
    let first_base = size / 2.0 - total / 2.0 + (first.line - top) as f64 * size * leading;
    Ok(Lettering { spec, at: P::new(x * wide, first.base - first_base), thread: first.thread.clone() })
}

// ---------------------------------------------------------------------
// As an SVG.

/// `words` as an id's: without what would be read as stitch settings.
fn id_words(words: &str, or: &str) -> String {
    let id = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !crate::params::is_param_token(w))
        .take(3)
        .collect::<Vec<_>>()
        .join("_");
    if id.is_empty() { or.into() } else { id }
}

impl Made {
    /// An SVG in mm; in a group named `group`, for placing in another design.
    /// Its settings are what has it placed as a design of ZigZag's own, all
    /// its text and settings kept (see [`Document::add_svg`]).
    fn svg(&self, group: Option<&str>) -> String {
        // It's sewn as listed, as Embrilliance has it, and what's under
        // later objects is cut away.
        let mut s = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100mm\" height=\"100mm\" viewBox=\"0 0 100 100\" {SETTINGS_ATTR}=\"overlaps=1 group=0\">\n"
        );
        let open = |s: &mut String, id: &str, name: &str| {
            let _ = writeln!(s, "<g id=\"{}\" {GROUP_NAME_ATTR}=\"{}\">", xml_escape(id), xml_escape(name));
        };
        if let Some(name) = group {
            open(&mut s, &placed_group_id(name), if name.is_empty() { "Embrilliance" } else { name });
        }
        let mut w = Writer { placed: group.is_some(), ..Default::default() };
        for (name, items) in &self.items {
            if let Some(name) = name {
                w.groups += 1;
                open(&mut s, &format!("lettering_{}", w.groups), name);
            }
            items.iter().for_each(|i| w.item(&mut s, i));
            if name.is_some() {
                s.push_str("</g>\n");
            }
        }
        if group.is_some() {
            s.push_str("</g>\n");
        }
        s.push_str("</svg>\n");
        s
    }
}

#[derive(Default)]
struct Writer {
    placed: bool,
    groups: usize,
    texts: usize,
    blocks: usize,
    threads: Vec<[u8; 3]>,
}

impl Writer {
    /// In a design that sews each thread together, what comes back to a
    /// thread is kept where it is.
    fn keep(&mut self, color: [u8; 3]) -> &'static str {
        let back = self.threads.contains(&color) && self.threads.last() != Some(&color);
        self.threads.push(color);
        if back && self.placed { "_keep=1" } else { "" }
    }

    fn item(&mut self, s: &mut String, item: &Item) {
        match item {
            Item::Text(t) => {
                self.texts += 1;
                let n = self.texts;
                let id = format!("text_{}_{}{}", id_words(&t.spec.text, "lettering"), t.spec.kind.name(), self.keep(t.thread.color));
                let el = t.spec.element(&id, &format!("tl-arc-{n}"), None);
                let el = el.replacen("<text ", &format!("<text{} ", t.thread.thread_attributes()), 1);
                let _ = writeln!(
                    s,
                    "<g id=\"tl-lettering-{n}\" transform=\"translate({} {})\">{el}</g>",
                    fmt_num(t.at.x),
                    fmt_num(t.at.y)
                );
            }
            Item::Shape(t) => {
                let or = if t.params.kind == Some(Kind::Run) { "line" } else { "column" };
                let id = format!("{}_{}{}", id_words(&t.name, or), t.params.tokens().join("_"), self.keep(t.thread.color));
                self.path(s, &id, &t.d, &t.thread);
            }
            Item::Stitches(blocks) => {
                for b in blocks {
                    self.blocks += 1;
                    let n = self.blocks;
                    let keep = self.keep(b.color);
                    let _ = writeln!(s, "<g id=\"color_{n}\">");
                    for (k, run) in b.runs.iter().enumerate() {
                        let id = format!("stitches_{n}_{}_manual{}", k + 1, if k == 0 { keep } else { "" });
                        self.path(s, &id, &path_d(run, P::default()), b);
                    }
                    s.push_str("</g>\n");
                }
            }
        }
    }

    fn path(&self, s: &mut String, id: &str, d: &str, thread: &StitchBlock) {
        let [r, g, b] = thread.color;
        let _ = writeln!(
            s,
            "<path id=\"{}\" d=\"{d}\" fill=\"none\" stroke=\"#{r:02x}{g:02x}{b:02x}\" stroke-width=\"0.4\"{}/>",
            xml_escape(id),
            thread.thread_attributes()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::read::be::Block;
    use std::collections::BTreeMap;

    fn block(kind: &str, points: &[(f64, f64)], flags: &[u32]) -> Block {
        Block {
            kind: kind.into(),
            points: points.iter().map(|&(x, y)| P::new(x, y)).collect(),
            flags: if flags.is_empty() { vec![0; points.len()] } else { flags.to_vec() },
        }
    }

    fn object(blocks: Vec<Block>, ints: &[(&str, i32)], floats: &[(&str, f32)], texts: &[(&str, &str)]) -> Object {
        let mut o = Object { blocks, thread: Some(([10, 20, 30], None)), ..Default::default() };
        ints.iter().for_each(|(k, v)| o.props.set(k, &v.to_le_bytes()));
        floats.iter().for_each(|(k, v)| o.props.set(k, &v.to_le_bytes()));
        texts.iter().for_each(|(k, v)| o.props.set(k, v.as_bytes()));
        o
    }

    fn design(kind: &str, objects: Vec<Object>, texts: &[(&str, &str)], ints: &[(&str, i32)]) -> Design {
        let mut d = Design { objects, ..Default::default() };
        d.props.set("sTyp", kind.as_bytes());
        texts.iter().for_each(|(k, v)| d.props.set(k, v.as_bytes()));
        ints.iter().for_each(|(k, v)| d.props.set(k, &v.to_le_bytes()));
        d
    }

    fn document(designs: &[Design]) -> (Made, Document) {
        let made = Made::from_designs(designs);
        let d = Document::from_svg(&made.svg(None), "t", None).unwrap();
        (made, d)
    }

    /// Straight cubics through `knots` (each a place and its flags), as an
    /// `outline` has them.
    fn straight(knots: &[(f64, f64, u32)]) -> Block {
        let (mut points, mut flags) = (vec![(knots[0].0, knots[0].1)], vec![HANDLE]);
        for (k, &(x, y, f)) in knots.iter().enumerate() {
            points.push((x, y));
            flags.push(f);
            let Some(&(u, v, _)) = knots.get(k + 1) else { continue };
            for (t, f) in [(1.0 / 3.0, HANDLE), (0.5, SAMPLE), (2.0 / 3.0, HANDLE)] {
                points.push((x + (u - x) * t, y + (v - y) * t));
                flags.push(f);
            }
        }
        let last = knots[knots.len() - 1];
        points.push((last.0, last.1));
        flags.push(HANDLE);
        block("outline", &points, &flags)
    }

    #[test]
    fn an_outline_is_its_knots_and_the_curves_between_them() {
        let b = block(
            "outline",
            &[(0., 0.), (0., 0.), (10., 0.), (15., 1.), (20., 5.), (30., 5.), (30., 5.)],
            &[HANDLE, 48, HANDLE, SAMPLE, HANDLE, 144, HANDLE],
        );
        let (knots, cubics) = outline(&b.points, &b.flags).unwrap();
        assert_eq!(knots, [48, 144]);
        let p = P::new;
        assert_eq!(cubics, [[p(0., 0.), p(10., 0.), p(20., 5.), p(30., 5.)]]);
        assert_eq!(path_of(&cubics), "M0,0 C1,0 2,0.5 3,0.5");
        // A handle missing; one too many; nothing at all; only one knot.
        for flags in [[64, 0, 64, 256, 256, 0, 64], [64, 0, 64, 64, 64, 0, 64], [256; 7], [64, 0, 64, 64, 64, 64, 64]] {
            assert!(outline(&b.points, &flags).is_err(), "{flags:?}");
        }
        assert!(outline(&[], &[]).is_err());
    }

    #[test]
    fn a_run_that_ends_elsewhere_doesnt_cross_the_middle_to_get_there() {
        let mut o = drawn_run(&[]);
        o.blocks[1].points = vec![P::new(100., 0.), P::new(100., 200.)];
        let (_, d) = document(&[design("Digitizer", vec![o], &[], &[])]);
        let p = &d.shapes[0].params;
        assert!(p.start.is_some() && p.start == p.end, "{p:?}");
        let sewn = d.plan();
        for q in sewn.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| &r.pts) {
            let q = *q + d.offset;
            let edge = q.x.min(200. - q.x).min(q.y).min(200. - q.y);
            assert!(edge < 5.0, "{q:?} is {edge} from the line");
        }
    }

    fn drawn_run(ints: &[(&str, i32)]) -> Object {
        // A 20 mm square, 0.1 mm short of closing, sewn from half way round.
        let square = [(0., 0., 0), (200., 0., 0), (200., 200., 32), (0., 200., 0), (0., 1., 0)];
        let blocks = vec![
            straight(&square),
            block("ss", &[(200., 200.), (200., 200.)], &[]),
            block("stitches", &[(200., 200.), (0., 200.), (0., 0.)], &[]),
        ];
        object(blocks, ints, &[("StitchLength", 30.0)], &[("GenType", "Run"), ("Tag", "PLACEMENT")])
    }

    #[test]
    fn a_run_keeps_its_length_passes_and_ends() {
        let two = [drawn_run(&[("RunType", 0)]), drawn_run(&[("RunType", 1)])];
        let (made, d) = document(&[design("Digitizer", two.into(), &[], &[])]);
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        assert_eq!(d.shapes.len(), 2);
        let p = &d.shapes[0].params;
        assert_eq!((p.kind, p.len, p.repeats), (Some(Kind::Run), Some(3.0), None));
        assert!((p.start.unwrap() - 0.5).abs() < 0.002 && p.start == p.end, "{p:?}");
        assert_eq!(d.shapes[1].params.repeats, Some(2));
        assert_eq!(d.shapes[0].color, [10, 20, 30]);
        assert!(d.shapes[0].id.starts_with("PLACEMENT_"), "{}", d.shapes[0].id);
        let crate::svg::Geometry::Stroke { lines, .. } = &d.shapes[0].geometry else { panic!() };
        assert!(lines.len() == 1 && lines[0].1, "closed");
    }

    #[test]
    fn shapes_that_arent_known_stay_stitches() {
        let mut fill = drawn_run(&[]);
        fill.props.set("GenType", b"Fill");
        let mut bare = drawn_run(&[]);
        bare.blocks.retain(|b| b.kind != "outline");
        let all = vec![fill, drawn_run(&[("RunType", 7)]), bare, drawn_run(&[])];
        let (made, d) = document(&[design("Digitizer", all, &[], &[])]);
        let kinds: Vec<_> = d.shapes.iter().map(|s| s.params.kind.unwrap()).collect();
        assert_eq!(kinds, [Kind::Manual, Kind::Manual, Kind::Manual, Kind::Run]);
        assert_eq!(made.notes.len(), 3);
        // What was expanded is only stitches, whatever text is left in it.
        let d = design("Expanded", vec![drawn_run(&[])], &[("text", "Hi"), ("font", "Any")], &[]);
        let made = Made::from_designs(&[d]);
        assert!(matches!(&made.items[..], [(None, items)] if matches!(items[..], [Item::Stitches(_)])));
        // And lettering with nothing sewn is nothing.
        let none = design("MGM", vec![], &[("text", "Hi"), ("font", "Any")], &[]);
        assert!(Made::from_designs(&[none]).items.is_empty());
    }

    /// A column 60 mm long and 4 mm wide, with rungs a quarter and three
    /// quarters along it.
    fn drawn_column(ints: &[(&str, i32)], floats: &[(&str, f32)]) -> Object {
        let round = [(0., 0., 32), (300., 0., 16), (600., 0., 0), (600., 40., 0), (300., 40., 16), (0., 40., 32), (0., 0., 32)];
        let blocks = vec![
            straight(&round),
            block("incl", &[(150., 0.), (150., 40.), (450., 0.), (450., 40.)], &[]),
            block("stitches", &[(0., 0.), (0., 40.), (5., 0.)], &[]),
        ];
        object(blocks, ints, floats, &[("GenType", "column"), ("Tag", "SATIN")])
    }

    #[test]
    fn a_column_is_two_rails_the_same_way_and_a_line_for_each_rung() {
        let o = drawn_column(&[], &[]);
        let (knots, cubics) = super::outline_of(&o).unwrap();
        let incl = &o.block("incl").unwrap().points;
        let (a, b, rungs) = sides(&knots, &cubics, incl).unwrap();
        let p = P::new;
        assert_eq!((a.len(), a[0][0], a[1][3]), (2, p(0., 0.), p(600., 0.)));
        assert_eq!((b.len(), b[0][0], b[1][3]), (2, p(0., 40.), p(600., 40.)));
        assert_eq!(rungs, [(p(150., 0.), p(150., 40.)), (p(450., 0.), p(450., 40.))]);
        // No rungs, half of one, one off the outline, or out of order; and a
        // start cap that isn't where one is.
        let off = [p(150., 9.), p(150., 40.)];
        let back = [incl[2], incl[3], incl[0], incl[1]];
        for bad in [&[][..], &incl[..3], &off, &back] {
            assert!(sides(&knots, &cubics, bad).is_err());
        }
        assert!(sides(&[0; 7], &cubics, incl).is_err());
    }

    #[test]
    fn a_column_keeps_its_settings_and_sews_between_its_rails() {
        let set = drawn_column(
            &[("SS", 1), ("FE", 1), ("US", 1), ("TC", 0), ("Fill", 0), ("SplitSegments", 1)],
            &[("Density", 5.0), ("Comp", 2.0), ("EdgeWalkInset", 6.0), ("UnderSatinDens", 20.0)],
        );
        let plain = drawn_column(&[("SS", 0), ("ER", 1)], &[("Density", 4.0), ("EdgeWalkInset", 0.0)]);
        let patterned = drawn_column(&[("Fill", 1)], &[]);
        let (made, d) = document(&[design("Digitizer", vec![set, plain, patterned], &[], &[])]);
        assert_eq!(made.notes.len(), 1, "{:?}", made.notes);
        let p = &d.shapes[0].params;
        assert_eq!((p.kind, p.rails, p.even), (Some(Kind::Satin), Some((1, 2)), Some(false)));
        assert_eq!((p.spacing, p.pull, p.short_stitches), (Some(0.5), Some(0.2), Some(true)));
        assert_eq!(p.satin_underlay, Some(underlay::CONTOUR | underlay::ZIGZAG));
        assert_eq!((p.underlay_inset, p.underlay_spacing), (Some(0.6), Some(2.0)));
        let p = &d.shapes[1].params;
        assert_eq!((p.spacing, p.pull, p.short_stitches), (Some(0.4), Some(0.0), Some(false)));
        assert_eq!((p.satin_underlay, p.underlay_inset), (Some(underlay::CONTOUR), None));
        assert_eq!(d.shapes[2].params.kind, Some(Kind::Manual));
        // Both rungs are on its rails.
        let crate::svg::Geometry::Stroke { lines, .. } = &d.shapes[0].geometry else { panic!() };
        let r = crate::stitch::satin::rails_from_subpaths(lines, Some((0, 1))).unwrap();
        assert_eq!(r.sync.len(), 2, "{:?}", r.sync);
        for (s, want) in r.sync.iter().zip([150.0, 450.0]) {
            assert!((s.0 - want).abs() < 0.5 && (s.1 - want).abs() < 0.5, "{s:?}");
        }
    }

    // -- Lettering.

    /// A font of two letters, each a zigzag 5 mm or 8 mm wide and 20 mm
    /// tall: with a repeated point and a jump to nothing, as fonts have.
    fn font(name: &str) {
        let glyph = |w: i32| {
            let run = vec![(0, 0), (w, 200), (0, 400), (w, 600), (0, 800)];
            Glyph::new(vec![run], vec![2, 6], 0.0).unwrap()
        };
        bx::insert_font(BxFont {
            name: name.into(),
            copyright: None,
            usage: None,
            glyphs: BTreeMap::from([('H', glyph(200)), ('o', glyph(320))]),
            cap: 800.0,
        });
    }

    /// A letter of [`font`] as the file has it, its left end at `x`, `y` (0.1
    /// mm), scaled.
    fn letter(c: char, (x, y): (f64, f64), (sx, sy): (f64, f64), line: i32) -> Object {
        let w = if c == 'H' { 50.0 } else { 80.0 };
        let shape = [(0., 0.), (w, 50.), (w, 50.), (0., 100.), (w, 150.), (0., 200.), (30., 30.)];
        // (The point left out: repeated third, and the last, a jump.)
        let at: Vec<_> = shape.iter().map(|&(u, v)| (x + u * sx, y - v * sy)).collect();
        let blocks = vec![
            block("stitches", &at[..6], &[]),
            block("original", &at, &[]),
            block("ltrbase", &[(x, y), (x + w * sx, y)], &[]),
            block("xfrm", &[(0., 0.), (100. * sx, 0.), (100. * sx, 100. * sy), (0., 100. * sy)], &[]),
        ];
        object(blocks, &[("ln", line)], &[], &[])
    }

    fn lettered(font: &str, text: &str, letters: Vec<Object>, align: i32) -> Design {
        design("MGM", letters, &[("text", text), ("font", font)], &[("alignment", align)])
    }

    /// How far (0.1 mm) the letters set are from the file's, at most.
    fn off(d: &Document, from: &Design) -> f64 {
        let set: Vec<P> = d
            .shapes
            .iter()
            .flat_map(|s| s.stitches.as_ref().unwrap().placed(s.origin))
            .flatten()
            .map(|p| p + d.offset)
            .collect();
        let file = from.objects.iter().flat_map(|o| &o.block("stitches").unwrap().points);
        file.map(|p| set.iter().map(|q| q.dist(*p)).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
    }

    #[test]
    fn lettering_is_text_where_the_file_has_it() {
        let name = "ZZTestBeLettering";
        font(name);
        // Two lines, half as wide again as they're tall, unevenly spaced;
        // the font hasn't the `!`, so nothing was sewn for it.
        let s = (1.2, 0.8);
        let letters = vec![
            letter('H', (100., 0.), s, 0),
            letter('o', (170., 0.), s, 0),
            letter('H', (276., 0.), s, 0),
            letter('o', (380., 0.), s, 0),
            letter('H', (100., 300.), s, 1),
        ];
        let from = lettered(&format!("{name} (1)"), "HoH! o\r\nH", letters, 0);
        let (made, d) = document(std::slice::from_ref(&from));
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        assert_eq!(d.shapes.len(), 1);
        let spec = d.lettering(0).unwrap();
        assert_eq!((spec.text.as_str(), spec.font.as_str(), spec.align), ("HoH! o\nH", name, Align::Left));
        assert!((spec.size_mm - 16.0).abs() < 0.01 && (spec.h_scale - 150.0).abs() < 0.1, "{spec:?}");
        assert!((spec.leading - 30.0 / 16.0).abs() < 0.002, "{spec:?}");
        assert!((spec.spacing_mm - 1.0 / 1.5).abs() < 0.01, "{spec:?}");
        assert!(!spec.kern.is_empty() && !spec.bold);
        assert_eq!(d.shapes[0].color, [10, 20, 30]);
        assert!(off(&d, &from) < 1.5, "{}", off(&d, &from));
    }

    #[test]
    fn lines_go_where_they_are_however_theyre_aligned() {
        let name = "ZZTestBeAligned";
        font(name);
        // (1 is centered, as it should be; then moved off center.)
        for (align, second, want) in [(1, 75., Align::Center), (1, 130., Align::Left), (2, 150., Align::Right), (0, 130., Align::Left)] {
            let letters = vec![
                letter('H', (0., 0.), (1., 1.), 0),
                letter('H', (150., 0.), (1., 1.), 0),
                letter('H', (second, 300.), (1., 1.), 1),
            ];
            let from = lettered(name, "HH\nH", letters, align);
            let (made, d) = document(std::slice::from_ref(&from));
            assert!(made.notes.is_empty(), "{:?}", made.notes);
            assert_eq!(d.lettering(0).unwrap().align, want, "{align} {second}");
            assert!(off(&d, &from) < 1.5, "{align} {second}: {}", off(&d, &from));
        }
    }

    #[test]
    fn letters_in_several_threads_are_a_text_each_in_one_group() {
        let name = "ZZTestBeThreads";
        font(name);
        let mut letters: Vec<_> =
            (0..4).map(|k| letter('H', (k as f64 * 70., 0.), (1., 1.), 0)).collect();
        letters[2].thread = Some(([200, 0, 0], None));
        let from = lettered(name, "HH HH", letters, 1);
        let (_, d) = document(std::slice::from_ref(&from));
        let texts: Vec<_> = (0..d.shapes.len()).map(|i| (d.lettering(i).unwrap().text, d.shapes[i].color)).collect();
        assert_eq!(texts, [("HH".into(), [10, 20, 30]), ("H".into(), [200, 0, 0]), ("H".into(), [10, 20, 30])]);
        assert!(off(&d, &from) < 1.5);
        let group = d.shapes[0].groups.first().unwrap();
        assert_eq!(d.group_name(group), Some("HH HH"));
        assert!(d.shapes.iter().all(|s| s.groups.contains(group)));
    }

    #[test]
    fn lettering_finds_the_font_however_its_numbers_are_written() {
        // The file's font names use digits ("Shelley 1 Inch"), the fonts
        // ZigZag installs spell them ("Shelley One Inch").
        assert_eq!(spelled("Rivermill Shelley 1 Inch"), spelled("Rivermill Shelley One Inch"));
        assert_eq!(spelled("Rivermill Jackson 1 and a Half Inch"), spelled("Rivermill Jackson One and a Half Inch"));
        let name = "ZZTestBeNumbers One Inch";
        font(name);
        let good = vec![letter('H', (0., 0.), (1., 1.), 0), letter('o', (70., 0.), (1., 1.), 0)];
        let from = lettered("ZZTestBeNumbers 1 Inch", "Ho", good, 1);
        let (made, d) = document(std::slice::from_ref(&from));
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        assert_eq!(d.lettering(0).unwrap().font, name);
    }

    #[test]
    fn lettering_that_isnt_the_fonts_stays_stitches_and_says_why() {
        let name = "ZZTestBeRefused";
        font(name);
        let good = || vec![letter('H', (0., 0.), (1., 1.), 0), letter('o', (70., 0.), (1., 1.), 0)];
        assert!(Made::from_designs(&[lettered(name, "Ho", good(), 1)]).notes.is_empty());
        let mut cases: Vec<(&str, Design)> = Vec::new();
        cases.push(("isn't installed", lettered("ZZ No Such Font", "Ho", good(), 1)));
        cases.push(("own", lettered(name, "oH", good(), 1)));
        cases.push(("has 1", lettered(name, "Hx", good(), 1)));
        cases.push(("lines", lettered(name, "H\no", good(), 1)));
        // A letter edited by hand: a point moved 0.6 mm, or one more.
        let mut moved = good();
        moved[1].blocks[1].points[3].x += 6.0;
        cases.push(("own", lettered(name, "Ho", moved, 1)));
        let mut more = good();
        more[1].blocks[1].points.push(P::new(0., 0.));
        cases.push(("own", lettered(name, "Ho", more, 1)));
        // One letter bigger, one off the line, one turned.
        let bigger = vec![letter('H', (0., 0.), (1., 1.), 0), letter('o', (70., 0.), (1.2, 1.2), 0)];
        cases.push(("one size", lettered(name, "Ho", bigger, 1)));
        let lower = vec![letter('H', (0., 0.), (1., 1.), 0), letter('o', (70., 9.), (1., 1.), 0)];
        cases.push(("off their lines", lettered(name, "Ho", lower, 1)));
        let mut turned = good();
        turned[0].blocks[3].points[1].y += 20.0;
        cases.push(("turned", lettered(name, "Ho", turned, 1)));
        let mut circle = lettered(name, "Ho", good(), 1);
        circle.props.set("style", b"Circle");
        cases.push(("circle", circle));
        for (why, from) in cases {
            let (made, d) = document(&[from]);
            assert!(made.notes.len() == 1 && made.notes[0].contains(why), "{why}: {:?}", made.notes);
            assert!(d.shapes.iter().all(|s| s.params.kind == Some(Kind::Manual)), "{why}");
            let group = d.group_name(&d.shapes[0].groups[0]).unwrap();
            assert!(group.contains(" in ZZ"), "{group}");
        }
    }

    #[test]
    fn placed_lettering_is_still_text() {
        let name = "ZZTestBePlaced";
        font(name);
        let made = Made::from_designs(&[
            lettered(name, "H", vec![letter('H', (0., 0.), (1., 1.), 0)], 1),
            design("Digitizer", vec![drawn_column(&[], &[("Density", 5.0)])], &[], &[]),
        ]);
        let mut d = Document::empty();
        let added = d.add_svg(&made.svg(Some("Fun Run 5k")), Placement::default()).unwrap();
        assert_eq!(added.len(), 2);
        assert_eq!(d.lettering(added[0]).unwrap().text, "H");
        assert_eq!(d.shapes[added[1]].params.rails, Some((1, 2)));
        for &i in &added {
            assert!(d.shapes[i].groups.iter().any(|g| d.group_name(g) == Some("Fun Run 5k")), "{:?}", d.shapes[i].groups);
        }
    }

    /// What real files open as, and how near what's made of them is to their
    /// own stitches. They aren't in the repository: name a folder of them in
    /// `ZIGZAG_BE_SAMPLES`, and one of their fonts in `ZIGZAG_FONT_DIR`.
    /// Prints nothing written in them.
    #[test]
    fn real_files_open_as_objects_near_their_stitches() {
        let Some(dir) = std::env::var_os("ZIGZAG_BE_SAMPLES") else {
            eprintln!("ZIGZAG_BE_SAMPLES not set: skipped");
            return;
        };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|e| e == "be"));
        files.sort();
        for path in files {
            let file = be::document(&std::fs::read(&path).unwrap()).unwrap();
            for (n, from) in file.designs.iter().enumerate() {
                let (made, mut d) = document(std::slice::from_ref(from));
                let mut count = BTreeMap::new();
                for item in made.items.iter().flat_map(|(_, i)| i) {
                    let kind = match item {
                        Item::Text(_) => "text",
                        Item::Stitches(_) => "stitches",
                        Item::Shape(s) => s.params.kind.unwrap().name(),
                    };
                    *count.entry(kind).or_insert(0) += 1;
                }
                let why: Vec<_> = made.notes.iter().filter_map(|n| n.split_once(": ")).map(|n| n.1).collect();
                let name = path.file_stem().unwrap().to_string_lossy();
                println!("{name} {n}: {}, {} objects: {count:?} {why:?}", from.props.text("sTyp"), from.objects.len());
                if count.contains_key("text") {
                    let s = d.lettering(0).unwrap();
                    println!(
                        "  size {:.2} mm, across {:.1}%, leading {}, spacing {}, {} kerns up to {:.2} mm; every stitch within {:.2} mm",
                        s.size_mm, s.h_scale, s.leading, s.spacing_mm, s.kern.len(),
                        s.kern.iter().map(|k| k.1.abs()).fold(0.0, f64::max), off(&d, from) / 10.0
                    );
                }
                if from.props.text("sTyp") != "Digitizer" {
                    continue;
                }
                d.settings.remove_overlaps = false;
                d.settings.min_stitch_mm = *MIN_STITCH_MM.start();
                for (i, o) in from.objects.iter().enumerate() {
                    let mut one = d.clone();
                    one.shapes = vec![d.shapes[i].clone()];
                    let runs: Vec<Vec<P>> =
                        one.plan().blocks.iter().flat_map(|b| &b.runs).map(|r| r.pts.iter().map(|p| *p + d.offset).collect()).collect();
                    let theirs = &o.block("stitches").unwrap().points;
                    let ours: Vec<P> = runs.concat();
                    println!("  {}: {} stitches, {} in the file; first {:.2}, last {:.2} mm from its", d.shapes[i].params.kind.unwrap().name(),
                        ours.len(), theirs.len(), ours[0].dist(theirs[0]) / 10.0, ours[ours.len() - 1].dist(theirs[theirs.len() - 1]) / 10.0);
                    // Each stitch across (long ones), beside the nearest.
                    let strokes = |pts: &[P]| -> Vec<(P, P)> {
                        pts.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| a.dist(*b) > 15.0).collect()
                    };
                    let far = |a: &[(P, P)], b: &[(P, P)]| {
                        let mut all: Vec<f64> = a.iter().map(|&(p, q)| {
                            b.iter().map(|&(r, s)| p.dist(r).max(q.dist(s)).min(p.dist(s).max(q.dist(r)))).fold(f64::INFINITY, f64::min) / 10.0
                        }).collect();
                        all.sort_by(f64::total_cmp);
                        (all[all.len() / 2], all[all.len() * 95 / 100], all[all.len() - 1])
                    };
                    let (a, b) = (strokes(theirs), strokes(&ours));
                    println!("    strokes: {} in the file, {} made; theirs to ours (median, 95%, most) {:.2?}; ours to theirs {:.2?}", a.len(), b.len(), far(&a, &b), far(&b, &a));
                }
            }
        }
    }
}
