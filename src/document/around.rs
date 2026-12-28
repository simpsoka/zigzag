//! Shapes put around a design: Stitch › Appliqué › Add Appliqué Around (a
//! piece of fabric under it, PE-Design's Applique Wizard, output Add) and
//! Object › Add Shape Around (a band around it to quilt, a patch's edge).
//!
//! A shape put around a design now is *linked* to it ([`LINK`]): it names
//! the objects it's around by a key each keeps ([`KEY`]), and every time the
//! document is read it's drawn again from where they are now, so it follows
//! them when they're moved, reshaped or resized. Its distance, and the gap
//! it leaves around them when they're cut out of it, are kept with it. A
//! shape whose points are moved by hand is unlinked: it's the path it is.
//!
//! Pieces put around a design before shapes were linked keep the design's
//! outline as it was then ([`AROUND`]), as rounded corners are (`paths.rs`)
//! and Distort & Transform's effects (`effects.rs`): for as long as the
//! path data is still what the two draw, the distance can be changed, out
//! or in, and comes out as if it had been that from the start.

use super::effects::{EFFECT, frame_scale, frame_text, nums, same_path};
use super::paths::RESULT_TOL;
use super::{Document, xml_escape};
use crate::bezier::{self, BezPath};
use crate::boolean;
use crate::geom::{Affine, FillRule, IDENTITY, Polyline, affine_inv, affine_mul};
use crate::params::{Kind, Params};
use crate::svg;
use anyhow::{Context, Result, anyhow, bail};
use std::collections::{HashMap, HashSet};

/// Where a piece put around a design keeps its distance:
/// `distance;frame;outline`.
///
/// - The distance, in the frame's units.
/// - The frame, as an effect's (see `effects::EFFECT`): the matrix from
///   the element's coordinates to the design's as it was when the distance
///   was set, so that it's as far on every side, whatever transforms the
///   element is under.
/// - The outline: the design's, as path data in the element's own
///   coordinates.
pub(super) const AROUND: &str = "data-tl-around";

struct Kept {
    by: f64,
    frame: Affine,
    outline: String,
}

impl Kept {
    fn text(&self) -> String {
        format!("{};{};{}", self.by, frame_text(self.frame), self.outline)
    }

    fn read(text: &str) -> Option<Kept> {
        let mut parts = text.splitn(3, ';');
        let (by, frame, outline) = (parts.next()?, parts.next()?, parts.next()?);
        let by = by.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
        let frame = match nums(frame)?[..] {
            [] => IDENTITY,
            [a, b, c, d] => [a, b, c, d, 0.0, 0.0],
            _ => return None,
        };
        affine_inv(frame)?;
        (!outline.trim().is_empty()).then(|| Kept { by, frame, outline: outline.to_string() })
    }

    /// The piece, in the element's coordinates.
    fn path(&self) -> Option<BezPath> {
        let back = affine_inv(self.frame)?;
        let framed = bezier::transform(&bezier::from_svg_d(&self.outline), self.frame);
        let path = bezier::transform(&grown(&framed, self.by), back);
        (!path.is_empty()).then_some(path)
    }
}

/// The distance kept with element `id`, if it has one that still draws its
/// path.
fn kept_in(by_id: &HashMap<&str, roxmltree::Node>, id: &str) -> Option<Kept> {
    let n = *by_id.get(id)?;
    if n.tag_name().name() != "path" {
        return None;
    }
    let kept = Kept::read(n.attribute(AROUND)?)?;
    same_path(n.attribute("d")?, &kept.path()?).then_some(kept)
}

/// Whether an object is sewn: an outline that isn't doesn't count as part
/// of a design.
fn sewn(s: &svg::Shape) -> bool {
    s.params.kind != Some(Kind::Skip) && !s.params.hidden()
}

/// The elements with each key ([`KEY`]): one, unless what had it is in
/// pieces now.
fn keyed<'a>(doc: &'a roxmltree::Document) -> HashMap<&'a str, Vec<&'a str>> {
    let mut out: HashMap<&str, Vec<&str>> = HashMap::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let (Some(keys), Some(id)) = (n.attribute(KEY), n.attribute("id")) {
            keys.split_whitespace().for_each(|k| out.entry(k).or_default().push(id));
        }
    }
    out
}

/// Each of `rings` filled, in one: no holes in a piece of fabric.
fn solid(rings: Vec<Polyline>) -> Vec<Polyline> {
    let each: Vec<(Vec<Polyline>, FillRule)> = rings
        .into_iter()
        .filter(|r| r.len() >= 3)
        .map(|r| (vec![r], FillRule::NonZero))
        .collect();
    boolean::union(&each)
}

/// The outline of a piece reaching `by` units past `outline` all round, its
/// corners rounded and its holes filled.
pub fn grown(outline: &BezPath, by: f64) -> BezPath {
    around_path(outline, by, None)
}

/// A piece put around a design, whose distance can be changed.
#[derive(Clone, Debug)]
pub struct Around {
    pub index: usize,
    /// How far past the design it reaches (design units).
    pub by: f64,
    /// The design's outline (design units), for [`grown`].
    pub outline: BezPath,
    /// A linked shape's gap around the design, cut out of it (design
    /// units); None: filled, the design's area and all.
    pub gap: Option<f64>,
    /// Whether it follows the design ([`LINK`]), rather than keeping the
    /// outline it had when it was put there ([`AROUND`]).
    pub linked: bool,
}

impl Around {
    /// Its outline `by` units past the design, as it would be (design
    /// units).
    pub fn path(&self, by: f64) -> BezPath {
        match self.gap {
            Some(gap) if self.linked => around_path(&self.outline, by, Some(gap)),
            _ => grown(&self.outline, by),
        }
    }
}

/// Where a shape linked to a design keeps what it's around:
/// `keys;distance;gap`, the keys of the objects it's around ([`KEY`]),
/// space apart, then its distance and the gap cut out around them in
/// design units, the gap `-` when it's filled.
pub(super) const LINK: &str = "data-tl-link";

/// What a shape linked to an object knows it by: a name of its own, which
/// stays when the object is renamed, given a stitch type or moved. What an
/// object is made into has its name too: every piece of one erased in two or
/// broken into columns, and one made of several has all of theirs, space
/// apart.
pub(super) const KEY: &str = "data-tl-key";

/// The most a linked shape reaches past its design, or leaves around it,
/// design units (a metre).
const MOST: f64 = 10_000.0;
/// The most shapes around shapes there can be in a chain, each drawn
/// again once the one it follows has been.
pub(super) const DEEPEST: usize = 4;
/// The least there is between a gap and the edge of the shape around it
/// (design units: 0.1 mm).
pub const BAND: f64 = 1.0;

/// What a linked shape is around, and how far.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub keys: Vec<String>,
    /// Design units.
    pub by: f64,
    /// Design units; None: filled.
    pub gap: Option<f64>,
}

impl Link {
    fn text(&self) -> String {
        let n = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0);
        format!("{};{};{}", self.keys.join(" "), n(self.by), self.gap.map_or("-".to_string(), n))
    }

    fn read(text: &str) -> Option<Link> {
        let mut parts = text.split(';');
        let (keys, by, gap) = (parts.next()?, parts.next()?, parts.next()?);
        let keys: Vec<String> = keys.split_whitespace().map(str::to_string).collect();
        let size = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v <= MOST);
        let by = size(by)?;
        let gap = match gap.trim() {
            "-" => None,
            // (None at all: cut right along the design.)
            g => Some(g.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0 && *v < by)?),
        };
        (!keys.is_empty()).then_some(Link { keys, by, gap })
    }
}

/// The values of attribute `name` in `xml`, and where each one is.
fn values_of<'a>(xml: &'a str, name: &str) -> Vec<(std::ops::Range<usize>, &'a str)> {
    let mut out = Vec::new();
    let needle = format!(" {name}=\"");
    let mut from = 0;
    while let Some(at) = xml[from..].find(&needle) {
        let start = from + at + needle.len();
        let Some(len) = xml[start..].find('"') else {
            break;
        };
        out.push((start..start + len, &xml[start..start + len]));
        from = start + len;
    }
    out
}

/// The highest number among the keys in `doc` (`k7`: 7), those only a link
/// still names counted too: an object deleted leaves its key in the link of
/// the shape that was around it, and given to another object, that shape
/// would go and sit around that one.
fn last_key(doc: &roxmltree::Document) -> u64 {
    doc.descendants()
        .flat_map(|n| {
            let named = n.attribute(LINK).and_then(|t| t.split(';').next()).unwrap_or("");
            let own = n.attribute(KEY).unwrap_or("");
            own.split_whitespace().chain(named.split_whitespace())
        })
        .filter_map(|k| k.strip_prefix('k')?.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
}

/// `el`, a text's element written new, with the key `was` it had: retyped,
/// it's the object the shape around it follows still.
pub(super) fn keep_key(el: String, was: Option<&str>) -> String {
    match was {
        // (Its letters are escaped: only its own tag begins so.)
        Some(k) => el.replacen("<text ", &format!("<text {KEY}=\"{}\" ", xml_escape(k)), 1),
        None => el,
    }
}

/// The keys `n` has, as an attribute (and the space before it) for each
/// element made to replace it: what's around it is around those then.
pub(super) fn keys_of(n: roxmltree::Node) -> String {
    n.attribute(KEY).map_or_else(String::new, |k| format!(" {KEY}=\"{}\"", xml_escape(k)))
}

/// Pasted copies (`pieces`, each an element's XML) into a document whose
/// XML is `here`: the objects among them that a shape was put around get
/// keys of their own, and a copied shape follows the copies of its
/// objects. One copied without any of them isn't linked: it would
/// follow the originals, on top of the shape it's a copy of.
pub(super) fn rekey(here: &str, pieces: &mut [String]) {
    if !pieces.iter().any(|x| x.contains(KEY) || x.contains(LINK)) {
        return;
    }
    let mut next = svg::parse_xml(here).map_or(0, |doc| last_key(&doc));
    let mut new: HashMap<String, String> = HashMap::new();
    for x in pieces.iter() {
        for k in values_of(x, KEY).into_iter().flat_map(|(_, keys)| keys.split_whitespace()) {
            if !new.contains_key(k) {
                next += 1;
                new.insert(k.to_string(), format!("k{next}"));
            }
        }
    }
    for x in pieces.iter_mut() {
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for (r, keys) in values_of(x, KEY) {
            let keys: Vec<&str> = keys.split_whitespace().map(|k| new[k].as_str()).collect();
            writes.push((r, keys.join(" ")));
        }
        for (r, v) in values_of(x, LINK) {
            let link = Link::read(v).map(|mut l| {
                l.keys = l.keys.iter().filter_map(|k| new.get(k).cloned()).collect();
                l
            });
            match link.filter(|l| !l.keys.is_empty()) {
                Some(l) => writes.push((r, l.text())),
                // (The attribute, its name and the space before it.)
                None => writes.push((r.start - LINK.len() - 3..r.end + 1, String::new())),
            }
        }
        if !writes.is_empty() {
            *x = super::apply_edits(x, writes);
        }
    }
}

/// The shape reaching `by` units past `outline` all round, its corners
/// rounded, with `gap` units round `outline` cut out of it (None: filled,
/// no holes).
pub fn around_path(outline: &BezPath, by: f64, gap: Option<f64>) -> BezPath {
    let rings = rings_of(outline);
    let out = solid(boolean::offset_round(&rings, FillRule::NonZero, by));
    let rings = match gap {
        Some(gap) if gap < by => {
            let inner = if gap > 0.0 {
                solid(boolean::offset_round(&rings, FillRule::NonZero, gap))
            } else {
                solid(rings)
            };
            boolean::difference(&out, FillRule::NonZero, &inner)
        }
        // (Nothing left between the gap and the edge.)
        Some(_) => Vec::new(),
        None => out,
    };
    bezier::from_rings(&rings, RESULT_TOL)
}

fn rings_of(outline: &BezPath) -> Vec<Polyline> {
    svg::flatten_bez(outline)
        .into_iter()
        .map(|(ring, _)| ring)
        .filter(|r| r.len() >= 3)
        .collect()
}

impl Document {
    /// Stitch › Appliqué › Add Appliqué Around: one appliqué piece under
    /// all of `indices`, reaching `d` units past them, sewn just before the
    /// first of them, whatever order they're sewn in, and in the group
    /// they're part of. The objects stay as they are; the piece follows
    /// them. Returns the new appliqué's index.
    pub fn add_applique_around(&mut self, indices: &[usize], d: f64) -> Result<usize> {
        self.add_shape_around(indices, d, None, Some(Kind::Applique))
    }

    /// Object › Add Shape Around: one shape around all of `indices`,
    /// reaching `d` units past them, linked to them so that it follows
    /// them. With a `gap`, they're cut out of it with that much room round
    /// them, and it's sewn just after the last of them; filled, it's sewn
    /// just before the first, under them. Sewn as `kind` (None: a fill).
    /// Returns the new shape's index.
    pub fn add_shape_around(
        &mut self,
        indices: &[usize],
        d: f64,
        gap: Option<f64>,
        kind: Option<Kind>,
    ) -> Result<usize> {
        if !(d.is_finite() && d > 0.0 && d <= MOST) {
            bail!("the distance must be more than 0");
        }
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g + BAND <= d + 1e-9)) {
            bail!("the gap can't be less than 0, and the distance must be at least 0.1 mm more than it");
        }
        let what = if kind == Some(Kind::Applique) { "an appliqué" } else { "a shape" };
        // (Around a shape that's around something, it follows that one;
        // but not past the deepest chain that's drawn again.)
        if self.chain_depth(indices) >= DEEPEST {
            bail!("too many shapes around shapes: unlink one of them first");
        }
        let indices: Vec<usize> = indices.iter().copied().filter(|&i| i < self.shapes.len()).collect();
        // (And their own outlines, which reach past them, where they're sewn.)
        let uids: HashSet<usize> = self
            .with_outlines(&indices)
            .into_iter()
            .filter_map(|i| self.shapes.get(i).filter(|&s| indices.contains(&i) || sewn(s)))
            .map(|s| s.uid)
            .collect();
        self.sync()?;
        let idx: Vec<usize> =
            (0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect();
        let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else {
            bail!("select the design to put {what} around");
        };
        let keys = self.give_keys(&idx)?;
        let idx: Vec<usize> =
            (0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect();
        let outline = self.outline_of(&idx);
        let path = around_path(&outline, d, gap);
        if path.is_empty() {
            bail!("nothing to put {what} around");
        }
        let link = Link { keys, by: d, gap };
        let color = self.shapes[first].color;
        let name = match kind {
            Some(Kind::Applique) => format!("{}_patch", self.name_of(first)),
            _ => format!("around_{}", self.name_of(first)),
        };
        let before = self.shapes[first].uid;
        let after = self.shapes[last].uid;
        let within = self.group_around(&idx)?;
        let paint = format!(
            "fill=\"#000\" fill-rule=\"evenodd\" stroke=\"none\" {LINK}=\"{}\"",
            xml_escape(&link.text())
        );
        let id = self.insert_shape_in(&path, Some(first), within.as_deref(), &name, &paint, 3)?;
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let at = if gap.is_some() { self.sew_after(&id, after)? } else { self.sew_before(&id, before)? };
        let params = Params { kind, ..Default::default() };
        Self::give_look(&mut self.shapes[at], color, params);
        let uid = self.shapes[at].uid;
        self.sync()?;
        self.shapes
            .iter()
            .position(|s| s.uid == uid)
            .ok_or_else(|| anyhow!("the result has no area"))
    }

    /// The outline of all of `idx`, solid (design units).
    fn outline_of(&self, idx: &[usize]) -> BezPath {
        // (A satin column is what's between its rails: its rungs can reach
        // past them, and its ends are open.)
        let parts: Vec<(Vec<Polyline>, FillRule)> = idx
            .iter()
            .map(|&i| match super::cut::column_outline(&self.shapes[i]) {
                Some(rings) => (rings, FillRule::NonZero),
                None => self.area(i),
            })
            .collect();
        bezier::from_rings(&solid(boolean::union(&parts)), RESULT_TOL)
    }

    /// The keys of the elements of `idx` ([`KEY`]), each given one that
    /// hasn't one yet.
    fn give_keys(&mut self, idx: &[usize]) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let mut seen = HashSet::new();
            idx.iter()
                .map(|&i| self.shapes[i].id.clone())
                .filter(|id| !id.is_empty() && seen.insert(id.clone()))
                .collect()
        };
        let mut keys = Vec::new();
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let keyed = keyed(&doc);
            let mut next = last_key(&doc);
            for id in &ids {
                let n = *by_id.get(id.as_str()).ok_or_else(|| anyhow!("element {id} not found"))?;
                // (One of its own: a key it shares, as a piece of something
                // in pieces, would bring the other pieces along.)
                let had = n.attribute(KEY).unwrap_or("");
                match had.split_whitespace().find(|k| keyed.get(k).is_some_and(|with| with.len() == 1)) {
                    Some(k) => keys.push(k.to_string()),
                    None => {
                        next += 1;
                        let key = format!("k{next}");
                        writes.push(self.key_write(n, &format!("{had} {key}")));
                        keys.push(key);
                    }
                }
            }
        }
        if !writes.is_empty() {
            let map = self.uid_map(&HashMap::new());
            self.xml = super::apply_edits(&self.xml, writes);
            self.import(&map)?;
        }
        Ok(keys)
    }

    /// What to write for element `n` to have `keys` ([`KEY`]).
    fn key_write(&self, n: roxmltree::Node, keys: &str) -> (std::ops::Range<usize>, String) {
        let keys = xml_escape(keys.trim());
        if let Some(a) = n.attributes().find(|a| a.name() == KEY) {
            return (a.range_value(), keys);
        }
        // (Just after the tag's name.)
        let start = n.range().start + 1;
        let at = start
            + self.xml[start..]
                .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                .unwrap_or(0);
        (at..at, format!(" {KEY}=\"{keys}\""))
    }

    /// Have element `to` stand for the elements `from`, and those alone: a
    /// shape around any of them is around it, once they're gone. (In the
    /// file, which is to be read again after.)
    pub(super) fn pass_keys(&mut self, from: &[String], to: &str) -> Result<()> {
        if !self.xml.contains(KEY) {
            return Ok(());
        }
        let write = {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            let n = *by_id.get(to).ok_or_else(|| anyhow!("element {to} not found"))?;
            let mut keys: Vec<&str> = Vec::new();
            for n in from.iter().filter_map(|id| by_id.get(id.as_str())) {
                for k in n.attribute(KEY).unwrap_or("").split_whitespace() {
                    if !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
            (!keys.is_empty() || n.attribute(KEY).is_some()).then(|| self.key_write(n, &keys.join(" ")))
        };
        if let Some(write) = write {
            self.xml = super::apply_edits(&self.xml, vec![write]);
        }
        Ok(())
    }

    /// Whether any shape in it follows a design it was put around.
    pub fn has_links(&self) -> bool {
        self.xml.contains(LINK)
    }

    /// The ids of the elements linked to a design ([`LINK`]).
    pub fn linked_ids(&self) -> HashSet<String> {
        if !self.xml.contains(LINK) {
            return HashSet::new();
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else {
            return HashSet::new();
        };
        doc.descendants()
            .filter(|n| n.attribute(LINK).is_some_and(|t| Link::read(t).is_some()))
            .filter_map(|n| n.attribute("id").map(str::to_string))
            .collect()
    }

    /// For each linked shape among `indices`, the objects it's around (by
    /// index), none when they're all gone.
    pub fn linked_to(&self, indices: &[usize]) -> Vec<(usize, Vec<usize>)> {
        if indices.is_empty() || !self.xml.contains(LINK) {
            return Vec::new();
        }
        let Ok(doc) = svg::parse_xml(&self.xml) else {
            return Vec::new();
        };
        let by_id = super::elements_by_id(&doc);
        let keyed = keyed(&doc);
        indices
            .iter()
            .filter_map(|&i| {
                let id = self.shapes.get(i)?.id.as_str();
                let link = Link::read(by_id.get(id)?.attribute(LINK)?)?;
                Some((i, self.sources(&link, &keyed)))
            })
            .collect()
    }

    /// The objects (by index) a link is around: the parts of the elements
    /// with its keys, an element's outline only where it's sewn.
    fn sources(&self, link: &Link, keyed: &HashMap<&str, Vec<&str>>) -> Vec<usize> {
        let ids: HashSet<&str> =
            link.keys.iter().filter_map(|k| keyed.get(k.as_str())).flatten().copied().collect();
        (0..self.shapes.len())
            .filter(|&i| {
                let s = &self.shapes[i];
                ids.contains(s.id.as_str()) && (s.part == svg::Part::Fill || sewn(s))
            })
            .collect()
    }

    /// How many linked shapes deep the objects at `indices` go: 0 when
    /// none of them follows anything, 1 when one follows its design, 2
    /// when one follows a shape that follows its own, and so on.
    fn chain_depth(&self, indices: &[usize]) -> usize {
        if !self.has_links() {
            return 0;
        }
        let mut depth = 0;
        let mut now: Vec<usize> = indices.to_vec();
        while !now.is_empty() && depth <= DEEPEST {
            let next: Vec<usize> = self.linked_to(&now).into_iter().flat_map(|(_, src)| src).collect();
            if self.linked_to(&now).is_empty() {
                break;
            }
            depth += 1;
            now = next;
        }
        depth
    }

    /// Draw every linked shape again from the design it's around, where
    /// that isn't where it is now. Whether any was.
    pub(super) fn refresh_links(&mut self) -> Result<bool> {
        if !self.xml.contains(LINK) {
            return Ok(false);
        }
        let tree = self.parsed()?;
        let doc = svg::parse_xml(&self.xml).context("parsing document")?;
        let keyed = keyed(&doc);
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for n in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "path") {
            // (One with an effect is drawn from the path it's kept, not
            // this one: as it is, until the effect's taken off.)
            let (Some(text), None, Some(id), Some(d)) =
                (n.attribute(LINK), n.attribute(EFFECT), n.attribute("id"), n.attribute("d"))
            else {
                continue;
            };
            let Some(link) = Link::read(text) else {
                continue;
            };
            let Some(index) = self.shapes.iter().position(|s| s.id == id) else {
                continue;
            };
            let sources: Vec<usize> = self
                .sources(&link, &keyed)
                .into_iter()
                .filter(|&i| self.shapes[i].id != id)
                .collect();
            // (Its design gone, it stays as it last was.)
            if sources.is_empty() {
                continue;
            }
            let path = around_path(&self.outline_of(&sources), link.by, link.gap);
            if path.is_empty() {
                continue;
            }
            let Ok((_, m)) = self.usvg_path(&tree, index) else {
                continue;
            };
            let Some(back) = affine_inv(m) else {
                continue;
            };
            let path = bezier::transform(&path, back);
            if same_path(d, &path) {
                continue;
            }
            if let Some(a) = n.attributes().find(|a| a.name() == "d") {
                writes.push((a.range_value(), xml_escape(&bezier::to_svg_d_to(&path, 3))));
            }
        }
        if writes.is_empty() {
            return Ok(false);
        }
        self.xml = super::apply_edits(&self.xml, writes);
        Ok(true)
    }

    /// Have the linked shapes among `indices` cut out the design they're
    /// around with `gap` units of room (None: filled). Returns how many
    /// there were.
    pub fn set_around_gap(&mut self, indices: &[usize], gap: Option<f64>) -> Result<usize> {
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g <= MOST)) {
            bail!("the gap can't be less than 0");
        }
        self.edit_links(indices, |link| {
            // (Never as far as the edge: something's left between them.)
            // (A gap past the edge takes the edge out with it: see BAND.)
            link.gap = gap.map(|g| g.min(MOST - BAND));
            link.by = link.by.max(link.gap.map_or(0.0, |g| g + BAND));
        })
    }

    /// [`Document::set_around`] and [`Document::set_around_gap`] in one, for
    /// linked shapes: one after the other, a distance less than the gap there
    /// was before would be held to that one.
    pub fn set_around_and_gap(&mut self, indices: &[usize], d: f64, gap: Option<f64>) -> Result<usize> {
        if d.is_nan() || d <= 0.0 {
            bail!("the distance must be more than 0");
        }
        if gap.is_some_and(|g| !(g.is_finite() && g >= 0.0 && g <= MOST)) {
            bail!("the gap can't be less than 0");
        }
        self.edit_links(indices, |link| {
            link.gap = gap.map(|g| g.min(MOST - BAND));
            link.by = d.min(MOST).max(link.gap.map_or(0.0, |g| g + BAND));
        })
    }

    /// Object › Unlink Shape: the linked shapes among `indices` stay where
    /// they are, as ordinary shapes. Returns how many there were.
    pub fn unlink(&mut self, indices: &[usize]) -> Result<usize> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                let Some(n) = by_id.get(id) else {
                    continue;
                };
                if let Some(a) = n.attributes().find(|a| a.name() == LINK)
                    && done.insert(id.to_string())
                {
                    let r = a.range();
                    let space = self.xml[..r.start].ends_with(|c: char| c.is_ascii_whitespace());
                    writes.push((r.start - usize::from(space)..r.end, String::new()));
                }
            }
        }
        if writes.is_empty() {
            return Ok(0);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(done.len())
    }

    /// Change the links of the linked shapes among `indices` with `f`, and
    /// draw them again. Returns how many there were.
    fn edit_links(&mut self, indices: &[usize], f: impl Fn(&mut Link)) -> Result<usize> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                // (While an effect is on it, it isn't redrawn: see
                // refresh_links.)
                let Some(a) = by_id
                    .get(id)
                    .filter(|n| n.attribute(EFFECT).is_none())
                    .and_then(|n| n.attributes().find(|a| a.name() == LINK))
                else {
                    continue;
                };
                let Some(mut link) = Link::read(a.value()) else {
                    continue;
                };
                if !done.insert(id.to_string()) {
                    continue;
                }
                f(&mut link);
                writes.push((a.range_value(), xml_escape(&link.text())));
            }
        }
        if writes.is_empty() {
            return Ok(0);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(done.len())
    }

    /// The innermost group with all of `idx` in it and something else
    /// besides: where what goes with them belongs, among the others there.
    /// None: the top of the file. (Not a live trace nor the letters of a
    /// text, whose objects are their own.)
    pub(super) fn group_around(&self, idx: &[usize]) -> Result<Option<String>> {
        let doc = svg::parse_xml(&self.xml).context("parsing document")?;
        let by_id = super::elements_by_id(&doc);
        let node = |i: &usize| by_id.get(self.shapes[*i].id.as_str()).copied();
        let picked: HashSet<_> = idx.iter().filter_map(node).collect();
        let Some(first) = idx.first().and_then(node) else {
            return Ok(None);
        };
        let up: Vec<roxmltree::Node> = first
            .ancestors()
            .skip(1)
            .take_while(|a| a.is_element() && *a != doc.root_element())
            .collect();
        // (In a <symbol>, say: not a place to draw in.)
        if up.iter().any(|a| a.tag_name().name() != "g") {
            return Ok(None);
        }
        let inside = |a: roxmltree::Node, g: roxmltree::Node| {
            a.range().start >= g.range().start && a.range().end <= g.range().end
        };
        let others: Vec<roxmltree::Node> = (0..self.shapes.len())
            .filter_map(|i| node(&i))
            .filter(|n| !picked.contains(n))
            .collect();
        let traced = |g: &roxmltree::Node| {
            g.ancestors().any(|a| a.attribute("id").is_some_and(|id| self.traces.contains(id)))
        };
        Ok(up
            .into_iter()
            .find(|g| {
                picked.iter().all(|n| inside(*n, *g))
                    && others.iter().any(|n| inside(*n, *g))
                    && !traced(g)
                    && g.attribute("id").is_some_and(|id| !super::lettering::has_type_tokens(id))
            })
            .and_then(|g| g.attribute("id"))
            .map(str::to_string))
    }

    /// The pieces among `indices` that still know the design they were put
    /// around, one for each element: linked ones, and ones that kept the
    /// design's outline as it was.
    pub fn arounds(&self, indices: &[usize]) -> Vec<Around> {
        // (Most documents have none: no need to read the XML to find out.)
        if indices.is_empty() || !(self.xml.contains(AROUND) || self.xml.contains(LINK)) {
            return Vec::new();
        }
        let (Ok(tree), Ok(doc)) = (self.parsed(), svg::parse_xml(&self.xml)) else {
            return Vec::new();
        };
        let by_id = super::elements_by_id(&doc);
        let keyed = keyed(&doc);
        let mut seen = HashSet::new();
        indices
            .iter()
            .filter_map(|&index| {
                let id = self.shapes.get(index)?.id.as_str();
                if !seen.insert(id) {
                    return None;
                }
                let n = *by_id.get(id)?;
                if let Some(link) = n.attribute(LINK).and_then(Link::read) {
                    // (With an effect on it, it's what the effect makes.)
                    if n.attribute(EFFECT).is_some() {
                        return None;
                    }
                    let sources = self.sources(&link, &keyed);
                    if sources.is_empty() {
                        return None;
                    }
                    return Some(Around {
                        index,
                        by: link.by,
                        outline: self.outline_of(&sources),
                        gap: link.gap,
                        linked: true,
                    });
                }
                let kept = kept_in(&by_id, id)?;
                let (_, m) = self.usvg_path(&tree, index).ok()?;
                Some(Around {
                    index,
                    by: kept.by * frame_scale(kept.frame, m),
                    outline: bezier::transform(&bezier::from_svg_d(&kept.outline), m),
                    gap: None,
                    linked: false,
                })
            })
            .collect()
    }

    /// Have the pieces among `indices` that were put around a design reach
    /// `d` units past it. Returns how many there were.
    pub fn set_around(&mut self, indices: &[usize], d: f64) -> Result<usize> {
        if d.is_nan() || d <= 0.0 {
            bail!("the distance must be more than 0");
        }
        // Linked ones: drawn again from their design at the new distance,
        // a gap they leave always less.
        let linked = self.edit_links(indices, |link| {
            // (Never less than its gap and a little: see BAND.)
            link.by = d.min(MOST).max(link.gap.map_or(0.0, |g| g + BAND));
        })?;
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| self.shapes.get(i)).map(|s| s.uid).collect();
        self.sync()?;
        let mut writes: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut done = HashSet::new();
        {
            let tree = self.parsed()?;
            let doc = svg::parse_xml(&self.xml).context("parsing document")?;
            let by_id = super::elements_by_id(&doc);
            for i in self.uid_indices(&uids) {
                let id = self.shapes[i].id.as_str();
                if done.contains(id) {
                    continue;
                }
                let Some(kept) = kept_in(&by_id, id) else {
                    continue;
                };
                let (_, m) = self.usvg_path(&tree, i)?;
                affine_inv(m).ok_or_else(|| anyhow!("the object is squashed flat"))?;
                let now = Kept { by: d, frame: [m[0], m[1], m[2], m[3], 0.0, 0.0], ..kept };
                let path = now.path().ok_or_else(|| anyhow!("nothing left of {id}"))?;
                for (name, value) in [("d", bezier::to_svg_d(&path)), (AROUND, now.text())] {
                    if let Some(a) = by_id[id].attributes().find(|a| a.name() == name) {
                        writes.push((a.range_value(), xml_escape(&value)));
                    }
                }
                done.insert(id.to_string());
            }
        }
        if writes.is_empty() {
            return Ok(linked);
        }
        let map = self.uid_map(&HashMap::new());
        self.xml = super::apply_edits(&self.xml, writes);
        self.import(&map)?;
        Ok(linked + done.len())
    }

    /// The matrix from `group`'s children's coordinates to the root
    /// element's (an identity, for the root's own).
    pub(super) fn within_transform(group: roxmltree::Node) -> Affine {
        let root = group.document().root_element();
        group
            .ancestors()
            .take_while(|a| a.is_element() && *a != root)
            .filter_map(|a| a.attribute("transform").map(super::edit::parse_transform))
            .fold(IDENTITY, |m, t| affine_mul(t, m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::PathOp;
    use crate::document::TextSpec;
    use crate::geom::{Bounds, P};
    use crate::svg::Geometry;

    const ART: &str = r##"<rect id="leaf_fill" x="22" y="22" width="20" height="16" fill="#336699"/>
      <rect id="dot_fill" x="30" y="25" width="5" height="5" fill="#aa0000"/>"##;

    fn doc(body: &str) -> Document {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80mm\" height=\"80mm\" viewBox=\"0 0 80 80\">{body}</svg>"
        );
        Document::from_svg(&svg, "t", None).unwrap()
    }

    fn named(d: &Document, name: &str) -> usize {
        (0..d.shapes.len()).find(|&i| d.name_of(i) == name).unwrap_or_else(|| {
            panic!("no {name} among {:?}", names(d))
        })
    }

    /// In the order they're sewn.
    fn names(d: &Document) -> Vec<String> {
        (0..d.shapes.len()).map(|i| d.name_of(i)).collect()
    }

    fn rings(d: &Document, name: &str) -> Vec<Polyline> {
        match &d.shapes[named(d, name)].geometry {
            Geometry::Fill { rings, .. } => rings.clone(),
            _ => panic!("{name} is a filled shape"),
        }
    }

    fn bounds(d: &Document, name: &str) -> Bounds {
        let mut b = Bounds::empty();
        rings(d, name).iter().flatten().for_each(|&p| b.add(p));
        b
    }

    /// How far `piece` reaches past `name` on each side, mm.
    fn past(d: &Document, piece: &str, name: &str) -> [f64; 4] {
        let (p, n) = (bounds(d, piece), bounds(d, name));
        [n.min.x - p.min.x, n.min.y - p.min.y, p.max.x - n.max.x, p.max.y - n.max.y].map(|v| v / 10.0)
    }

    fn all_near(v: [f64; 4], mm: f64) -> bool {
        v.iter().all(|x| (x - mm).abs() < 0.08)
    }

    fn path_data(d: &Document, name: &str) -> String {
        let id = d.shapes[named(d, name)].id.clone();
        let doc = svg::parse_xml(&d.xml).unwrap();
        let n = doc.descendants().find(|n| n.attribute("id") == Some(id.as_str())).unwrap();
        n.attribute("d").unwrap().to_string()
    }

    fn distance(d: &Document, name: &str) -> Option<f64> {
        d.arounds(&[named(d, name)]).first().map(|a| a.by / 10.0)
    }

    #[test]
    fn an_applique_added_around_a_design_is_one_solid_piece_sewn_before_it() {
        let mut d = doc(ART);
        let leaf = named(&d, "leaf");
        let was = d.shapes[leaf].params.clone();
        let made = d.add_applique_around(&[leaf], 30.0).unwrap();
        assert_eq!(names(&d), ["leaf_patch", "leaf", "dot"]);
        assert_eq!(d.shapes[named(&d, "leaf")].params, was, "the design stays as it was");
        let s = &d.shapes[made];
        assert_eq!((s.params.kind, s.params.step), (Some(Kind::Applique), None));
        assert_eq!(rings(&d, "leaf_patch").len(), 1, "one outline, no holes");
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        assert!(!d.xml.contains(" o="), "already in the file's order: nothing said of it");
        let plan = d.plan();
        assert!(plan.per_shape[made] > 0);
        let at = |name: &str| plan.sew_order.iter().position(|&k| k == named(&d, name)).unwrap();
        assert!(at("leaf_patch") < at("leaf"));
        // Nothing selected, or no distance: nothing made.
        assert!(d.add_applique_around(&[], 30.0).is_err());
        assert!(d.add_applique_around(&[1], 0.0).is_err());
        assert!(d.add_applique_around(&[1], f64::NAN).is_err());
        assert_eq!(d.shapes.len(), 3);
    }

    #[test]
    fn its_distance_goes_out_and_in_and_comes_back_as_it_was() {
        let mut d = doc(ART);
        d.add_applique_around(&[0, 1], 30.0).unwrap();
        let three = path_data(&d, "leaf_patch");
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        for mm in [12.0, 0.5, 7.3, 3.0] {
            let i = named(&d, "leaf_patch");
            assert_eq!(d.set_around(&[i, i + 1], mm * 10.0).unwrap(), 1, "the piece alone");
            assert_eq!(distance(&d, "leaf_patch"), Some(mm));
            assert!(all_near(past(&d, "leaf_patch", "leaf"), mm), "{mm}: {:?}", past(&d, "leaf_patch", "leaf"));
        }
        assert_eq!(path_data(&d, "leaf_patch"), three, "as if it had been 3 mm all along");
        // Through a save.
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert_eq!(distance(&d, "leaf"), None);
        let i = named(&d, "leaf_patch");
        d.set_around(&[i], 50.0).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 5.0));
    }

    /// The distance is from the edge of all of the design: every side of a
    /// shape whose corners turn evenly, and the outline it has of its own.
    #[test]
    fn its_as_far_from_even_corners_and_from_the_designs_own_outline() {
        for n in 5..=12 {
            let points: String = (0..n)
                .map(|k| std::f64::consts::TAU * k as f64 / n as f64)
                .map(|a| format!("{:.3},{:.3} ", 25.0 + 12.0 * a.cos(), 25.0 + 12.0 * a.sin()))
                .collect();
            let mut d = doc(&format!(r##"<polygon id="many_fill" points="{points}" fill="#c00"/>"##));
            d.add_applique_around(&[0], 30.0).unwrap();
            assert!(all_near(past(&d, "many_patch", "many"), 3.0), "{n}: {:?}", past(&d, "many_patch", "many"));
        }
        // An outline 4 mm wide, half of it past the shape.
        let art = |more: &str| format!(r##"<rect id="tile_fill" x="15" y="15" width="20" height="20" fill="#c00" stroke="#00c" stroke-width="4" {more}/>"##);
        for (more, reach) in [("", 5.0), (r#"display="inline""#, 5.0)] {
            let mut d = doc(&art(more));
            assert_eq!(d.shapes.len(), 2);
            d.add_applique_around(&[0], 30.0).unwrap();
            assert!(all_near(past(&d, "tile_patch", "tile"), reach), "{:?}", past(&d, "tile_patch", "tile"));
            assert_eq!(names(&d)[0], "tile_patch", "under both");
        }
        // One that isn't sewn doesn't count.
        let mut d = doc(&art(""));
        d.shapes[1].params.kind = Some(Kind::Skip);
        d.add_applique_around(&[0], 30.0).unwrap();
        assert!(all_near(past(&d, "tile_patch", "tile"), 3.0), "{:?}", past(&d, "tile_patch", "tile"));
    }

    /// A hole the design leaves is filled at any distance.
    #[test]
    fn a_ring_and_two_apart_are_solid_pieces_at_any_distance() {
        let mut d = doc(
            r##"<path id="ring_fill" d="M10 10H40V40H10ZM20 20V30H30V20Z" fill-rule="evenodd" fill="#c00"/>
            <rect id="far_fill" x="50" y="10" width="10" height="10" fill="#06c"/>"##,
        );
        d.add_applique_around(&[0, 1], 10.0).unwrap();
        for (mm, pieces) in [(1.0, 2), (4.0, 2), (6.0, 1), (2.0, 2)] {
            d.set_around(&[named(&d, "ring_patch")], mm * 10.0).unwrap();
            assert_eq!(rings(&d, "ring_patch").len(), pieces, "{mm} mm");
        }
    }

    #[test]
    fn moved_turned_and_sized_it_keeps_its_distance() {
        let mut d = doc(ART);
        d.add_applique_around(&[0], 30.0).unwrap();
        let both = [named(&d, "leaf_patch"), named(&d, "leaf")];
        d.transform(&both, [1.0, 0.0, 0.0, 1.0, 55.0, -20.0]).unwrap();
        d.transform(&both, [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Twice the size, or pulled wide: still 3 mm on every side.
        d.transform(&both, [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0));
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        d.transform(&both, [1.5, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap();
        d.set_around(&both, 40.0).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 4.0), "{:?}", past(&d, "leaf_patch", "leaf"));
    }

    #[test]
    fn a_piece_shaped_by_hand_is_the_path_it_is() {
        let mut d = doc(ART);
        let i = d.add_applique_around(&[0], 30.0).unwrap();
        // An effect on it: no distance while it has one.
        let e = crate::distort::Kind::Roughen.default_effect();
        d.set_effect(&[i], &e, crate::document::Across::Each).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), None);
        assert_eq!(d.set_around(&[i], 50.0).unwrap(), 0);
        d.remove_effect(&[i]).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), Some(3.0), "its own outline again");
        // A point moved: it's not the design's any more.
        let mut path = d.edit_path(i).unwrap();
        path[0].anchors[0].p.x += 20.0;
        d.set_path(i, &path).unwrap();
        assert_eq!(distance(&d, "leaf_patch"), None);
        assert!(!d.xml.contains(LINK));
        assert_eq!(d.set_around(&[i], 50.0).unwrap(), 0);
    }

    /// Put in another order than its file's, a design has its piece just
    /// before it all the same, not last, over it.
    #[test]
    fn in_a_design_put_in_order_by_hand_the_piece_goes_under_it() {
        let mut d = doc(&format!("{ART}<rect id=\"back_fill\" x=\"5\" y=\"5\" width=\"70\" height=\"70\" fill=\"#eee\"/>"));
        let last = d.shapes.pop().unwrap();
        d.shapes.insert(0, last);
        d.sync().unwrap();
        assert_eq!(names(&d), ["back", "leaf", "dot"]);
        d.add_applique_around(&[1, 2], 30.0).unwrap();
        let order = ["back", "leaf_patch", "leaf", "dot"];
        assert_eq!(names(&d), order);
        let again = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(names(&again), order);
        let plan = again.plan();
        let at = |i: usize| plan.sew_order.iter().position(|&k| k == i).unwrap();
        assert!(at(0) < at(1) && at(1) < at(2) && at(1) < at(3), "{:?}", plan.sew_order);
    }

    /// A design in one layer with its background: the piece goes between
    /// them, not under both.
    #[test]
    fn in_a_layer_the_piece_goes_between_its_background_and_the_design() {
        let art = r##"<g id="layer1" transform="translate(5 3) rotate(90 20 20) scale(0.5)" stroke="none">
            <rect id="back_fill" x="0" y="0" width="60" height="60" fill="#eee"/>
            <g id="flower"><rect id="leaf_fill" x="20" y="20" width="20" height="16" fill="#336699"/>
              <rect id="dot_fill" x="26" y="25" width="5" height="5" fill="#aa0000"/></g></g>"##;
        let mut d = doc(art);
        let groups = |d: &Document, name: &str| d.shapes[named(d, name)].groups.clone();
        // (The element it's in, layers too: those aren't an object's groups.)
        let parent = |d: &Document, name: &str| {
            let doc = svg::parse_xml(&d.xml).unwrap();
            let id = d.shapes[named(d, name)].id.as_str();
            let n = doc.descendants().find(|n| n.attribute("id") == Some(id)).unwrap();
            let up = n.ancestors().skip(1).filter_map(|a| a.attribute("id"));
            up.map(str::to_string).find(|g| !g.starts_with("tl-drawing"))
        };
        // The whole flower: beside its group. Part of it: in it.
        for (picked, within, beside) in [(vec![1, 2], "layer1", "back"), (vec![1], "flower", "leaf")] {
            let mut d2 = d.clone();
            d2.add_applique_around(&picked, 30.0).unwrap();
            let want = ["back", "leaf_patch", "leaf", "dot"];
            assert_eq!(names(&d2), want);
            assert_eq!(parent(&d2, "leaf_patch").as_deref(), Some(within));
            assert_eq!(groups(&d2, "leaf_patch"), groups(&d2, beside));
            assert!(all_near(past(&d2, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d2, "leaf_patch", "leaf"));
            assert_eq!(distance(&d2, "leaf_patch"), Some(3.0));
            let again = Document::from_svg(&d2.to_svg().unwrap(), "t", None).unwrap();
            assert_eq!(names(&again), want, "in the file's own order too");
        }
        // Everything there is: outside the layer.
        d.add_applique_around(&[0, 1, 2], 30.0).unwrap();
        assert_eq!(names(&d), ["back_patch", "back", "leaf", "dot"]);
        assert_eq!(parent(&d, "back_patch"), None);
    }

    /// A shape linked to a design follows it: moved, resized or reshaped
    /// alone, the design has its shape around it again, as far all round.
    #[test]
    fn a_linked_shape_follows_its_design_moved_alone() {
        let mut d = doc(ART);
        d.add_applique_around(&[0], 30.0).unwrap();
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 120.0, 40.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.5, 0.0, 0.0, 0.5, 0.0, 0.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // A point of the design moved by hand.
        let leaf = named(&d, "leaf");
        let mut path = d.edit_path(leaf).unwrap();
        for a in &mut path[0].anchors {
            a.p.x += 40.0;
        }
        d.set_path(leaf, &path).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Moved alone, it goes back round the design: it's drawn from it.
        let patch = named(&d, "leaf_patch");
        d.transform(&[patch], [1.0, 0.0, 0.0, 1.0, -200.0, 0.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
        // Through a save, and the design renamed by a new stitch type.
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let leaf = named(&d, "leaf");
        d.shapes[leaf].params.kind = Some(Kind::Satin);
        d.sync().unwrap();
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 0.0, 90.0]).unwrap();
        assert!(all_near(past(&d, "leaf_patch", "leaf"), 3.0), "{:?}", past(&d, "leaf_patch", "leaf"));
    }

    /// A shape around a design with the design cut out: a band with a gap
    /// round it, sewn after it.
    #[test]
    fn a_shape_around_with_the_design_cut_out_is_a_band_sewn_after_it() {
        let mut d = doc(ART);
        let made = d.add_shape_around(&[0], 50.0, Some(20.0), None).unwrap();
        assert_eq!(names(&d), ["leaf", "around_leaf", "dot"]);
        assert_ne!(d.shapes[made].params.kind, Some(Kind::Applique), "an ordinary fill");
        assert_eq!(rings(&d, "around_leaf").len(), 2, "an outline and a hole");
        assert!(all_near(past(&d, "around_leaf", "leaf"), 5.0), "{:?}", past(&d, "around_leaf", "leaf"));
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap, a.linked), (50.0, Some(20.0), true));
        // The hole is 2 mm out from the leaf.
        let hole = &rings(&d, "around_leaf")[1];
        let mut b = Bounds::empty();
        hole.iter().for_each(|&p| b.add(p));
        let n = bounds(&d, "leaf");
        assert!(((n.min.x - b.min.x) / 10.0 - 2.0).abs() < 0.08, "{:?} {:?}", b, n);
        // Filled, then cut out again; a gap past the edge takes it out.
        let i = named(&d, "around_leaf");
        assert_eq!(d.set_around_gap(&[i], None).unwrap(), 1);
        assert_eq!(rings(&d, "around_leaf").len(), 1);
        d.set_around_gap(&[i], Some(80.0)).unwrap();
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap), (81.0, Some(80.0)));
        assert_eq!(rings(&d, "around_leaf").len(), 2);
        // The distance down to it: it stays 0.1 mm past it.
        d.set_around(&[i], 10.0).unwrap();
        let a = &d.arounds(&[named(&d, "around_leaf")])[0];
        assert_eq!((a.by, a.gap), (81.0, Some(80.0)));
        d.set_around_gap(&[i], Some(20.0)).unwrap();
        d.set_around(&[i], 50.0).unwrap();
        // A gap less than 0.1 mm from the distance, or below 0: nothing made.
        assert!(d.add_shape_around(&[2], 30.0, Some(29.5), None).is_err());
        assert!(d.add_shape_around(&[2], 30.0, Some(-1.0), None).is_err());
        assert!(d.add_shape_around(&[2], f64::INFINITY, None, None).is_err());
        // Around a shape that's around something: it follows that one.
        let outer = d.add_shape_around(&[named(&d, "around_leaf")], 30.0, None, Some(Kind::Applique)).unwrap();
        let s = named(&d, "around_leaf");
        let outer = named(&d, "around_leaf_patch");
        assert_eq!(d.linked_to(&[outer]), [(outer, vec![s])]);
    }

    #[test]
    fn unlinked_or_with_its_design_gone_it_stays_as_it_was() {
        let mut d = doc(ART);
        d.add_shape_around(&[0, 1], 30.0, Some(10.0), None).unwrap();
        let was = bounds(&d, "around_leaf");
        // Its design deleted: it stays where it was.
        let mut gone = d.clone();
        gone.delete_many(&[named(&gone, "leaf"), named(&gone, "dot")]).unwrap();
        let b = bounds(&gone, "around_leaf");
        assert!((b.min.x - was.min.x).abs() < 0.1 && (b.max.y - was.max.y).abs() < 0.1);
        assert!(gone.arounds(&[named(&gone, "around_leaf")]).is_empty());
        assert_eq!(gone.linked_to(&[named(&gone, "around_leaf")]), [(named(&gone, "around_leaf"), vec![])]);
        // Unlinked, the design moves without it.
        let i = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[i]), [(i, vec![named(&d, "leaf"), named(&d, "dot")])]);
        assert_eq!(d.unlink(&[i]).unwrap(), 1);
        assert!(d.linked_ids().is_empty());
        let both = [named(&d, "leaf"), named(&d, "dot")];
        d.transform(&both, [1.0, 0.0, 0.0, 1.0, 100.0, 0.0]).unwrap();
        let b = bounds(&d, "around_leaf");
        assert!((b.min.x - was.min.x).abs() < 0.1, "stayed where it was");
        assert_eq!(rings(&d, "around_leaf").len(), 2, "with its hole");
    }

    #[test]
    fn copied_with_its_design_it_follows_the_copy_and_alone_it_isnt_linked() {
        let mut d = doc(ART);
        let shape = d.add_shape_around(&[0], 30.0, Some(10.0), None).unwrap();
        let leaf = named(&d, "leaf");
        let copies = d.duplicate(&[leaf, shape], P::new(300.0, 0.0)).unwrap();
        assert_eq!(copies.len(), 2);
        assert_eq!(d.linked_ids().len(), 2);
        let (copy_leaf, copy_shape) = (copies[0].min(copies[1]), copies[0].max(copies[1]));
        let (copy_leaf, copy_shape) = if d.linked_to(&[copy_leaf]).is_empty() {
            (copy_leaf, copy_shape)
        } else {
            (copy_shape, copy_leaf)
        };
        assert_eq!(d.linked_to(&[copy_shape]), [(copy_shape, vec![copy_leaf])]);
        let shape = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[shape]), [(shape, vec![named(&d, "leaf")])]);
        // The shape alone: a copy that stays where it's put.
        let n = d.linked_ids().len();
        let alone = d.duplicate(&[shape], P::new(0.0, 300.0)).unwrap();
        assert_eq!(d.linked_ids().len(), n);
        assert!(d.linked_to(&alone).is_empty());
    }

    /// An appliqué around a shape that's around the design: moved, the
    /// design takes both with it, each as far from the one inside it.
    #[test]
    fn a_chain_of_shapes_around_shapes_follows_the_design() {
        let mut d = doc(ART);
        let shape = d.add_shape_around(&[0], 30.0, None, None).unwrap();
        d.add_shape_around(&[shape], 20.0, None, Some(Kind::Applique)).unwrap();
        let x = |d: &Document, name: &str| bounds(d, name).min.x;
        let was = (x(&d, "leaf"), x(&d, "around_leaf"), x(&d, "around_leaf_patch"));
        assert!((was.0 - was.1 - 30.0).abs() < 0.5 && (was.1 - was.2 - 20.0).abs() < 0.5, "{was:?}");
        let leaf = named(&d, "leaf");
        d.transform(&[leaf], [1.0, 0.0, 0.0, 1.0, 100.0, 0.0]).unwrap();
        let now = (x(&d, "leaf"), x(&d, "around_leaf"), x(&d, "around_leaf_patch"));
        assert!((now.0 - was.0 - 100.0).abs() < 0.5, "{now:?}");
        assert!((now.1 - was.1 - 100.0).abs() < 0.5 && (now.2 - was.2 - 100.0).abs() < 0.5, "{now:?} {was:?}");
        // Too deep a chain: refused.
        let mut last = named(&d, "around_leaf_patch");
        for _ in 0..DEEPEST - 2 {
            last = d.add_shape_around(&[last], 10.0, None, None).unwrap();
        }
        assert!(d.add_shape_around(&[last], 10.0, None, None).is_err());
    }

    /// An object that's gone leaves its key in the link of the shape that was
    /// around it: the next object to get one gets another, or that shape
    /// would go to it.
    #[test]
    fn a_shape_whose_design_is_gone_doesnt_go_to_the_next_one() {
        let mut d = doc(ART);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let was = bounds(&d, "around_leaf");
        d.delete_many(&[named(&d, "leaf")]).unwrap();
        let mut pasted = d.clone();
        d.add_shape_around(&[named(&d, "dot")], 20.0, None, None).unwrap();
        let stayed = |d: &Document| {
            let b = bounds(d, "around_leaf");
            (b.min.x - was.min.x).abs() < 0.1 && (b.max.x - was.max.x).abs() < 0.1
        };
        assert!(stayed(&d), "{:?} {was:?}", bounds(&d, "around_leaf"));
        let i = named(&d, "around_leaf");
        assert_eq!(d.linked_to(&[i]), [(i, vec![])]);
        // Nor to an object pasted from another document, with a key there.
        let mut other = doc(r##"<rect id="star_fill" x="5" y="5" width="6" height="6" fill="#00aa00"/>"##);
        other.add_shape_around(&[0], 20.0, None, None).unwrap();
        let star = other.copy(&[named(&other, "star")]).unwrap();
        pasted.paste(&star, P::new(0.0, 0.0)).unwrap();
        assert!(stayed(&pasted), "{:?} {was:?}", bounds(&pasted, "around_leaf"));
    }

    /// Lettering retyped, resized or bent has its shape around it still, as
    /// it's typed and in a file that's read whole each time.
    #[test]
    fn a_shape_around_lettering_follows_it_retyped() {
        for style in ["", "<style>.z{fill:#000}</style>"] {
            let mut d = doc(style);
            let spec = TextSpec { text: "Ann".into(), size_mm: 10.0, ..Default::default() };
            let text = d.add_lettering(&spec, (40.0, 40.0)).unwrap();
            d.add_applique_around(&[text], 30.0).unwrap();
            let snug = |d: &Document, what: &str| {
                let p = past(d, "text_Ann_patch", "text_Ann");
                assert!(p.iter().all(|v| (v - 3.0).abs() < 0.3), "{what}: {p:?}");
                assert_eq!(distance(d, "text_Ann_patch"), Some(3.0), "{what}");
            };
            snug(&d, "as added");
            for (text, arc_mm) in [("Annabel", 0.0), ("A <text & more", 0.0), ("Annabel", 40.0), ("Bo", 0.0)] {
                let i = named(&d, "text_Ann");
                let mut spec = d.lettering(i).unwrap();
                (spec.text, spec.arc_mm) = (text.into(), arc_mm);
                d.set_lettering(i, &spec).unwrap();
                snug(&d, text);
            }
            let i = named(&d, "text_Ann");
            d.transform(&[i], [1.5, 0.0, 0.0, 1.5, 0.0, 0.0]).unwrap();
            snug(&d, "resized");
        }
    }

    /// The bounds of all but `piece`, which it's `mm` past on every side.
    fn snug(d: &Document, piece: &str, mm: f64, what: &str) {
        let mut n = Bounds::empty();
        for i in (0..d.shapes.len()).filter(|&i| d.name_of(i) != piece) {
            let rings = super::super::cut::column_outline(&d.shapes[i]).unwrap_or_else(|| d.area(i).0);
            rings.iter().flatten().for_each(|&p| n.add(p));
        }
        let p = bounds(d, piece);
        let past = [n.min.x - p.min.x, n.min.y - p.min.y, p.max.x - n.max.x, p.max.y - n.max.y].map(|v| v / 10.0);
        assert!(past.iter().all(|v| (v - mm).abs() < 0.2), "{what}: {past:?}");
    }

    /// After an edit to what `piece` is around: as far past what there is
    /// now as it was, still when one end of that's moved away, and in a
    /// file saved and opened.
    fn still_around(d: &Document, piece: &str, mm: f64, what: &str) {
        assert_eq!(distance(d, piece), Some(mm), "{what}");
        snug(d, piece, mm, what);
        let i = named(d, piece);
        let around = d.linked_to(&[i]).remove(0).1;
        assert_eq!(around.len(), d.shapes.len() - 1, "{what}: {around:?} of {:?}", names(d));
        for &j in &around {
            let mut moved = d.clone();
            moved.transform(&[j], [1.0, 0.0, 0.0, 1.0, 150.0, 40.0]).unwrap();
            snug(&moved, piece, mm, &format!("{what}, {} moved", d.name_of(j)));
        }
        let again = Document::from_svg(&d.clone().to_svg().unwrap(), "t", None).unwrap();
        snug(&again, piece, mm, &format!("{what}, opened again"));
        assert_eq!(again.linked_to(&[named(&again, piece)])[0].1.len(), around.len(), "{what}, opened again");
    }

    fn band(x: f64) -> Polyline {
        vec![P::new(x - 5.0, -900.0), P::new(x + 5.0, -900.0), P::new(x + 5.0, 900.0), P::new(x - 5.0, 900.0)]
    }

    const LEAF: &str = r##"<rect id="leaf_fill" x="22" y="22" width="30" height="8" fill="#336699"/>"##;

    /// Erased in two, a shape's pieces have what was around it around them
    /// both; a line's and a satin column's too, and the Knife's.
    #[test]
    fn a_shape_around_one_erased_in_two_is_around_both() {
        let line = r##"<path id="leaf_run" d="M20 40H60" fill="none" stroke="#336699" stroke-width="0.4"/>"##;
        let column = r##"<path id="leaf_satin_rails=1/2" d="M20 20H60M20 26H60M30 17V29M50 17V29" fill="none" stroke="#336699" stroke-width="0.2"/>"##;
        for (what, body) in [("a fill", LEAF), ("a line", line), ("a column", column)] {
            let mut d = doc(body);
            d.add_shape_around(&[0], 30.0, None, None).unwrap();
            snug(&d, "around_leaf", 3.0, what);
            let leaf = named(&d, "leaf");
            let mid = d.shapes.iter().find_map(|s| match &s.geometry {
                Geometry::Stroke { lines, .. } => Some((lines[0].0[0].x + lines[0].0.last().unwrap().x) / 2.0),
                _ => None,
            });
            let x = mid.unwrap_or_else(|| bounds(&d, "leaf").center().x);
            let band = band(x);
            let under = |p: P| (p.x - x).abs() <= 5.0;
            let mut cut = d.clone();
            let out = d.erase(&[leaf], &[band], &under, 5.0).unwrap();
            // (A running stitch with a gap in it is one object still.)
            let n = if what == "a line" { 1 } else { 2 };
            assert_eq!((out.objects.len(), d.shapes.len()), (n, n + 1), "{what}: {:?}", names(&d));
            still_around(&d, "around_leaf", 3.0, what);
            if what == "a fill" {
                cut.knife(&[leaf], &[P::new(x, -900.0), P::new(x, 900.0)]).unwrap();
                still_around(&cut, "around_leaf", 3.0, "the Knife");
            }
        }
    }

    /// Broken into columns, its outline an object of its own by then: around
    /// all of it, and no further out for the columns' rungs.
    #[test]
    fn a_shape_around_a_satin_broken_into_columns_is_around_them() {
        let bent = r##"<path id="leaf_satin" d="M10 10H60V19H19V60H10Z" fill="#336699"/>"##;
        let plain = LEAF.replace("leaf_fill", "leaf_satin");
        let outlined = plain.replace("/>", " stroke=\"#aa0000\" stroke-width=\"1\"/>");
        for (what, body) in [("bent", bent), ("plain", &plain), ("outlined", &outlined)] {
            let mut d = doc(body);
            d.add_shape_around(&[0], 30.0, None, None).unwrap();
            let was = bounds(&d, "around_leaf");
            let made = d.break_into_columns(&[named(&d, "leaf")]).unwrap();
            assert!(!made.is_empty());
            let now = bounds(&d, "around_leaf");
            let off = (now.min - was.min).len().max((now.max - was.max).len());
            assert!(off < 1.5, "{what}: {was:?} {now:?}");
            still_around(&d, "around_leaf", 3.0, what);
        }
    }

    /// Lettering made outlines, whole or a shape for each letter.
    #[test]
    fn a_shape_around_lettering_is_around_its_outlines() {
        let mut d = doc("");
        let spec = TextSpec { text: "Ann".into(), size_mm: 10.0, ..Default::default() };
        let text = d.add_lettering(&spec, (40.0, 40.0)).unwrap();
        d.add_applique_around(&[text], 30.0).unwrap();
        let mut whole = d.clone();
        whole.expand_lettering(named(&d, "text_Ann")).unwrap();
        assert_eq!(whole.shapes.len(), 2);
        still_around(&whole, "text_Ann_patch", 3.0, "whole");
        d.separate_letters(named(&d, "text_Ann")).unwrap();
        assert_eq!(d.shapes.len(), 4);
        still_around(&d, "text_Ann_patch", 3.0, "by letter");
    }

    /// United, shapes have what was around any one of them around what
    /// they've become; and in two again, around both parts of that. A shape
    /// taken away from another leaves what was around it where it was.
    #[test]
    fn a_shape_around_one_united_with_another_is_around_the_result() {
        let two = format!(r##"{LEAF}<rect id="dot_fill" x="48" y="20" width="12" height="14" fill="#aa0000"/>"##);
        let mut d = doc(&two);
        d.add_shape_around(&[named(&d, "leaf")], 30.0, None, None).unwrap();
        d.add_shape_around(&[named(&d, "dot")], 20.0, None, None).unwrap();
        let minus = d.clone();
        let of = |d: &Document| [named(d, "leaf"), named(d, "dot")];
        d.pathfinder(&of(&d), PathOp::Unite).unwrap();
        let one = d.linked_to(&[named(&d, "around_leaf"), named(&d, "around_dot")]);
        assert_eq!(one[0].1, one[1].1, "both around the one");
        for (piece, other, mm) in [("around_leaf", "around_dot", 3.0), ("around_dot", "around_leaf", 2.0)] {
            let mut d = d.clone();
            d.delete_many(&[named(&d, other)]).unwrap();
            still_around(&d, piece, mm, "united");
            let i = (0..2).find(|&i| d.name_of(i) != piece).unwrap();
            let x = bounds(&d, &d.name_of(i)).center().x;
            d.erase(&[i], &[band(x)], &|_| false, 5.0).unwrap();
            assert_eq!(d.shapes.len(), 3);
            still_around(&d, piece, mm, "united, then in two");
        }
        for (op, left, gone, mm) in [
            (PathOp::MinusFront, "around_leaf", "around_dot", 3.0),
            (PathOp::MinusBack, "around_dot", "around_leaf", 2.0),
        ] {
            let mut d = minus.clone();
            let was = bounds(&d, gone);
            d.pathfinder(&of(&d), op).unwrap();
            assert!(d.linked_to(&[named(&d, gone)])[0].1.is_empty(), "{op:?}");
            assert!((bounds(&d, gone).min - was.min).len() < 0.1, "{op:?}");
            d.delete_many(&[named(&d, gone)]).unwrap();
            still_around(&d, left, mm, &format!("{op:?}"));
        }
    }

    /// United with what's around it, a design is one plain shape, that
    /// follows nothing.
    #[test]
    fn a_design_united_with_the_shape_around_it_follows_nothing() {
        let mut d = doc(LEAF);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let was = bounds(&d, "around_leaf");
        let i = d.pathfinder(&[0, 1], PathOp::Unite).unwrap();
        assert_eq!((d.shapes.len(), d.has_links()), (1, false));
        let name = d.name_of(i);
        assert!((bounds(&d, &name).min - was.min).len() < 0.1);
        d.transform(&[i], [1.0, 0.0, 0.0, 1.0, 50.0, 0.0]).unwrap();
        assert!((bounds(&d, &name).max.x - was.max.x - 50.0).abs() < 0.1);
    }

    /// A shape put around one piece alone follows that one, not the others
    /// it was in one with; copied with its shape, a piece has the copy
    /// around it.
    #[test]
    fn a_shape_around_one_piece_leaves_the_others() {
        let mut d = doc(LEAF);
        d.add_shape_around(&[0], 30.0, None, None).unwrap();
        let x = bounds(&d, "leaf").center().x;
        let left = d.erase(&[named(&d, "leaf")], &[band(x)], &|_| false, 5.0).unwrap().objects[0];
        let id = d.shapes[left].id.clone();
        let made = d.add_shape_around(&[left], 10.0, None, None).unwrap();
        let at = |d: &Document| d.shapes.iter().position(|s| s.id == id).unwrap();
        assert_eq!(d.linked_to(&[made])[0].1, [at(&d)]);
        assert_eq!(d.linked_to(&[named(&d, "around_leaf")])[0].1.len(), 2, "the first around both still");
        let copied = d.copy(&[made, at(&d)]).unwrap();
        let mut other = doc("");
        other.paste(&copied, P::new(0.0, 0.0)).unwrap();
        let i = (0..2).find(|&i| !other.linked_to(&[i]).is_empty()).unwrap();
        assert_eq!(other.linked_to(&[i])[0].1, [1 - i]);
    }

    /// A linked shape in two parts made an object of each: each is its part,
    /// not all of it over again.
    #[test]
    fn a_linked_shape_taken_apart_is_its_parts() {
        let mut d = doc(r##"<rect id="leaf_fill" x="10" y="10" width="10" height="8" fill="#336699"/>
          <rect id="dot_fill" x="60" y="60" width="5" height="5" fill="#aa0000"/>"##);
        let i = d.add_shape_around(&[0, 1], 20.0, None, None).unwrap();
        let whole = bounds(&d, &d.name_of(i));
        let (parts, _) = d.release_compound(&[i]).unwrap();
        assert_eq!((parts.len(), d.has_links()), (2, false));
        for i in parts {
            assert!(bounds(&d, &d.name_of(i)).width() < whole.width() / 2.0);
        }
    }

    /// The distance and the gap set together, both less than the gap there
    /// was: each is what was asked for.
    #[test]
    fn a_distance_and_a_gap_set_together_are_both_as_asked() {
        let mut d = doc(ART);
        d.add_shape_around(&[0], 100.0, Some(80.0), None).unwrap();
        let sizes = |d: &Document| {
            let a = &d.arounds(&[named(d, "around_leaf")])[0];
            (a.by, a.gap)
        };
        let i = named(&d, "around_leaf");
        assert_eq!(d.set_around_and_gap(&[i], 30.0, Some(10.0)).unwrap(), 1);
        assert_eq!(sizes(&d), (30.0, Some(10.0)));
        // (A gap past it still takes it out.)
        d.set_around_and_gap(&[named(&d, "around_leaf")], 30.0, Some(50.0)).unwrap();
        assert_eq!(sizes(&d), (51.0, Some(50.0)));
        d.set_around_and_gap(&[named(&d, "around_leaf")], 20.0, None).unwrap();
        assert_eq!(sizes(&d), (20.0, None));
    }

    /// No gap at all: cut right along the design, and so when it's opened
    /// again; and 0.1 mm past it is as close as its edge can come.
    #[test]
    fn with_no_gap_its_cut_along_the_design_and_reopened_so() {
        let mut d = doc(ART);
        assert!(d.add_shape_around(&[0], 0.5, Some(0.0), None).is_err());
        d.add_shape_around(&[0], 1.0, Some(0.0), None).unwrap();
        assert_eq!(rings(&d, "around_leaf").len(), 2, "an outline and a hole");
        let again = Document::from_svg(&d.xml, "t", None).unwrap();
        let a = &again.arounds(&[named(&again, "around_leaf")])[0];
        assert_eq!((a.by, a.gap, a.linked), (1.0, Some(0.0), true));
        assert!(all_near(past(&again, "around_leaf", "leaf"), 0.1), "{:?}", past(&again, "around_leaf", "leaf"));
    }
}
