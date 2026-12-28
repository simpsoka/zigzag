//! Opening an Embrilliance working file (.be) as the objects in it: its
//! lettering as text in the same font, its drawn runs and satin columns as
//! runs and satins. What can't be made an object of comes in as its stitches,
//! as the whole file does where nothing can.
//!
//! Every object made is sewn and compared with the stitches the file has for
//! it, which are kept where the two differ (see [`Off`]). That is also what
//! becomes of an object with stitches hidden under later ones: Embrilliance
//! takes them out of what it saves, and ZigZag would sew them again, as its
//! own overlap removal cuts only fills.

use super::lettering::{Align, TextSpec};
use super::{Document, GROUP_NAME_ATTR, MIN_STITCH_MM, Placement, SETTINGS_ATTR, placed_group_id, xml_escape};
use crate::formats::bx::{self, BxFont, Glyph, SPACE, UNIT_MM};
use crate::formats::read::be::{self, Design, JUMP, NEXT_THREAD, Object, Props, Sewing};
use crate::formats::read::{Frame, StitchBlock, path_d};
use crate::geom::P;
use crate::params::{Kind, Params, fmt_num, underlay};
use anyhow::Result;
use std::collections::HashMap;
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
#[derive(Clone, Debug)]
enum Item {
    Text(Lettering),
    Shape(Shape),
    Stitches(Vec<StitchBlock>),
    /// The stitches of an object with a name of its own.
    Named(String, Vec<StitchBlock>),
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
    /// The artboard, where it isn't the usual one.
    frame: Option<Frame>,
}

impl Made {
    /// `None` where the file is only stitches.
    fn of(bytes: &[u8]) -> Result<Option<Made>> {
        Ok(Made::from_file(&be::document(bytes)?))
    }

    fn from_file(file: &be::Contents) -> Option<Made> {
        let mut made = Made::from_designs(&file.designs);
        // (Lettering left as stitches is grouped and named, as a design of
        // several parts is, which the plain stitches can't be.)
        let more = made
            .items
            .iter()
            .any(|(group, items)| group.is_some() || items.iter().any(|i| !matches!(i, Item::Stitches(_))));
        if !more {
            // (Its stitches are read again, with what there is to say of them.)
            return None;
        }
        let read = be::stitch_file(file);
        // (Where groups are all it has over its plain stitches, those are
        // laid out and rounded as they'd be without.)
        let only = |i: &Item| matches!(i, Item::Stitches(_) | Item::Named(..));
        let lettered = |d: &Design| !d.objects.is_empty() && d.props.text("sTyp").eq_ignore_ascii_case("mgm");
        if made.items.iter().flat_map(|(_, i)| i).all(only) && !file.designs.iter().any(lettered) {
            made.frame = Some(Frame::of(&read.blocks));
        }
        made.incomplete = read.incomplete;
        made.notes.splice(0..0, read.notes);
        Some(made)
    }

    /// By what each design says it is, never by what else it holds: one
    /// that's `Expanded` can still have the text it was made from, which
    /// needn't be what's sewn any more.
    fn from_designs(designs: &[Design]) -> Made {
        let mut made = Made::default();
        // Why drawn shapes are stitches, and how many for each reason.
        let mut kept = Vec::new();
        for d in designs {
            match d.props.text("sTyp").to_ascii_lowercase().as_str() {
                _ if d.objects.is_empty() => {}
                "mgm" => made.lettering(d),
                "digitizer" => made.drawn(d, &mut kept),
                _ => made.expanded(d),
            }
        }
        for (why, n) in kept {
            made.note(match n {
                1 => format!("A drawn shape is stitches: {why}."),
                n => format!("{n} drawn shapes are stitches: {why}."),
            });
        }
        made
    }

    fn stitches(&mut self, group: Option<String>, objects: &[Object]) {
        if let Some(item) = stitches_of(objects) {
            self.items.push((group, vec![item]));
        }
    }

    /// A design that's only stitches: its objects in a group with its name,
    /// or all as one where there's nothing to group.
    fn expanded(&mut self, d: &Design) {
        match name_of(&d.props).map(|name| (name, parts_of(&d.objects))) {
            Some((name, parts)) if parts.len() > 1 => self.items.push((Some(name), parts)),
            _ => self.stitches(None, &d.objects),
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
        let native = font.is_none() && native(d);
        let made = match &font {
            _ if sewn(&d.objects).is_empty() => Err("the file has no stitches for it".into()),
            Some(font) => lettering(d, font).and_then(|texts| {
                let items: Vec<Item> = texts.into_iter().map(Item::Text).collect();
                Off::of(&items, &d.objects)?.check(LETTERS_OFF)?;
                Ok(items)
            }),
            None if native => Err(format!(
                "“{named}” is a native Embrilliance font, made of shapes as its built-in ones are, and can't be added to ZigZag. Only BX fonts made of stitches can"
            )),
            None => Err(format!("the font “{named}” isn't installed. Add it and open the file again to edit the text")),
        };
        match made {
            Ok(texts) => {
                let group = (texts.len() > 1).then(|| text.clone());
                self.items.push((group, texts));
            }
            Err(why) => {
                self.note(format!("“{text}” is stitches, not text: {why}."));
                let state = if font.is_none() && !native { ", not installed" } else { "" };
                self.stitches(Some(format!("“{text}” in {named}{state}")), &d.objects);
            }
        }
    }

    /// A drawn design's parts, in a group with the design's name, as
    /// Embrilliance lists them. One part needs no group, and a design that's
    /// only stitches is left as it would be in a file of nothing else.
    fn drawn(&mut self, d: &Design, kept: &mut Vec<(String, usize)>) {
        let mut keep = |why: String| match kept.iter_mut().find(|k| k.0 == why) {
            Some(k) => k.1 += 1,
            None => kept.push((why, 1)),
        };
        // Columns that branch are sewn as one, and the first of them has all
        // their stitches.
        let mut branch = false;
        let mut empty = 0;
        let mut items = Vec::new();
        for o in &d.objects {
            if o.stitches().all(|b| b.points.is_empty()) {
                // (Nothing of it was sewn, so nothing is made of it. The
                // rest of a branch goes without saying.)
                empty += usize::from(!branch);
                continue;
            }
            branch = o.blocks.iter().any(|b| b.kind == "brch");
            let shape = if branch {
                Err("columns that branch are sewn as one".into())
            } else {
                drawn_shape(o)
            };
            match shape {
                Ok(s) => items.push(Item::Shape(s)),
                Err(why) => {
                    keep(why);
                    items.extend(stitches_of(std::slice::from_ref(o)));
                }
            }
        }
        let grouped = items.len() > 1 && items.iter().any(|i| matches!(i, Item::Shape(_)));
        match name_of(&d.props).filter(|_| grouped) {
            Some(name) => self.items.push((Some(name), items)),
            None => self.items.extend(items.into_iter().map(|i| (None, vec![i]))),
        }
        if empty > 0 {
            self.note(match empty {
                1 => "A drawn shape with no stitches in the file was left out.".into(),
                n => format!("{n} drawn shapes with no stitches in the file were left out."),
            });
        }
    }
}

/// The stitches of `objects`, if they have any.
fn stitches_of(objects: &[Object]) -> Option<Item> {
    let mut sewing = Sewing::default();
    objects.iter().for_each(|o| sewing.add(o));
    let blocks = sewing.finish();
    (!blocks.is_empty()).then_some(Item::Stitches(blocks))
}

/// The name a design or an object has, if it has one.
fn name_of(props: &Props) -> Option<String> {
    let name = props.text("desname").trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// The stitches of each of `objects`, which sew just what they do as one:
/// objects the thread goes on through without a break are one part.
fn parts_of(objects: &[Object]) -> Vec<Item> {
    let mut parts: Vec<(Option<String>, Sewing)> = Vec::new();
    for o in objects.iter().filter(|o| o.stitches().any(|b| !b.points.is_empty())) {
        match parts.last_mut().filter(|(_, sewing)| sewing.goes_on(o)) {
            Some((name, sewing)) => {
                *name = name.take().filter(|n| name_of(&o.props).as_ref() == Some(n));
                sewing.add(o);
            }
            None => {
                let mut sewing = Sewing::default();
                sewing.add(o);
                parts.push((name_of(&o.props), sewing));
            }
        }
    }
    // (The colors that stand for threads the file doesn't give are told apart
    // over the whole design, not in each part.)
    let mut whole = Sewing::default();
    objects.iter().for_each(|o| whole.add(o));
    let whole = whole.finish();
    let mut colors = whole.iter().flat_map(|b| b.runs.iter().map(|_| b.color));
    let mut items = Vec::new();
    for (name, sewing) in parts {
        let mut blocks = sewing.finish();
        for b in &mut blocks {
            let color = b.runs.iter().filter_map(|_| colors.next()).last();
            b.color = color.filter(|_| !b.given).unwrap_or(b.color);
        }
        match name {
            _ if blocks.is_empty() => {}
            Some(name) => items.push(Item::Named(name, blocks)),
            None => items.push(Item::Stitches(blocks)),
        }
    }
    items
}

/// Whether a design's font is one of Embrilliance's own kind, whose letters
/// are shapes: those that come with it, or made in StitchArtist. (A BX font
/// of stitches has `expFont` instead, with letters that are `Expanded`.)
fn native(d: &Design) -> bool {
    let on = |p| d.props.int(p).is_some_and(|v| v != 0);
    on("SAFont") && !on("expFont")
}

/// A drawn shape as an object, if that sews what the file has for it.
fn drawn_shape(o: &Object) -> Reason<Shape> {
    let kind = o.props.text("GenType");
    // Only these two have been seen in a file and checked against
    // their stitches. Fills, satin borders, Embrilliance's own
    // appliqué and the rest stay the stitches they were saved as.
    let shape = match kind.to_ascii_lowercase().as_str() {
        "run" => run(o),
        "column" => column(o),
        _ => Err(format!("ZigZag can't read “{}” shapes yet", kind.to_lowercase())),
    }?;
    if o.threads.len() > 1 && o.stitches().flat_map(|b| &b.flags).any(|f| f & NEXT_THREAD != 0) {
        return Err("ZigZag can't make an object in several threads".into());
    }
    let limit = if shape.params.kind == Some(Kind::Run) { RUN_OFF } else { SATIN_OFF };
    let item = [Item::Shape(shape)];
    Off::of(&item, std::slice::from_ref(o))?.check(limit)?;
    let [Item::Shape(shape)] = item else { unreachable!() };
    Ok(shape)
}

// ---------------------------------------------------------------------
// What's made, against what the file has sewn.

/// How far apart the two can be (mm), more than they were in any file where
/// the object is the same.
const LETTERS_OFF: f64 = 1.0;
const RUN_OFF: f64 = 1.0;
const SATIN_OFF: f64 = 1.0;

/// How far what's made of an object is from the stitches saved for it, at
/// most (mm, and no more than [`Lines::REACH`]).
#[derive(Clone, Copy, Debug, Default)]
struct Off {
    /// From a stitch in the file to what's made: more is sewn than that.
    more: f64,
    /// From what's made to anything in the file: the file has less, where
    /// stitches hidden under something else were taken out.
    less: f64,
    /// From a stitch across a satin to one in the file lying the same way.
    turned: f64,
    /// How much is made, as a share of what's in the file: sewn over and
    /// over again, or not enough.
    share: f64,
}

/// The stitches of `objects`, as lines without a jump in them.
fn sewn(objects: &[Object]) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = Vec::new();
    for b in objects.iter().flat_map(Object::stitches) {
        for (k, (&p, flags)) in b.points.iter().zip(&b.flags).enumerate() {
            if k == 0 || flags & JUMP != 0 {
                out.push(Vec::new());
            }
            out.last_mut().expect("begun above").push(p);
        }
    }
    out
}

fn length(lines: &[Vec<P>]) -> f64 {
    lines.iter().flat_map(|l| l.windows(2)).map(|w| w[0].dist(w[1])).sum()
}

impl Off {
    /// Sew `items` alone and compare them with the stitches of `objects`.
    fn of(items: &[Item], objects: &[Object]) -> Reason<Off> {
        // Without underlay: it lies inside the stitches over it, and those
        // are what have to be where they were.
        let bare = items
            .iter()
            .map(|i| match i {
                Item::Shape(s) => {
                    let params = Params { satin_underlay: Some(0), ..s.params.clone() };
                    Item::Shape(Shape { params, ..s.clone() })
                }
                i => i.clone(),
            })
            .collect();
        let made = Made { items: vec![(None, bare)], ..Default::default() };
        let mut d = Document::from_svg(&made.svg(None), "", None).map_err(|_| "ZigZag can't draw it")?;
        d.settings.min_stitch_mm = *MIN_STITCH_MM.start();
        let ours: Vec<Vec<P>> = d
            .plan()
            .blocks
            .iter()
            .flat_map(|b| &b.runs)
            .map(|r| r.pts.iter().map(|p| *p + d.offset).collect())
            .collect();
        let theirs = sewn(objects);
        let (own, file) = (Lines::of(&ours), Lines::of(&theirs));
        if own.lines.is_empty() || file.lines.is_empty() {
            return Err("ZigZag sews nothing for it".into());
        }
        let most = |v: &mut dyn Iterator<Item = f64>| v.fold(0.0, f64::max) / 10.0;
        let satin = items.iter().any(|i| matches!(i, Item::Shape(s) if s.params.kind == Some(Kind::Satin)));
        Ok(Off {
            more: most(&mut theirs.iter().flatten().map(|p| own.off(*p))),
            less: most(&mut own.lines.iter().flat_map(|&(a, b)| steps(a, b)).map(|p| file.off(p))),
            turned: match satin {
                true => most(&mut own.lines.iter().filter(|l| l.0.dist(l.1) > ACROSS).map(|l| file.off_line(*l))),
                false => 0.0,
            },
            share: length(&ours) / length(&theirs).max(1.0),
        })
    }

    fn check(self, limit: f64) -> Reason<()> {
        let unlike = || Err("made again, the stitches don't match the file's".into());
        if self.more > limit {
            return unlike();
        }
        if self.less > limit {
            return Err("some of the stitches aren't in the file, as where they're hidden under another object".into());
        }
        if self.turned > limit || !SHARE.contains(&self.share) {
            return unlike();
        }
        Ok(())
    }
}

/// A stitch longer than this (0.1 mm) goes across a satin.
const ACROSS: f64 = 15.0;
/// How much can be made, for one sewn in the file. A pass too many of a run
/// is half as much again or more, and one pass of a bean stitch is a third.
/// (Less is usual: the file has underlay, and the way round to a run's end.)
const SHARE: std::ops::RangeInclusive<f64> = 0.4..=1.3;

/// Points along a line, 1 mm apart or less.
fn steps(a: P, b: P) -> impl Iterator<Item = P> {
    let n = (a.dist(b) / 10.0).ceil().max(1.0);
    (0..=n as usize).map(move |k| a.lerp(b, k as f64 / n))
}

/// How far `p` is from the line from `a` to `b`.
fn off_segment((a, b): (P, P), p: P) -> f64 {
    let d = b - a;
    let long = d.dot(d);
    let t = if long > 0.0 { ((p - a).dot(d) / long).clamp(0.0, 1.0) } else { 0.0 };
    a.lerp(b, t).dist(p)
}

/// Sewn lines, to look up what's near a point.
struct Lines {
    /// Those that go straight on over a needle point are one.
    lines: Vec<(P, P)>,
    /// The lines through each square, [`Lines::CELL`] wide.
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl Lines {
    const CELL: f64 = 30.0;
    /// As far as is looked (0.1 mm): anything further is this far.
    const REACH: f64 = 25.0;

    fn cell(p: P) -> (i32, i32) {
        ((p.x / Self::CELL).floor() as i32, (p.y / Self::CELL).floor() as i32)
    }

    fn of(sewn: &[Vec<P>]) -> Lines {
        let mut lines: Vec<(P, P)> = Vec::new();
        for run in sewn {
            let mut fresh = true;
            for w in run.windows(2).filter(|w| w[0].dist(w[1]) > 0.5) {
                match lines.last_mut().filter(|_| !fresh) {
                    Some(l) if (l.1 - l.0).norm().dot((w[1] - w[0]).norm()) > 0.995 => l.1 = w[1],
                    _ => lines.push((w[0], w[1])),
                }
                fresh = false;
            }
        }
        let mut cells: HashMap<_, Vec<usize>> = HashMap::new();
        for (k, &(a, b)) in lines.iter().enumerate() {
            for p in steps(a, b) {
                let of = cells.entry(Self::cell(p)).or_default();
                if of.last() != Some(&k) {
                    of.push(k);
                }
            }
        }
        Lines { lines, cells }
    }

    fn near(&self, p: P) -> impl Iterator<Item = (P, P)> {
        let (x, y) = Self::cell(p);
        (-1..=1)
            .flat_map(move |i| (-1..=1).map(move |j| (x.saturating_add(i), y.saturating_add(j))))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .map(|&k| self.lines[k])
    }

    fn off(&self, p: P) -> f64 {
        self.near(p).map(|l| off_segment(l, p)).fold(Self::REACH, f64::min)
    }

    /// How far a line is from lying along one of these: from its further end.
    fn off_line(&self, (a, b): (P, P)) -> f64 {
        self.near(a).map(|l| off_segment(l, a).max(off_segment(l, b))).fold(Self::REACH, f64::min)
    }
}

/// An object's thread, as a block with nothing in it.
fn thread_of(o: &Object) -> StitchBlock {
    let (color, thread) = o.threads.first().cloned().unwrap_or_default();
    StitchBlock { color, thread, given: !o.threads.is_empty(), ..Default::default() }
}

// ---------------------------------------------------------------------
// Drawn shapes.

/// The flags of an `outline`'s points.
const HANDLE: u32 = 64;
const SAMPLE: u32 = 256;

type Cubic = [P; 4];

/// An `outline`: the cubics between its knots. The points are in-handle, knot, out-handle, samples of the curve, in-handle…:
/// the first and last handles belong to nothing, and the samples say nothing
/// the cubics don't.
fn outline(points: &[P], flags: &[u32]) -> Reason<Vec<Cubic>> {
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
                return Err("the outline isn't one ZigZag knows".into());
            };
            cubics.push([a, h, k, p]);
        }
        from = Some(p);
        handles.clear();
    }
    if cubics.is_empty() {
        return Err("there's no outline".into());
    }
    Ok(cubics)
}

fn outline_of(o: &Object) -> Reason<Vec<Cubic>> {
    let b = o.block("outline").ok_or("ZigZag can't read this kind of outline")?;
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
        Some(p) => Err(format!("ZigZag can't read the “{p}” setting")),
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
    // (By the program's own list. 0, 2 and 5 have been checked against their
    // stitches, and 9: dashes with gaps between, each sewn five times.)
    let unlike = |what: &str| Err(format!("ZigZag has no run like Embrilliance's {what}"));
    let repeats = match o.props.int("RunType") {
        None | Some(0) => None,
        Some(1) => Some(2),
        // Each step over, back and over again before the next.
        Some(2) if o.props.int("5Pass").is_some_and(|v| v != 0) => Some(5),
        Some(2) => Some(3),
        Some(3) => return unlike("Chain"),
        Some(5) => return unlike("BackStitch"),
        Some(7) => return unlike("Stem"),
        Some(9) => return unlike("Sashiko"),
        Some(t) => return Err(format!("ZigZag can't read runs of type {t}")),
    };
    let mut cubics = outline_of(o)?;
    let ss = o.block("ss").map(|b| b.points.as_slice());
    // ZigZag sews passes of a closed line from where the line begins, and
    // gets there from anywhere else straight across: it's made to begin where
    // the file does.
    let turned = repeats.is_some() && cubics[0][0].dist(cubics[cubics.len() - 1][3]) <= CLOSES;
    if turned && let Some(&[a, _]) = ss {
        let ring = Ring::of(&cubics);
        if ring.total() > 0.0 {
            let from = nearest(&ring.line, &ring.along, a).0;
            let round = ring.part(from.rem_euclid(ring.total()), ring.total());
            cubics = if round.is_empty() { cubics } else { round };
        }
    }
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
    let (start, end) = match ss {
        _ if turned => (None, None),
        // Embrilliance goes on round a closed line, over what it's sewn, to
        // an end elsewhere on it. ZigZag would cross the middle to get
        // there: it ends where it began instead.
        Some(&[a, b]) if closed => (share(a), if a.dist(b) <= CLOSES { share(b) } else { share(a) }),
        // (Nor can it start or end part way along an open one, or at an end
        // its passes don't come to: an odd number go to the other one. The
        // file gets round that by going along the line once more.)
        Some(&[a, b])
            if [a, b].iter().all(|p| ends.iter().any(|e| e.dist(*p) <= CLOSES))
                && (a.dist(b) <= CLOSES) == repeats.is_some_and(|n| n % 2 == 0) =>
        {
            (share(a), share(b))
        }
        _ => (None, None),
    };
    let params = Params { kind: Some(Kind::Run), len: mm(o, "StitchLength"), repeats, start, end, ..Default::default() };
    Ok(shape(o, d, params))
}

/// How far off the outline a rung's end can be (0.1 mm). (All seen are on it.)
const FOOT: f64 = 2.0;
/// A rung is run on this far (0.1 mm) past the rails, to be sure to cross them.
const PAST: f64 = 3.0;

/// A satin column as two rails and its rungs.
fn column(o: &Object) -> Reason<Shape> {
    only(o, &["Fill", "FL", "FR", "FRL", "FRR", "FLP", "FRP", "FLPO", "FRPO"], 0)?;
    only(o, &["SplitSegments", "Seg"], 1)?;
    let cubics = outline_of(o)?;
    let incl = o.block("incl").ok_or("there are no stitch lines")?;
    let (a, b, rungs) = sides(&cubics, &incl.points)?;
    let mut d = format!("{} {}", path_of(&a), path_of(&b));
    for (p, q) in rungs {
        let on = (q - p).norm() * PAST;
        let n = |p: P| format!("{},{}", fmt_num(p.x / 10.0), fmt_num(p.y / 10.0));
        let _ = write!(d, " M{} L{}", n(p - on), n(q + on));
    }
    let on = |prop| o.props.int(prop).is_some_and(|v| v != 0);
    let mut passes = 0;
    // (`ER` is another name for `FE`, `UI` for `EdgeWalkInset` and `UD` for
    // `UnderSatinDens`.)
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
        underlay_inset: mm(o, "UI").or_else(|| mm(o, "EdgeWalkInset")),
        underlay_spacing: mm(o, "UD").or_else(|| mm(o, "UnderSatinDens")),
        ..Default::default()
    };
    Ok(shape(o, d, params))
}

type Sides = (Vec<Cubic>, Vec<Cubic>, Vec<(P, P)>);

/// A closed outline, to measure round and take pieces of.
struct Ring<'a> {
    cubics: &'a [Cubic],
    line: Vec<P>,
    along: Vec<f64>,
}

impl Ring<'_> {
    fn of(cubics: &[Cubic]) -> Ring<'_> {
        let line = flat(cubics);
        let along = distances(&line);
        Ring { cubics, line, along }
    }

    fn total(&self) -> f64 {
        self.along[self.along.len() - 1]
    }

    /// How far on it is from one place to another, going round.
    fn on(&self, from: f64, to: f64) -> f64 {
        (to - from).rem_euclid(self.total())
    }

    /// Where cubic `k` begins and ends.
    fn span(&self, k: usize) -> (f64, f64) {
        (self.along[k * STEPS], self.along[(k + 1) * STEPS])
    }

    fn at(&self, s: f64) -> P {
        let s = s.rem_euclid(self.total());
        let k = self.along.partition_point(|&v| v <= s).clamp(1, self.line.len() - 1);
        let long = self.along[k] - self.along[k - 1];
        let t = if long > 0.0 { (s - self.along[k - 1]) / long } else { 0.0 };
        self.line[k - 1].lerp(self.line[k], t)
    }

    /// The outline from one place on to another, `long` further round.
    fn part(&self, from: f64, long: f64) -> Vec<Cubic> {
        let n = self.cubics.len();
        let to = from + long;
        let mut out = Vec::new();
        for k in 0..2 * n {
            let round = if k < n { 0.0 } else { self.total() };
            let (a, b) = self.span(k % n);
            let (a, b) = (a + round, b + round);
            let (lo, hi) = (a.max(from), b.min(to));
            if hi - lo > 1e-6 {
                let cubic = self.cubics[k % n];
                out.push(between(cubic, self.share(k % n, lo - a), self.share(k % n, hi - a)));
            }
        }
        out
    }

    /// How far through cubic `k` (0 to 1, as its own curve counts) the place
    /// `s` along it is.
    fn share(&self, k: usize, s: f64) -> f64 {
        let along = &self.along[k * STEPS..=(k + 1) * STEPS];
        let s = along[0] + s;
        let j = along.partition_point(|&v| v < s - 1e-9);
        if j == 0 {
            return 0.0;
        }
        if j > STEPS {
            return 1.0;
        }
        let t = (s - along[j - 1]) / (along[j] - along[j - 1]);
        let t = (j as f64 - 1.0 + t.min(1.0)) / STEPS as f64;
        if t > 1.0 - 1e-9 { 1.0 } else { t }
    }
}

/// The piece of a cubic from `t` to `u` of it.
fn between(c: Cubic, t: f64, u: f64) -> Cubic {
    let cut = |[a, b, c, d]: Cubic, t: f64| {
        let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
        let (abc, bcd) = (ab.lerp(bc, t), bc.lerp(cd, t));
        let m = abc.lerp(bcd, t);
        ([a, ab, abc, m], [m, bcd, cd, d])
    };
    let c = if u < 1.0 { cut(c, u).0 } else { c };
    if t > 0.0 && u > 0.0 { cut(c, t / u).1 } else { c }
}

/// A column's sides, running the same way, and its rungs, each from the first
/// side to the second.
///
/// The outline goes down one side, across the end, back up the other and
/// across the start, from anywhere on it. Its flags don't say where the sides
/// end, and the rungs are in any order and either way round. So it's worked
/// out from where the rungs' ends are on it: like a ladder's, they come in
/// the same order up one side as up the other, and only at the two ends are
/// both ends of one rung next to each other.
fn sides(cubics: &[Cubic], incl: &[P]) -> Reason<Sides> {
    let unknown = || String::from("the outline isn't a column ZigZag knows");
    let ring = Ring::of(cubics);
    let total = ring.total();
    let (pairs, []) = incl.as_chunks::<2>() else {
        return Err(unknown());
    };
    if pairs.is_empty() {
        return Err("there are no stitch lines".into());
    }
    if ring.line[0].dist(ring.line[ring.line.len() - 1]) > CLOSES || total <= 0.0 {
        return Err(unknown());
    }
    // Every rung's ends, in the order they come round the outline.
    let mut feet = Vec::new();
    for (k, pair) in pairs.iter().enumerate() {
        for &p in pair {
            let (s, off) = nearest(&ring.line, &ring.along, p);
            if off > FOOT {
                return Err(unknown());
            }
            feet.push((s, k, p));
        }
    }
    feet.sort_by(|a, b| a.0.total_cmp(&b.0));
    let count = feet.len();
    let foot = |k: usize| feet[k % count];
    let ends: Vec<usize> = (0..count).filter(|&k| foot(k).1 == foot(k + 1).1).collect();
    let &[one, other] = &ends[..] else {
        return Err(unknown());
    };
    // It starts at the end the outline starts in, if that's in either.
    let start = if other == count - 1 { other } else { one };
    let n = pairs.len();
    let rungs: Vec<_> = (0..n).map(|k| (foot(start + 1 + k), foot(start + count - k))).collect();
    if rungs.iter().any(|(a, b)| a.1 != b.1) {
        return Err(unknown());
    }

    // Where each side ends, short of the rung nearest: the way on round the
    // outline from the rung's one end, then back from its other.
    let (first, last) = (rungs[0], rungs[n - 1]);
    let (b_ends, a_ends) = cap(&ring, first.1.0, first.0.0);
    let (a_stops, b_stops) = cap(&ring, last.0.0, last.1.0);
    let a = ring.part(
        (first.0.0 - a_ends).rem_euclid(total),
        a_ends + ring.on(first.0.0, last.0.0) + a_stops,
    );
    let b = ring.part(
        (last.1.0 - b_stops).rem_euclid(total),
        b_stops + ring.on(last.1.0, first.1.0) + b_ends,
    );
    if a.is_empty() || b.is_empty() {
        return Err(unknown());
    }
    let b = b.iter().rev().map(|&[a, b, c, d]| [d, c, b, a]).collect();
    Ok((a, b, rungs.iter().map(|(a, b)| (a.2, b.2)).collect()))
}

/// The end of a column past its last rung, which goes round the outline from
/// `from` to `to`: how much further on the side at `from` goes, and how much
/// further back the one at `to`. Between them is the edge straight across the
/// end, where it has one. A round or a pointed end has none, and the sides
/// meet at its tip.
fn cap(ring: &Ring, from: f64, to: f64) -> (f64, f64) {
    let long = ring.on(from, to);
    let (p, q) = (ring.at(from), ring.at(to));
    let across = (q - p).norm();
    let flat = (0..ring.cubics.len())
        .filter_map(|k| {
            let (a, b) = ring.span(k);
            // (A rung can be on the end's own corners, give or take.)
            let at = ring.on(from, a + 1.0) - 1.0;
            let [c, .., d] = ring.cubics[k];
            let chord = c.dist(d);
            let level = (d - c).norm().dot(across);
            let straight = b - a >= 1.0 && chord >= 0.98 * (b - a);
            (at + b - a <= long + 1.0 && straight && level >= 0.7 && chord >= 0.4 * p.dist(q))
                .then_some((level, at.max(0.0), (at + b - a).min(long)))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, a, b)) = flat {
        return (a, long - b);
    }
    let out = |s: f64| (ring.at(from + s) - p).dot(across.perp()).abs();
    let tip = (0..=TIP)
        .map(|k| long * k as f64 / TIP as f64)
        .max_by(|x, y| out(*x).total_cmp(&out(*y)))
        .unwrap_or(long / 2.0);
    (tip, long - tip)
}

/// How many places along a round end are tried for its tip.
const TIP: usize = 200;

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
        let (center, frame) = match &self.frame {
            Some(f) => (f.center, f.attributes()),
            None => (P::default(), r#"width="100mm" height="100mm" viewBox="0 0 100 100""#.into()),
        };
        let mut s = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" {frame} {SETTINGS_ATTR}=\"overlaps=1 group=0\">\n"
        );
        let open = |s: &mut String, id: &str, name: &str| {
            let _ = writeln!(s, "<g id=\"{}\" {GROUP_NAME_ATTR}=\"{}\">", xml_escape(id), xml_escape(name));
        };
        if let Some(name) = group {
            open(&mut s, &placed_group_id(name), if name.is_empty() { "Embrilliance" } else { name });
        }
        let mut w = Writer { placed: group.is_some(), center, ..Default::default() };
        for (name, items) in &self.items {
            if let Some(name) = name {
                w.groups += 1;
                open(&mut s, &format!("group_{}", w.groups), name);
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
    center: P,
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
            Item::Stitches(blocks) => self.stitches(s, "", blocks),
            Item::Named(name, blocks) => {
                self.stitches(s, &format!(" {GROUP_NAME_ATTR}=\"{}\"", xml_escape(name)), blocks);
            }
        }
    }

    /// Each color's runs, in a group with `attrs`.
    fn stitches(&mut self, s: &mut String, attrs: &str, blocks: &[StitchBlock]) {
        for b in blocks {
            self.blocks += 1;
            let n = self.blocks;
            let keep = self.keep(b.color);
            let _ = writeln!(s, "<g id=\"color_{n}\"{attrs}>");
            for (k, run) in b.runs.iter().enumerate() {
                let id = format!("stitches_{n}_{}_manual{}", k + 1, if k == 0 { keep } else { "" });
                self.path(s, &id, &path_d(run, self.center), b);
            }
            s.push_str("</g>\n");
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
        let mut o = Object { blocks, threads: vec![([10, 20, 30], None)], ..Default::default() };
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
        let cubics = outline(&b.points, &b.flags).unwrap();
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

    /// A 20 mm square, 0.1 mm short of closing, sewn from half way round
    /// with each step gone over as `RunType` says.
    fn drawn_run(ints: &[(&str, i32)]) -> Object {
        let square = [(0., 0., 0), (200., 0., 0), (200., 200., 32), (0., 200., 0), (0., 1., 0)];
        let corners = [(200., 200.), (0., 200.), (0., 0.), (200., 0.), (200., 200.)];
        let int = |name| ints.iter().find(|i| i.0 == name).map_or(0, |i| i.1);
        let mut around = vec![corners[0]];
        for w in corners.windows(2) {
            let to = |k: f64| (w[0].0 + (w[1].0 - w[0].0) * k / 8., w[0].1 + (w[1].1 - w[0].1) * k / 8.);
            for k in 1..=8 {
                let (back, on) = (to(k as f64 - 1.), to(k as f64));
                around.push(on);
                let more = if int("RunType") != 2 { 0 } else if int("5Pass") != 0 { 2 } else { 1 };
                (0..more).for_each(|_| around.extend([back, on]));
            }
        }
        if int("RunType") == 1 {
            around.extend_from_within(1..);
        }
        let blocks = vec![
            straight(&square),
            block("ss", &[(200., 200.), (200., 200.)], &[]),
            block("stitches", &around, &[]),
        ];
        object(blocks, ints, &[("StitchLength", 30.0)], &[("GenType", "Run"), ("Tag", "PLACEMENT")])
    }

    #[test]
    fn a_bean_run_is_three_passes_or_five() {
        let bean = |five| drawn_run(&[("RunType", 2), ("5Pass", five)]);
        let (made, d) = document(&[design("Digitizer", vec![bean(0), bean(1)], &[], &[])]);
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        let passes: Vec<_> = d.shapes.iter().map(|s| (s.params.kind, s.params.repeats)).collect();
        assert_eq!(passes, [(Some(Kind::Run), Some(3)), (Some(Kind::Run), Some(5))]);
        // An open one goes over the line and back the once in the file, to end
        // where it began, and just the once here.
        let mut open = bean(0);
        open.blocks[0] = straight(&[(0., 0., 0), (90., 0., 0)]);
        open.blocks[1].points = vec![P::new(0., 0.); 2];
        let there = [0., 30., 60., 90., 60., 90., 60., 30., 60., 30., 0., 30., 0.];
        open.blocks[2] = block("stitches", &there.map(|x| (x, 0.)), &[]);
        let (made, d) = document(&[design("Digitizer", vec![open], &[], &[])]);
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        assert_eq!((d.shapes[0].params.repeats, d.shapes[0].params.start), (Some(3), None));
        // Three passes where the file has one, or one for its three, aren't
        // what's sewn; nor are the runs ZigZag has nothing like.
        let mut many = bean(0);
        many.blocks[2] = drawn_run(&[]).blocks.remove(2);
        let mut few = drawn_run(&[]);
        few.blocks[2] = bean(0).blocks.remove(2);
        let all = vec![many, few, drawn_run(&[("RunType", 5)]), drawn_run(&[("RunType", 9)])];
        let (made, d) = document(&[design("Digitizer", all, &[], &[])]);
        assert!(d.shapes.iter().all(|s| s.params.kind == Some(Kind::Manual)));
        let [two, back, sashiko] = &made.notes[..] else { panic!("{:?}", made.notes) };
        assert!(two.starts_with("2 drawn shapes") && two.contains("don't match"), "{two}");
        assert!(back.contains("BackStitch") && sashiko.contains("Sashiko"), "{back} {sashiko}");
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
        assert_eq!(made.notes.len(), 3, "{:?}", made.notes);
        // What was expanded is only stitches, whatever text is left in it.
        let d = design("Expanded", vec![drawn_run(&[])], &[("text", "Hi"), ("font", "Any")], &[]);
        let made = Made::from_designs(&[d]);
        assert!(matches!(&made.items[..], [(None, items)] if matches!(items[..], [Item::Stitches(_)])));
        // And lettering with nothing sewn is nothing.
        let none = design("MGM", vec![], &[("text", "Hi"), ("font", "Any")], &[]);
        assert!(Made::from_designs(&[none]).items.is_empty());
    }

    #[test]
    fn a_drawn_designs_parts_are_in_a_group_with_its_name() {
        // A run, a fill that stays stitches, and a column, in that order.
        let mut fill = drawn_run(&[]);
        fill.props.set("GenType", b"Fill");
        let parts = || vec![drawn_run(&[]), fill.clone(), drawn_column(&[], &[("Density", 5.0)])];
        let kinds = |d: &Document| d.shapes.iter().map(|s| s.params.kind.unwrap()).collect::<Vec<_>>();
        let names = |d: &Document, i: usize| {
            d.shapes[i].groups.iter().filter_map(|g| d.group_name(g)).map(String::from).collect::<Vec<_>>()
        };
        let named = |name| design("Digitizer", parts(), &[("desname", name)], &[]);
        let two = [named(" Appliqué & Blocks "), named("Airplane")];
        let (made, d) = document(&two);
        assert_eq!(made.items.len(), 2);
        assert_eq!(kinds(&d), [Kind::Run, Kind::Manual, Kind::Satin, Kind::Run, Kind::Manual, Kind::Satin]);
        for i in 0..6 {
            assert_eq!(names(&d, i), [if i < 3 { "Appliqué & Blocks" } else { "Airplane" }], "{i}");
        }
        // Placed in another design, they're inside the file's own group, and
        // a second copy has groups of its own.
        let mut d = Document::empty();
        for _ in 0..2 {
            let added = d.add_svg(&made.svg(Some("Quilt")), Placement::default()).unwrap();
            assert_eq!(added.len(), 6);
            for (k, &i) in added.iter().enumerate() {
                let own = if k < 3 { "Appliqué & Blocks" } else { "Airplane" };
                let mut all = names(&d, i);
                all.sort();
                let mut want = [own, "Quilt"];
                want.sort();
                assert_eq!(all, want, "{:?}", d.shapes[i].groups);
            }
        }
        assert_eq!(d.group_names.values().filter(|n| *n == "Airplane").count(), 2, "{:?}", d.group_names);

        // Without a name they're loose, in the same order.
        let (_, d) = document(&[named(" ")]);
        assert_eq!(kinds(&d), [Kind::Run, Kind::Manual, Kind::Satin]);
        assert!((0..3).all(|i| names(&d, i).is_empty()));
    }

    #[test]
    fn a_drawn_design_of_one_part_or_only_stitches_isnt_grouped() {
        let name = [("desname", "Airplane")];
        let made = Made::from_designs(&[design("Digitizer", vec![drawn_run(&[])], &name, &[])]);
        assert!(matches!(&made.items[..], [(None, i)] if matches!(i[..], [Item::Shape(_)])), "{made:?}");
        let mut fill = drawn_run(&[]);
        fill.props.set("GenType", b"Fill");
        let made = Made::from_designs(&[design("Digitizer", vec![fill.clone(), fill], &name, &[])]);
        assert_eq!(made.items.len(), 2);
        assert!(made.items.iter().all(|(g, i)| g.is_none() && matches!(i[..], [Item::Stitches(_)])), "{made:?}");
    }

    /// An object that's only stitches (0.1 mm), in a thread of `color`.
    fn loose(name: &str, color: [u8; 3], points: &[(f64, f64)]) -> Object {
        let mut o = object(vec![block("stitches", points, &[])], &[], &[], &[("desname", name)]);
        o.threads = vec![(color, None)];
        o
    }

    /// What's sewn: each run in order, with its color.
    fn runs(d: &Document) -> Vec<([u8; 3], Vec<P>)> {
        let plan = d.plan();
        let runs = plan.blocks.iter().flat_map(|b| b.runs.iter().map(|r| (b.color, r.pts.clone())));
        runs.collect()
    }

    fn group_names(d: &Document, i: usize) -> Vec<&str> {
        d.shapes[i].groups.iter().filter_map(|g| d.group_name(g)).collect()
    }

    const RED: [u8; 3] = [200, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 200];

    #[test]
    fn an_expanded_designs_objects_are_in_a_group_with_its_name() {
        // Two of one color, apart, then one that begins where they end.
        let objects = || vec![
            loose("Applique Position", RED, &[(0., 0.), (50., 0.), (50., 50.)]),
            loose("", RED, &[(200., 0.), (250., 0.), (250., 50.)]),
            loose("", BLUE, &[(250., 50.), (300., 50.), (300., 90.)]),
        ];
        let named = |name| design("Expanded", objects(), &[("desname", name)], &[]);
        let (made, d) = document(&[named(" tiger 4x4 "), named("Giraffe 4x4")]);
        let [(Some(tiger), parts), (Some(giraffe), _)] = &made.items[..] else { panic!("{made:?}") };
        assert_eq!((tiger.as_str(), giraffe.as_str(), parts.len()), ("tiger 4x4", "Giraffe 4x4", 3));
        assert_eq!(d.shapes.len(), 6);
        for i in 0..6 {
            let mut names = group_names(&d, i);
            names.sort();
            let own = if i < 3 { "tiger 4x4" } else { "Giraffe 4x4" };
            let mut want = if i % 3 == 0 { vec!["Applique Position", own] } else { vec![own] };
            want.sort();
            assert_eq!(names, want, "{i}");
        }
        // Without a name it's all one, as it was, and sews the same.
        let (made, loose) = document(&[named(" "), named("")]);
        assert!(made.items.iter().all(|(g, i)| g.is_none() && matches!(i[..], [Item::Stitches(_)])), "{made:?}");
        assert_eq!(runs(&d), runs(&loose));
    }

    #[test]
    fn a_group_doesnt_change_how_plain_stitches_are_rounded() {
        // On quarters of 0.1 mm, as the file has them, round a middle that's
        // on neither side of zero.
        let objects = vec![
            loose("", RED, &[(-20.5, -10.25), (30.25, 0.5), (80.75, 10.5)]),
            loose("", BLUE, &[(-0.5, 20.5), (0.5, 60.75), (99.5, 71.25)]),
        ];
        let file = be::Contents::of(vec![design("Expanded", objects, &[("desname", "Wreath")], &[])]);
        let made = Made::from_file(&file).unwrap();
        let grouped = Document::from_svg(&made.svg(None), "t", None).unwrap();
        assert!((0..2).all(|i| group_names(&grouped, i) == ["Wreath"]));
        let plain = crate::formats::read::import_svg(&be::stitch_file(&file), "be", None);
        assert_eq!(runs(&grouped), runs(&Document::from_svg(&plain, "t", None).unwrap()));
    }

    #[test]
    fn an_expanded_design_of_one_object_isnt_grouped() {
        let name = [("desname", "tiger 4x4")];
        let one = loose("Applique Position", RED, &[(0., 0.), (50., 0.)]);
        let bare = loose("", BLUE, &[]);
        for objects in [vec![one.clone()], vec![one, bare.clone()]] {
            let made = Made::from_designs(&[design("Expanded", objects, &name, &[])]);
            assert!(matches!(&made.items[..], [(None, i)] if matches!(i[..], [Item::Stitches(_)])), "{made:?}");
        }
        assert!(Made::from_designs(&[design("Expanded", vec![bare], &name, &[])]).items.is_empty());
    }

    #[test]
    fn expanded_objects_sewn_without_a_break_stay_one_part() {
        // The second goes on from the first in its thread, the third doesn't.
        let mut objects = vec![
            loose("", RED, &[(0., 0.), (50., 0.)]),
            loose("", RED, &[(50., 0.), (50., 50.)]),
            loose("", RED, &[(90., 0.), (90., 50.)]),
        ];
        let named = |o: &[Object], name| design("Expanded", o.to_vec(), &[("desname", name)], &[]);
        let (made, d) = document(&[named(&objects, "tiger")]);
        assert_eq!(made.items[0].1.len(), 2, "{made:?}");
        assert_eq!(runs(&d), runs(&document(&[named(&objects, "")]).1));
        // Threads the file doesn't give are still told apart, and from red.
        objects[0].threads.clear();
        objects[2].threads.clear();
        let (_, d) = document(&[named(&objects, "tiger")]);
        let colors: Vec<_> = d.shapes.iter().map(|s| s.color).collect();
        assert!(colors.len() == 3 && colors[0] != colors[2] && colors[1] == RED, "{colors:?}");
        assert_eq!(runs(&d), runs(&document(&[named(&objects, "")]).1));
    }

    /// Straight across from one side to the other and back, `step` on.
    fn across(from: f64, to: f64, step: f64, sides: impl Fn(f64) -> (f64, f64)) -> Vec<(f64, f64)> {
        let n = ((to - from) / step).round() as usize;
        (0..=n)
            .map(|k| from + (to - from) * k as f64 / n as f64)
            .flat_map(|x| [(x, sides(x).0), (x, sides(x).1)])
            .collect()
    }

    /// A column 60 mm long and 4 mm wide, with rungs a quarter and three
    /// quarters along it.
    fn drawn_column(ints: &[(&str, i32)], floats: &[(&str, f32)]) -> Object {
        let round = [(0., 0., 32), (300., 0., 16), (600., 0., 0), (600., 40., 0), (300., 40., 16), (0., 40., 32), (0., 0., 32)];
        let blocks = vec![
            straight(&round),
            block("incl", &[(150., 0.), (150., 40.), (450., 0.), (450., 40.)], &[]),
            block("stitches", &across(0., 600., 5., |_| (0., 40.)), &[]),
        ];
        object(blocks, ints, floats, &[("GenType", "column"), ("Tag", "SATIN")])
    }

    #[test]
    fn a_column_is_two_rails_the_same_way_and_a_line_for_each_rung() {
        let o = drawn_column(&[], &[]);
        let cubics = super::outline_of(&o).unwrap();
        let incl = &o.block("incl").unwrap().points;
        let (a, b, rungs) = sides(&cubics, incl).unwrap();
        let p = P::new;
        assert_eq!((a.len(), a[0][0], a[1][3]), (2, p(0., 0.), p(600., 0.)));
        assert_eq!((b.len(), b[0][0], b[1][3]), (2, p(0., 40.), p(600., 40.)));
        assert_eq!(rungs, [(p(150., 0.), p(150., 40.)), (p(450., 0.), p(450., 40.))]);
        // The same with its rungs in another order, one the other way round.
        let mixed = [incl[3], incl[2], incl[0], incl[1]];
        assert_eq!(sides(&cubics, &mixed).unwrap(), (a, b, rungs));
        // No rungs, half of one, one off the outline, or two that cross; and
        // an outline that's open.
        let off = [p(150., 9.), p(150., 40.)];
        let crossed = [incl[0], incl[3], incl[2], incl[1]];
        for bad in [&[][..], &incl[..3], &off, &crossed] {
            assert!(sides(&cubics, bad).is_err());
        }
        assert!(sides(&cubics[..5], incl).is_err());
    }

    #[test]
    fn a_columns_ends_are_found_from_wherever_its_outline_starts() {
        // The column of `drawn_column`, from half way down a side, no flags.
        let round = [(300., 40., 48), (0., 40., 48), (0., 0., 48), (300., 0., 48), (600., 0., 48), (600., 40., 48), (300., 40., 48)];
        let mut o = drawn_column(&[], &[]);
        o.blocks[0] = straight(&round);
        let (a, b, _) = sides(&super::outline_of(&o).unwrap(), &o.blocks[1].points).unwrap();
        let ends = |c: &[Cubic]| (c[0][0].x, c[c.len() - 1][3].x, c[0][0].y);
        let mut both = [ends(&a), ends(&b)];
        both.sort_by(|x, y| x.2.total_cmp(&y.2));
        assert!(both == [(0., 600., 0.), (0., 600., 40.)] || both == [(600., 0., 0.), (600., 0., 40.)], "{both:?}");
        let (made, d) = document(&[design("Digitizer", vec![o], &[], &[])]);
        assert_eq!(d.shapes[0].params.kind, Some(Kind::Satin), "{:?}", made.notes);
    }

    #[test]
    fn a_columns_sides_meet_at_the_tip_of_a_pointed_end() {
        // Straight across at one end, a point at the other; a rung short of it.
        let round = [(0., 0., 48), (400., 0., 16), (600., 20., 48), (400., 40., 16), (0., 40., 48), (0., 0., 48)];
        let slope = |x: f64| if x <= 400. { (0., 40.) } else { ((x - 400.) / 10., 40. - (x - 400.) / 10.) };
        let mut o = drawn_column(&[], &[("Density", 5.0)]);
        o.blocks[0] = straight(&round);
        o.blocks[1] = block("incl", &[(50., 0.), (50., 40.), (500., 10.), (500., 30.)], &[]);
        o.blocks[2] = block("stitches", &across(0., 600., 5., slope), &[]);
        let (a, b, _) = sides(&super::outline_of(&o).unwrap(), &o.blocks[1].points).unwrap();
        for side in [&a, &b] {
            assert!(side[0][0].x.abs() < 1e-6, "{side:?}");
            assert!(side[side.len() - 1][3].dist(P::new(600., 20.)) < 2.0, "{side:?}");
        }
        let (made, d) = document(&[design("Digitizer", vec![o], &[], &[])]);
        assert_eq!(d.shapes[0].params.kind, Some(Kind::Satin), "{:?}", made.notes);
    }

    #[test]
    fn what_isnt_sewn_as_the_file_has_it_stays_its_stitches() {
        let kinds = |o: Object| {
            let (made, d) = document(&[design("Digitizer", vec![o], &[], &[])]);
            (made.notes, d.shapes.iter().map(|s| s.params.kind.unwrap()).collect::<Vec<_>>())
        };
        let whole = drawn_column(&[], &[("Density", 5.0)]);
        assert_eq!(kinds(whole.clone()), (vec![], vec![Kind::Satin]));
        // The middle was taken out, as under another object: 5 mm of it.
        let mut hidden = whole.clone();
        let keep = |p: &P| !(280.0..330.0).contains(&p.x);
        let b = &mut hidden.blocks[2];
        b.points.retain(keep);
        let gap = b.points.iter().position(|p| p.x > 300.).unwrap();
        b.flags = (0..b.points.len()).map(|k| if k == gap { JUMP } else { 0 }).collect();
        let (notes, made) = kinds(hidden);
        assert!(made.iter().all(|k| *k == Kind::Manual) && notes[0].contains("hidden"), "{notes:?}");
        // As under one across the middle of its stitches, end to end.
        let mut half = whole.clone();
        half.blocks[2].points.iter_mut().for_each(|p| p.y = p.y.min(25.));
        assert!(kinds(half).0[0].contains("hidden"));
        // Its stitches lean, though they cover the same.
        let mut lean = whole.clone();
        lean.blocks[2].points.iter_mut().for_each(|p| p.x += if p.y > 20. { 0.4 * p.x.min(600. - p.x).min(100.) } else { 0. });
        let (notes, made) = kinds(lean);
        assert!(made == [Kind::Manual] && notes[0].contains("don't match"), "{notes:?}");
        // There's more than the column in them: another beside it.
        let mut more = whole.clone();
        more.blocks[2].points.extend([P::new(600., 40.), P::new(600., 100.)]);
        more.blocks[2].flags.extend([0, 0]);
        assert_eq!(kinds(more).1, [Kind::Manual]);
        // Nothing was sewn: nothing is made, where it would have been a satin.
        let mut none = whole.clone();
        none.blocks[2] = block("stitches", &[], &[]);
        let made = Made::from_designs(&[design("Digitizer", vec![none.clone()], &[], &[])]);
        assert!(made.items.is_empty() && made.notes[0].contains("no stitches"), "{:?}", made.notes);
        none.blocks.remove(2);
        assert!(Made::from_designs(&[design("Digitizer", vec![none.clone()], &[], &[])]).items.is_empty());
        // Columns that branch: the first has the stitches of them all.
        let mut first = whole;
        first.blocks.push(block("brch", &[(0., 0.), (0., 0.)], &[]));
        let made = Made::from_designs(&[design("Digitizer", vec![first, none], &[], &[])]);
        assert!(matches!(&made.items[..], [(None, i)] if matches!(i[..], [Item::Stitches(_)])));
        assert!(made.notes.len() == 1 && made.notes[0].contains("branch"), "{:?}", made.notes);
    }

    #[test]
    fn an_object_in_two_threads_is_its_stitches_in_both() {
        let mut o = drawn_run(&[]);
        o.threads.push(([200, 0, 0], None));
        o.blocks[2].flags[10] = NEXT_THREAD;
        let (made, d) = document(&[design("Digitizer", vec![o], &[], &[])]);
        assert!(made.notes[0].contains("several threads"), "{:?}", made.notes);
        let colors: Vec<_> = d.shapes.iter().map(|s| (s.params.kind.unwrap(), s.color)).collect();
        assert_eq!(colors, [(Kind::Manual, [10, 20, 30]), (Kind::Manual, [200, 0, 0])]);
    }

    #[test]
    fn a_column_keeps_its_settings_and_sews_between_its_rails() {
        let set = drawn_column(
            &[("SS", 1), ("FE", 1), ("US", 1), ("TC", 0), ("Fill", 0), ("SplitSegments", 1)],
            &[("Density", 5.0), ("Comp", 2.0), ("EdgeWalkInset", 6.0), ("UnderSatinDens", 20.0)],
        );
        let plain = drawn_column(&[("SS", 0), ("ER", 1)], &[("Density", 4.0), ("EdgeWalkInset", 0.0)]);
        let patterned = drawn_column(&[("Fill", 1)], &[]);
        let newer = drawn_column(&[("er", 1), ("Seg", 1)], &[("density", 5.0), ("UI", 7.0), ("UD", 14.0)]);
        let (made, d) = document(&[design("Digitizer", vec![set, plain, patterned, newer], &[], &[])]);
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
        let p = &d.shapes[3].params;
        assert_eq!((p.kind, p.underlay_inset), (Some(Kind::Satin), Some(0.7)));
        assert_eq!(p.underlay_spacing, Some(1.4));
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
        letters[2].threads = vec![([200, 0, 0], None)];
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
        // Part of a letter hidden, or all of them.
        let mut hidden = good();
        hidden[1].blocks[0].points.truncate(3);
        hidden[1].blocks[0].flags.truncate(3);
        cases.push(("hidden", lettered(name, "Ho", hidden, 1)));
        for (why, from) in cases {
            let (made, d) = document(&[from]);
            assert!(made.notes.len() == 1 && made.notes[0].contains(why), "{why}: {:?}", made.notes);
            assert!(d.shapes.iter().all(|s| s.params.kind == Some(Kind::Manual)), "{why}");
            let group = d.group_name(&d.shapes[0].groups[0]).unwrap();
            assert!(group.contains(" in ZZ"), "{group}");
        }
    }

    #[test]
    fn a_font_of_embrilliances_own_isnt_said_to_be_missing() {
        let letters = || vec![letter('H', (0., 0.), (1., 1.), 0)];
        let from = |ints: &[(&str, i32)]| design("MGM", letters(), &[("text", "H"), ("font", "ZZ No Such Font")], ints);
        let (made, d) = document(&[from(&[("SAFont", 1)])]);
        assert!(made.notes[0].contains("can't be added") && !made.notes[0].contains("installed"), "{:?}", made.notes);
        assert_eq!(d.group_name(&d.shapes[0].groups[0]), Some("“H” in ZZ No Such Font"));
        for bx in [&[("expFont", 1)][..], &[("SAFont", 1), ("expFont", 1)], &[]] {
            let (made, _) = document(&[from(bx)]);
            assert!(made.notes[0].contains("isn't installed. Add it"), "{:?}", made.notes);
        }
        // Letters with nothing sewn aren't made into text.
        let name = "ZZTestBeUnsewn";
        font(name);
        let mut bare = letters();
        bare[0].blocks[0] = block("stitches", &[], &[]);
        let made = Made::from_designs(&[lettered(name, "H", bare, 1)]);
        assert!(made.items.is_empty() && made.notes[0].contains("no stitches"), "{:?}", made.notes);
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
                let (made, d) = document(std::slice::from_ref(from));
                let mut count = BTreeMap::new();
                for item in made.items.iter().flat_map(|(_, i)| i) {
                    let kind = match item {
                        Item::Text(_) => "text",
                        Item::Stitches(_) | Item::Named(..) => "stitches",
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
                // Everything it could be made into, kept or not.
                for (k, o) in from.objects.iter().enumerate() {
                    let made = match o.props.text("GenType").to_ascii_lowercase().as_str() {
                        _ if from.props.text("sTyp") != "Digitizer" || sewn(std::slice::from_ref(o)).concat().is_empty() => continue,
                        "run" => run(o),
                        "column" => column(o),
                        _ => continue,
                    };
                    let kind = o.props.text("GenType");
                    let branch = o.blocks.iter().any(|b| b.kind == "brch");
                    match made {
                        Err(why) => println!("  {k} {kind}: {why}"),
                        Ok(s) => {
                            let off = Off::of(&[Item::Shape(s)], std::slice::from_ref(o)).unwrap();
                            let Off { more, less, turned, share } = off;
                            let kept = if branch { "stitches: it branches" } else if drawn_shape(o).is_ok() { "made" } else { "stitches" };
                            println!("  {k} {kind}: {kept}; more {more:.2}, less {less:.2}, turned {turned:.2} mm, share {share:.2}");
                        }
                    }
                }
                if count.contains_key("text") {
                    let items: Vec<Item> = made.items.into_iter().flat_map(|i| i.1).collect();
                    let Off { more, less, share, .. } = Off::of(&items, &from.objects).unwrap();
                    println!("  text: more {more:.2}, less {less:.2} mm, share {share:.2}");
                }
            }
        }
    }
}
