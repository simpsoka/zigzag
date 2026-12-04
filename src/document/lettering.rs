//! Lettering objects: text typed in the studio, set in a system font, straight
//! or on an arc, and editable later. Stored as an ordinary SVG `<text>` (so
//! Illustrator shows real, editable text) with its settings in a
//! `data-tl-lettering` attribute.

use super::{Document, xml_escape};
use crate::geom::{Affine, P, affine_inv, affine_mul};
use crate::params::Kind;
use crate::svg::{self, Geometry, PX_TO_UNITS};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::{HashMap, HashSet};

/// Lettering settings by element id, each with the document revision and
/// the shape's color and stitch type they were read for. Shared by a
/// document's copies (undo steps), like its parsed tree.
pub(crate) type SpecMemo =
    std::sync::Arc<std::sync::Mutex<HashMap<String, (u64, [u8; 3], Kind, TextSpec)>>>;

/// Where the lines of a text object line up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

impl Align {
    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        }
    }
    pub fn parse(s: &str) -> Option<Align> {
        match s {
            "left" | "start" => Some(Align::Left),
            "center" | "middle" => Some(Align::Center),
            "right" | "end" => Some(Align::Right),
            _ => None,
        }
    }
    fn anchor(self) -> &'static str {
        match self {
            Align::Left => "start",
            Align::Center => "middle",
            Align::Right => "end",
        }
    }
}

/// Letter case applied when the text is set (the typed text is kept).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Case {
    #[default]
    AsTyped,
    Upper,
    Lower,
    Title,
}

impl Case {
    pub fn name(self) -> &'static str {
        match self {
            Case::AsTyped => "as",
            Case::Upper => "upper",
            Case::Lower => "lower",
            Case::Title => "title",
        }
    }
    pub fn parse(s: &str) -> Option<Case> {
        match s {
            "as" | "typed" => Some(Case::AsTyped),
            "upper" => Some(Case::Upper),
            "lower" => Some(Case::Lower),
            "title" => Some(Case::Title),
            _ => None,
        }
    }
    pub fn apply(self, s: &str) -> String {
        match self {
            Case::AsTyped => s.to_string(),
            Case::Upper => s.to_uppercase(),
            Case::Lower => s.to_lowercase(),
            Case::Title => s
                .split(' ')
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        Some(f) => {
                            f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

/// On a text's baseline that's only part of its path: the whole of it.
const WHOLE_PATH: &str = "data-tl-path";

/// A text object's settings: Illustrator's Character and Paragraph panels,
/// the parts that matter for stitching, plus the baseline (straight, an
/// arc, or along a path you drew) and the stitch type.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpec {
    /// The text; newlines make lines.
    pub text: String,
    pub font: String,
    /// Height of capital letters, mm.
    pub size_mm: f64,
    /// Extra space between letters, mm (tracking).
    pub spacing_mm: f64,
    /// Baseline arc radius in mm: 0 = straight, > 0 arcs over the top (badge
    /// top), < 0 curves along the bottom.
    pub arc_mm: f64,
    pub bold: bool,
    pub italic: bool,
    pub color: [u8; 3],
    /// Stitch type for the letters.
    pub kind: Kind,
    /// Line spacing as a multiple of the cap height (1.5 ≈ normal).
    pub leading: f64,
    pub align: Align,
    /// Horizontal and vertical scale, percent.
    pub h_scale: f64,
    pub v_scale: f64,
    pub case: Case,
    /// Type on a path: the path (design units, relative to the text's
    /// origin) the baseline follows, instead of a line or arc.
    pub path: Option<crate::bezier::BezPath>,
    /// Where along the path the text starts, 0–1. (With no end of its own,
    /// it's where the text is aligned to, however it's aligned.)
    pub path_offset: f64,
    /// Where along the path the text's room ends, 0–1, if that's been set:
    /// it's aligned between the two, and what doesn't fit isn't drawn.
    /// Round a closed path it can be before the start, and at it is all
    /// the way round. (See [`Self::path_span`].)
    pub path_end: Option<f64>,
    /// Letters on the other side of the path (upside down, for the bottom
    /// of a circle).
    pub path_flip: bool,
    /// Pair kerning: (character index, mm) moves that character and the
    /// rest of its line by that much, so the gap before it changes.
    pub kern: Vec<(usize, f64)>,
    /// What kind of letters the font has, as last read from it (see
    /// [`svg::FontLike`]): kept, so a computer without the font sets the
    /// text in one like it.
    pub like: Option<svg::FontLike>,
}

/// A path's shape, to know it by wherever it is: places evenly along each
/// of its lines, from its center.
struct Outline {
    center: P,
    lines: Vec<(bool, Vec<P>)>,
}

impl Outline {
    /// How far apart two places can be and be the same one: 0.2 mm (a
    /// text's path is written in the SVG, rounded).
    const NEAR: f64 = 2.0;
    const STEPS: usize = 16;

    fn of(path: &crate::bezier::BezPath) -> Option<Outline> {
        let center = crate::bezier::bounds(path).center();
        let lines = path
            .iter()
            .map(|sp| {
                let m = crate::bezier::Measured::new(sp)?;
                let at = |k| m.at(k as f64 / Self::STEPS as f64).0 - center;
                Some((m.closed, (0..=Self::STEPS).map(at).collect()))
            })
            .collect::<Option<Vec<_>>>()?;
        (!lines.is_empty()).then_some(Outline { center, lines })
    }

    fn same(&self, other: &Outline) -> bool {
        self.lines.len() == other.lines.len()
            && self.lines.iter().zip(&other.lines).all(|((ac, a), (bc, b))| {
                ac == bc && a.iter().zip(b).all(|(p, q)| p.dist(*q) <= Self::NEAR)
            })
    }
}

impl Default for TextSpec {
    fn default() -> Self {
        TextSpec {
            text: "Text".into(),
            font: default_font(),
            size_mm: 8.0,
            spacing_mm: 0.4,
            arc_mm: 0.0,
            bold: true,
            italic: false,
            color: [30, 30, 30],
            kind: Kind::Satin,
            leading: 1.5,
            align: Align::Center,
            h_scale: 100.0,
            v_scale: 100.0,
            case: Case::AsTyped,
            path: None,
            path_offset: 0.0,
            path_end: None,
            path_flip: false,
            kern: Vec::new(),
            like: None,
        }
    }
}

impl TextSpec {
    /// What kind of letters the font has: read from it where it's here,
    /// else as it was where it was (see [`Self::like`]).
    pub fn font_like(&self) -> Option<svg::FontLike> {
        svg::font_like(&self.font).or(self.like)
    }

    /// The kerning before character `at`, mm.
    pub fn kern_at(&self, at: usize) -> f64 {
        self.kern
            .iter()
            .find(|(k, _)| *k == at)
            .map(|(_, v)| *v)
            .unwrap_or(0.0)
    }

    /// Set the kerning before character `at` (0 removes it).
    pub fn set_kern(&mut self, at: usize, mm: f64) {
        self.kern.retain(|(k, _)| *k != at);
        if mm.abs() >= 0.005 && at > 0 {
            self.kern.push((at, (mm * 100.0).round() / 100.0));
            self.kern.sort_by_key(|(k, _)| *k);
        }
    }

    /// SVG `dx`: one shift per character (the kerns), or nothing.
    fn dx_attr(&self) -> String {
        if self.kern.is_empty() {
            return String::new();
        }
        let n = self.case.apply(&self.text).chars().count();
        let last = self.kern.iter().map(|(k, _)| *k).max().unwrap_or(0).min(n);
        let list: Vec<String> = (0..=last)
            .map(|k| crate::params::fmt_num(self.kern_at(k)))
            .collect();
        format!(" dx=\"{}\"", list.join(" "))
    }

    /// The text as set: case applied, lines split.
    pub fn lines(&self) -> Vec<String> {
        self.case
            .apply(&self.text)
            .split('\n')
            .map(str::to_string)
            .collect()
    }
}

/// Font families available to lettering, sorted. (Not the ones a Mac or
/// an iPad keeps for its own interface, whose names start with a dot:
/// keyboard caps, clock numerals and the like. A design that names one is
/// still set in it.)
pub fn font_families() -> Vec<String> {
    static CACHE: std::sync::Mutex<Option<(usize, Vec<String>)>> = std::sync::Mutex::new(None);
    let faces = svg::font_faces();
    if let Some((n, ref v)) = *CACHE.lock().unwrap_or_else(|e| e.into_inner())
        && n == faces
    {
        return v.clone();
    }
    let db = svg::fontdb();
    let mut v: Vec<String> = db
        .faces()
        .flat_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((faces, v.clone()));
    v
}

/// A clean sans font for embroidery lettering, whatever's installed.
pub fn default_font() -> String {
    static CACHE: std::sync::Mutex<Option<(usize, String)>> = std::sync::Mutex::new(None);
    let faces = svg::font_faces();
    if let Some((n, ref f)) = *CACHE.lock().unwrap_or_else(|e| e.into_inner())
        && n == faces
    {
        return f.clone();
    }
    let fams = font_families();
    let chosen = [
        "Poppins",
        "Inter",
        "Arial",
        "Helvetica",
        "Liberation Sans",
        "DejaVu Sans",
        "FreeSans",
    ]
    .into_iter()
    .find_map(|want| {
        fams.iter()
            .find(|f| f.eq_ignore_ascii_case(want))
            .cloned()
    })
    .or_else(|| fams.into_iter().next())
    .unwrap_or_else(|| "sans-serif".into());
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((faces, chosen.clone()));
    chosen
}

fn font_attrs(spec: &TextSpec) -> String {
    // The font, then others like it for a computer that hasn't got it
    // (as CSS does it): the text is still in the font where it's here.
    let family = match spec.font_like() {
        Some(like) => format!("'{}', {}", spec.font.replace('\'', ""), like.fallbacks()),
        None => spec.font.clone(),
    };
    format!(
        "font-family=\"{}\" font-weight=\"{}\" font-style=\"{}\"",
        xml_escape(&family),
        if spec.bold { "bold" } else { "normal" },
        if spec.italic { "italic" } else { "normal" }
    )
}

/// Cap height ÷ font size for this font (measured from an "H").
fn cap_ratio(spec: &TextSpec) -> f64 {
    type Ratios = HashMap<(String, bool, bool, usize), f64>;
    static CACHE: std::sync::Mutex<Option<Ratios>> = std::sync::Mutex::new(None);
    // (With the number of faces there are: a font that wasn't there when
    // it was asked for was measured in a stand-in, and is measured again
    // once it's added.)
    let key = (spec.font.clone(), spec.bold, spec.italic, svg::font_faces());
    if let Some(v) = CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .get(&key)
    {
        return *v;
    }
    let probe = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><text x="10" y="150" font-size="100" {}>H</text></svg>"#,
        font_attrs(spec)
    );
    let ratio = svg::load(probe.as_bytes())
        .ok()
        .map(|shapes| svg::shapes_bounds(&shapes).height() / PX_TO_UNITS / 100.0)
        .filter(|r| *r > 0.2 && *r < 1.2)
        .unwrap_or(0.7);
    CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(key, ratio);
    ratio
}

/// Id token holding a text's settings (font, size, spacing, arc…), and the
/// one holding the text itself. Written into the id next to the stitch
/// settings so text survives Illustrator, which keeps ids (as layer names)
/// but drops `data-` attributes: as live type, or as outlines that can be
/// turned back into text.
const TYPE_KEY: &str = "type=";
const TEXT_KEY: &str = "txt=";

/// Percent-encode all but ASCII letters, digits, `.` and `-`, so a value is
/// a single token in an id (ids split on spaces, `_`, `,` and `;`).
fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The `type=` and `txt=` tokens in an id (Illustrator's `_xHH_` escapes
/// undone), as found.
pub fn type_tokens(id: &str) -> Vec<String> {
    crate::params::decode_illustrator_id(id)
        .split([' ', '_', ',', ';'])
        .filter(|t| t.starts_with(TYPE_KEY) || t.starts_with(TEXT_KEY))
        .map(str::to_string)
        .collect()
}

/// True if the id records text (its settings and its characters).
pub fn has_type_tokens(id: &str) -> bool {
    let t = type_tokens(id);
    t.iter().any(|t| t.starts_with(TYPE_KEY)) && t.iter().any(|t| t.starts_with(TEXT_KEY))
}

impl TextSpec {
    /// The tokens that record this text in an id (see [`TYPE_KEY`]). A
    /// baseline path goes in too (mm), since there's no sibling path to
    /// read it from once Illustrator has had the file.
    pub(crate) fn id_tokens(&self) -> Vec<String> {
        let mut data = self.data_attr();
        if let Some(path) = &self.path {
            let mm = crate::bezier::transform(path, [0.1, 0.0, 0.0, 0.1, 0.0, 0.0]);
            data.push_str(";path=");
            data.push_str(&crate::bezier::to_svg_d(&mm));
        }
        vec![
            format!("{TYPE_KEY}{}", pct(&data)),
            format!("{TEXT_KEY}{}", pct(&self.text)),
        ]
    }

    /// Text recorded in an id by [`Self::id_tokens`], if any.
    pub fn from_id(id: &str, color: [u8; 3], kind: Kind) -> Option<TextSpec> {
        let toks = type_tokens(id);
        let data = toks
            .iter()
            .find_map(|t| t.strip_prefix(TYPE_KEY))
            .map(unpct)?;
        let text = toks
            .iter()
            .find_map(|t| t.strip_prefix(TEXT_KEY))
            .map(unpct)?;
        if text.trim().is_empty() {
            return None;
        }
        let mut spec = TextSpec::parse_data(&data, text, color, kind);
        if data.contains("onpath=1")
            && let Some(d) = data.split(';').find_map(|kv| kv.strip_prefix("path="))
        {
            let p = crate::bezier::from_svg_d(d);
            spec.path = Some(crate::bezier::transform(
                &p,
                [10.0, 0.0, 0.0, 10.0, 0.0, 0.0],
            ));
        }
        Some(spec)
    }

    fn data_attr(&self) -> String {
        let n = crate::params::fmt_num;
        let mut s = format!(
            "font={};size={};spacing={};arc={};bold={};italic={}",
            self.font.replace(';', ","),
            n(self.size_mm),
            n(self.spacing_mm),
            n(self.arc_mm),
            self.bold as u8,
            self.italic as u8
        );
        if self.leading != 1.5 {
            s.push_str(&format!(";leading={}", n(self.leading)));
        }
        if self.align != Align::Center {
            s.push_str(&format!(";align={}", self.align.name()));
        }
        if self.h_scale != 100.0 {
            s.push_str(&format!(";hscale={}", n(self.h_scale)));
        }
        if self.v_scale != 100.0 {
            s.push_str(&format!(";vscale={}", n(self.v_scale)));
        }
        if self.case != Case::AsTyped {
            s.push_str(&format!(";case={}", self.case.name()));
        }
        if self.path.is_some() {
            s.push_str(&format!(
                ";onpath=1;offset={};flip={}",
                n(self.path_offset),
                self.path_flip as u8
            ));
            if let Some(end) = self.path_end {
                s.push_str(&format!(";end={}", n(end)));
            }
        }
        if let Some(like) = self.font_like() {
            s.push_str(";like=");
            s.push_str(like.name());
        }
        if !self.kern.is_empty() {
            s.push_str(";kern=");
            s.push_str(
                &self
                    .kern
                    .iter()
                    .map(|(k, v)| format!("{k}:{}", n(*v)))
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        s
    }

    fn parse_data(v: &str, text: String, color: [u8; 3], kind: Kind) -> TextSpec {
        let mut s = TextSpec {
            text,
            font: String::new(),
            size_mm: 8.0,
            spacing_mm: 0.4,
            arc_mm: 0.0,
            bold: true,
            italic: false,
            color,
            kind,
            leading: 1.5,
            align: Align::Center,
            h_scale: 100.0,
            v_scale: 100.0,
            case: Case::AsTyped,
            path: None,
            path_offset: 0.0,
            path_end: None,
            path_flip: false,
            kern: Vec::new(),
            like: None,
        };
        let mut has_font = false;
        for kv in v.split(';') {
            let Some((k, v)) = kv.split_once('=') else {
                continue;
            };
            let num = v.parse::<f64>().ok().filter(|n| n.is_finite());
            match k {
                "font" => {
                    s.font = v.to_string();
                    has_font = true;
                }
                "size" => s.size_mm = num.unwrap_or(s.size_mm).max(1.0),
                "spacing" => s.spacing_mm = num.unwrap_or(0.0),
                "arc" => s.arc_mm = num.unwrap_or(0.0),
                "bold" => s.bold = v == "1",
                "italic" => s.italic = v == "1",
                "leading" => s.leading = num.unwrap_or(1.5).clamp(0.5, 5.0),
                "align" => s.align = Align::parse(v).unwrap_or_default(),
                "hscale" => s.h_scale = num.unwrap_or(100.0).clamp(20.0, 400.0),
                "vscale" => s.v_scale = num.unwrap_or(100.0).clamp(20.0, 400.0),
                "case" => s.case = Case::parse(v).unwrap_or_default(),
                "offset" => s.path_offset = num.unwrap_or(0.0).clamp(0.0, 1.0),
                "end" => s.path_end = num.map(|n| n.clamp(0.0, 1.0)),
                "flip" => s.path_flip = v == "1",
                "like" => s.like = svg::FontLike::parse(v),
                "kern" => {
                    s.kern = v
                        .split(',')
                        .filter_map(|kv| {
                            let (k, v) = kv.split_once(':')?;
                            Some((k.parse().ok()?, v.parse::<f64>().ok()?))
                        })
                        .collect();
                }
                _ => {}
            }
        }
        if !has_font {
            s.font = default_font();
        }
        s
    }

    /// The path as the letters go along it (the other way when they're
    /// flipped), by how far along it things are. Only of one line: text
    /// on a path of several has no one start and end.
    pub fn measured_path(&self) -> Option<crate::bezier::Measured> {
        let [sp] = self.path.as_deref()? else {
            return None;
        };
        if self.path_flip {
            crate::bezier::Measured::new(&crate::bezier::reversed(sp))
        } else {
            crate::bezier::Measured::new(sp)
        }
    }

    /// From where to where along its path ([`Self::measured_path`], whose
    /// `closed` this is) the text has its room. Round a closed path the end
    /// can be past 1. (After VectorCraft's `TextKind::path_span`.)
    pub fn path_span(&self, closed: bool) -> (f64, f64) {
        let s = self.path_offset.clamp(0.0, 1.0);
        match (self.path_end, self.align) {
            (Some(e), _) if closed => {
                let run = (e - s).rem_euclid(1.0);
                (s, s + if !(1e-6..=1.0 - 1e-6).contains(&run) { 1.0 } else { run })
            }
            (Some(e), _) => (s, e.clamp(s, 1.0)),
            (None, Align::Left) => (s, 1.0),
            // (As much of it as is the same on either side.)
            (None, Align::Center) => (s - s.min(1.0 - s), s + s.min(1.0 - s)),
            (None, Align::Right) => (0.0, s),
        }
    }

    /// Give the text its room along its path, as [`Self::path_span`] says
    /// it.
    pub fn set_path_span(&mut self, (s, e): (f64, f64), closed: bool) {
        let within = |f: f64| if closed { f.rem_euclid(1.0) } else { f.clamp(0.0, 1.0) };
        self.path_offset = within(s);
        self.path_end = Some(if e - s >= 1.0 - 1e-6 && closed { within(s) } else { within(e) });
    }

    /// Put the letters on the other side of the path, where they are.
    pub fn flip_path(&mut self) {
        if let Some(m) = self.measured_path() {
            let (s, e) = self.path_span(m.closed);
            let start = m.from_other_end(e);
            self.set_path_span((start, start + (e - s)), m.closed);
        }
        self.path_flip = !self.path_flip;
    }

    /// The scale the glyphs are drawn at, if not 1: h_scale and v_scale as
    /// factors. (Text on a path isn't scaled: it would leave the path.)
    fn glyph_scale(&self) -> Option<(f64, f64)> {
        (self.path.is_none() && (self.h_scale != 100.0 || self.v_scale != 100.0))
            .then_some((self.h_scale / 100.0, self.v_scale / 100.0))
    }

    /// The `<text>` element (plus its baseline path, if any), in mm around
    /// the origin.
    fn element(&self, id: &str, arc_id: &str, transform: Option<&str>) -> String {
        let n = crate::params::fmt_num;
        let font_size = self.size_mm / cap_ratio(self);
        let fill = format!(
            "#{:02x}{:02x}{:02x}",
            self.color[0], self.color[1], self.color[2]
        );
        // Horizontal and vertical scale: the glyphs scaled about the origin,
        // innermost in the element's one transform (after where it's been
        // put: `transform`, which [`Document::set_lettering`] hands back
        // without the scale that was in it).
        let t = match (transform, self.glyph_scale()) {
            (None, None) => String::new(),
            (t, scale) => format!(
                " transform=\"{}\"",
                [
                    t.map(xml_escape),
                    scale.map(|(h, v)| format!("scale({} {})", n(h), n(v)))
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
            ),
        };
        let common = format!(
            "id=\"{}\"{t} data-tl-lettering=\"{}\" {} font-size=\"{}\" letter-spacing=\"{}\"{} fill=\"{fill}\" text-anchor=\"{}\"",
            xml_escape(id),
            xml_escape(&self.data_attr()),
            font_attrs(self),
            n(font_size),
            n(self.spacing_mm),
            self.dx_attr(),
            self.align.anchor(),
        );
        let lines = self.lines();
        let body = |s: &str| xml_escape(s);
        if let Some(path) = &self.path {
            // Type on a path: the baseline is the path (in mm, which is
            // 1/10 of design units), reversed to put the letters on its
            // other side. Lines beyond the first are ignored.
            let mut p = path.clone();
            if self.path_flip {
                p = p.iter().map(crate::bezier::reversed).collect();
            }
            let mm = [0.1, 0.0, 0.0, 0.1, 0.0, 0.0];
            let d = crate::bezier::to_svg_d(&crate::bezier::transform(&p, mm));
            let text = lines.first().cloned().unwrap_or_default();
            // With an end of its own, its baseline is only the part of the
            // path that's its room: the letters are aligned in that, none
            // are drawn past its ends, and round a closed path they go on
            // over its start. The whole path's beside it.
            let room = self.path_end.and_then(|_| {
                let m = self.measured_path()?;
                let (s, e) = self.path_span(m.closed);
                m.part(s, e)
            });
            if let Some(room) = room {
                let room = crate::bezier::to_svg_d(&crate::bezier::transform(&vec![room], mm));
                let offset = match self.align {
                    Align::Left => 0,
                    Align::Center => 50,
                    Align::Right => 100,
                };
                return format!(
                    "<path id=\"{arc_id}\" d=\"{room}\" {WHOLE_PATH}=\"{d}\" fill=\"none\" stroke=\"none\"/><text {common}><textPath href=\"#{arc_id}\" startOffset=\"{offset}%\">{}</textPath></text>",
                    body(&text)
                );
            }
            let offset = match self.align {
                Align::Left => self.path_offset * 100.0,
                Align::Center => 50.0 + (self.path_offset - 0.5) * 100.0,
                Align::Right => 100.0 - (1.0 - self.path_offset) * 100.0,
            };
            return format!(
                "<path id=\"{arc_id}\" d=\"{d}\" fill=\"none\" stroke=\"none\"/><text {common}><textPath href=\"#{arc_id}\" startOffset=\"{}%\">{}</textPath></text>",
                n(offset.clamp(0.0, 100.0)),
                body(&text)
            );
        }
        if self.arc_mm.abs() < 0.5 {
            // Lines stacked `leading` cap heights apart, the block centered
            // on the origin; each line's caps sit on its baseline.
            let step = self.size_mm * self.leading;
            let total = step * (lines.len().saturating_sub(1)) as f64;
            let x = match self.align {
                Align::Left => -0.0,
                Align::Center => 0.0,
                Align::Right => 0.0,
            };
            let spans: String = lines
                .iter()
                .enumerate()
                .map(|(k, l)| {
                    let y = self.size_mm / 2.0 - total / 2.0 + k as f64 * step;
                    format!("<tspan x=\"{}\" y=\"{}\">{}</tspan>", n(x), n(y), body(l))
                })
                .collect();
            return format!("<text {common}>{spans}</text>");
        }
        let r = self.arc_mm.abs();
        let d = if self.arc_mm > 0.0 {
            // Over the top: circle center below, letters standing on the arc.
            format!("M {} {r} A {r} {r} 0 0 1 {r} {r}", -r)
        } else {
            // Along the bottom: circle center above, letters inside it.
            format!("M {} {} A {r} {r} 0 0 0 {r} {}", -r, -r, -r)
        };
        let text = lines.first().cloned().unwrap_or_default();
        let offset = match self.align {
            Align::Left => 0.0,
            Align::Center => 50.0,
            Align::Right => 100.0,
        };
        format!(
            "<path id=\"{arc_id}\" d=\"{d}\" fill=\"none\" stroke=\"none\"/><text {common}><textPath href=\"#{arc_id}\" startOffset=\"{}%\">{}</textPath></text>",
            n(offset),
            body(&text)
        )
    }
}

impl Document {
    /// mm around the hoop center → this document's root user units.
    pub(super) fn mm_to_user(&self) -> Result<Affine> {
        let r_inv = affine_inv(self.root_transform()?)
            .ok_or_else(|| anyhow!("document root transform isn't invertible"))?;
        let k = 10.0 / PX_TO_UNITS;
        Ok(affine_mul(
            r_inv,
            [
                k,
                0.0,
                0.0,
                k,
                self.offset.x / PX_TO_UNITS,
                self.offset.y / PX_TO_UNITS,
            ],
        ))
    }

    /// Add lettering centered at `center_mm`. Returns the new shape's index.
    pub fn add_lettering(&mut self, spec: &TextSpec, center_mm: (f64, f64)) -> Result<usize> {
        let i = self.add_lettering_named(spec, center_mm, None)?;
        // Only here, not in the named one: that also turns outlines back
        // into text, which keeps the parameters it had.
        self.shapes[i].params.link = self.settings.new_text_link();
        Ok(i)
    }

    /// [`Self::add_lettering`] with the element's id (name) chosen, made
    /// unique if it's taken.
    fn add_lettering_named(
        &mut self,
        spec: &TextSpec,
        center_mm: (f64, f64),
        name: Option<&str>,
    ) -> Result<usize> {
        if spec.text.trim().is_empty() {
            bail!("type some text first");
        }
        self.sync()?;
        let m = affine_mul(
            self.mm_to_user()?,
            crate::geom::translation(P::new(center_mm.0, center_mm.1)),
        );
        let words: Vec<String> = spec
            .text
            .split_whitespace()
            .take(3)
            .map(|w| {
                w.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|w| !w.is_empty())
            .collect();
        let mut id = match name {
            Some(given) => given.to_string(),
            None => format!(
                "text_{}",
                if words.is_empty() {
                    "lettering".into()
                } else {
                    words.join("_")
                }
            ),
        };
        let used: HashSet<String> = {
            let doc = crate::svg::parse_xml(&self.xml).context("parsing document")?;
            doc.descendants()
                .filter_map(|n| n.attribute("id").map(str::to_string))
                .collect()
        };
        let base = id.clone();
        let mut k = 2;
        while used.contains(&id) {
            id = format!("{base}_#{k}");
            k += 1;
        }
        // A group number not in the file yet (it may hold ZigZag groups
        // from an earlier session, or ones that came back from Illustrator).
        self.next_group += 1;
        while used.contains(&format!("tl-lettering-{}", self.next_group))
            || used.contains(&format!("tl-arc-{}", self.next_group))
        {
            self.next_group += 1;
        }
        let n = self.next_group;
        let el = spec.element(&id, &format!("tl-arc-{n}"), None);
        let group = format!(
            "<g id=\"tl-lettering-{n}\" transform=\"matrix({} {} {} {} {} {})\">{el}</g>\n",
            m[0], m[1], m[2], m[3], m[4], m[5]
        );
        let close = self
            .xml
            .rfind("</svg>")
            .ok_or_else(|| anyhow!("document has no closing </svg>"))?;
        self.xml.insert_str(close, &group);
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        let i = self
            .shapes
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| anyhow!("the font produced no outlines for that text"))?;
        self.shapes[i].params.kind = Some(spec.kind);
        // Arcs hang off their baseline: center the letters themselves on the
        // point asked for. Text on a path stays put: the point is the
        // path's center, which the baseline is relative to.
        let b = svg::shapes_bounds(&self.shapes[i..=i]);
        let shift = P::new(center_mm.0 * 10.0, center_mm.1 * 10.0) - b.center();
        if shift.len() > 1.0 && spec.path.is_none() {
            let uid = self.shapes[i].uid;
            self.transform(&[i], crate::geom::translation(shift))?;
            return self
                .shapes
                .iter()
                .position(|s| s.uid == uid)
                .ok_or_else(|| anyhow!("lettering vanished"));
        }
        Ok(i)
    }

    /// The lettering settings of shape `index`, if it's a lettering object.
    /// Whether object `index` is lettering (editable text). Cheap: no
    /// parse.
    pub fn is_lettering(&self, index: usize) -> bool {
        self.shapes.get(index).is_some_and(|s| self.lettering_ids.contains(&s.id))
    }

    pub fn lettering(&self, index: usize) -> Option<TextSpec> {
        self.lettering_at(index, None)
    }

    /// The objects left over from putting the texts among `going` on
    /// them, to go with those: once no other text is on it, a path that's
    /// still not sewn is nothing but its text's. (VectorCraft and
    /// Illustrator put the path itself in the text. Here it's an object
    /// still, so two texts can share one, or it can be sewn again.)
    ///
    /// The text has a path of its own, as it was drawn, which is what the
    /// object's known by: ids change with what's set on it. That's the one
    /// object that's that shape, in its place or (the text having been
    /// moved) in the whole design. Where it could be another, none.
    pub fn paths_left_by(&self, going: &[usize]) -> Vec<usize> {
        let on_path = |i: usize| self.lettering(i).and_then(|t| t.path).filter(|p| !p.is_empty());
        let texts: Vec<(usize, Outline)> = going
            .iter()
            .filter(|&&i| self.is_lettering(i))
            .filter_map(|&i| Some((i, Outline::of(&on_path(i)?)?)))
            .collect();
        if texts.is_empty() {
            return Vec::new();
        }
        let staying: Vec<Outline> = (0..self.shapes.len())
            .filter(|i| self.is_lettering(*i) && !going.contains(i))
            .filter_map(|i| Outline::of(&on_path(i)?))
            .collect();
        // (An object once, by its shape: its outline's the same path.)
        let objects: Vec<(usize, Outline)> = self
            .all_edit_paths()
            .iter()
            .enumerate()
            .filter(|&(i, _)| !self.is_lettering(i) && !going.contains(&i))
            .filter(|&(i, _)| self.shapes[..i].iter().all(|s| s.id != self.shapes[i].id))
            .filter_map(|(i, p)| Some((i, Outline::of(p.as_ref()?)?)))
            .collect();
        let mut out = Vec::new();
        for (i, text) in &texts {
            if staying.iter().any(|t| t.same(text)) {
                continue;
            }
            let like: Vec<&(usize, Outline)> =
                objects.iter().filter(|(_, o)| o.same(text)).collect();
            let place = self
                .text_frame(*i)
                .map(|m| crate::geom::affine_apply(m, text.center));
            let here: Vec<usize> = like
                .iter()
                .filter(|(_, o)| place.is_some_and(|c| c.dist(o.center) <= Outline::NEAR))
                .map(|(j, _)| *j)
                .collect();
            let path = match (here.as_slice(), like.as_slice()) {
                ([one], _) => *one,
                ([], [one]) => one.0,
                _ => continue,
            };
            let id = &self.shapes[path].id;
            let parts: Vec<usize> =
                (0..self.shapes.len()).filter(|&j| self.shapes[j].id == *id).collect();
            let left = parts.iter().all(|&j| {
                let p = &self.shapes[j].params;
                p.kind == Some(Kind::Skip) && !p.locked() && !p.hidden()
            });
            if left && !out.contains(&path) {
                out.extend(parts);
            }
        }
        out
    }

    /// [`Self::lettering`]; `node` is its element when the caller has the
    /// document parsed already (saving a parse of the whole SVG).
    pub(super) fn lettering_at(
        &self,
        index: usize,
        node: Option<roxmltree::Node>,
    ) -> Option<TextSpec> {
        let s = self.shapes.get(index)?;
        if !self.lettering_ids.contains(&s.id) {
            return None;
        }
        let kind = s.params.kind.unwrap_or(Kind::Fill);
        if let Ok(memo) = self.lettering_memo.lock()
            && let Some((rev, color, k, spec)) = memo.get(&s.id)
            && *rev == self.rev
            && *color == s.color
            && *k == kind
        {
            return Some(spec.clone());
        }
        let spec = match node {
            Some(n) if n.attribute("id") == Some(s.id.as_str()) => lettering_of(n, s)?,
            _ => self.read_lettering(s)?,
        };
        if let Ok(mut memo) = self.lettering_memo.lock() {
            // (A new revision: nothing older is worth keeping.)
            if memo.values().any(|(rev, ..)| *rev != self.rev) {
                memo.clear();
            }
            memo.insert(s.id.clone(), (self.rev, s.color, kind, spec.clone()));
        }
        Some(spec)
    }

    /// [`Self::lettering`], read from the SVG (a parse of the whole document).
    fn read_lettering(&self, s: &crate::svg::Shape) -> Option<TextSpec> {
        let doc = crate::svg::parse_xml(&self.xml).ok()?;
        let n = doc.descendants().find(|n| {
            n.is_element()
                && n.tag_name().name() == "text"
                && n.attribute("id") == Some(s.id.as_str())
        })?;
        lettering_of(n, s)
    }

    /// Re-set lettering with new settings, keeping its place, transform and id.
    pub fn set_lettering(&mut self, index: usize, spec: &TextSpec) -> Result<()> {
        self.set_lettering_placed(index, spec, None)
    }

    /// Lettering scaled as a shape (by its frame's handles, the Scale tool)
    /// is drawn bigger by its transform while its settings still say the
    /// height it was set at. Its scale is taken out of the transform into
    /// them instead: the letter height by the scale up and down, tracking,
    /// kerning by the scale across, the arc's radius likewise, and an
    /// uneven scale as its horizontal scale, leaving the transform to say
    /// only where it is and how it's turned. (Not lettering on a path, which
    /// the path places; nor scaled askew, or past what the settings allow,
    /// which only the transform can say.)
    pub(super) fn fold_lettering_scale(&mut self, index: usize) -> Result<()> {
        let Some(spec) = self.lettering(index) else {
            return Ok(());
        };
        if spec.path.is_some() {
            return Ok(());
        }
        let s = &self.shapes[index];
        let doc = crate::svg::parse_xml(&self.xml).context("parsing document")?;
        let Some(n) = doc.descendants().find(|n| {
            n.is_element()
                && n.tag_name().name() == "text"
                && n.attribute("id") == Some(s.id.as_str())
        }) else {
            return Ok(());
        };
        let Some(t) = n.attribute("transform") else {
            return Ok(());
        };
        let mut m = super::edit::parse_transform(t);
        if let Some((h, v)) = spec.glyph_scale() {
            m = affine_mul(m, [1.0 / h, 0.0, 0.0, 1.0 / v, 0.0, 0.0]);
        }
        drop(doc);
        let (sx, sy) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
        let square = (m[0] * m[2] + m[1] * m[3]).abs() <= 1e-6 * sx * sy;
        if !square
            || sx <= 1e-9
            || sy <= 1e-9
            || ((sx - 1.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4)
        {
            return Ok(());
        }
        let mut new = spec.clone();
        new.size_mm = spec.size_mm * sy;
        new.spacing_mm = spec.spacing_mm * sx;
        new.arc_mm = spec.arc_mm * sy;
        new.h_scale = spec.h_scale * sx / sy;
        new.kern = spec.kern.iter().map(|&(k, mm)| (k, mm * sx)).collect();
        if !(20.0..=400.0).contains(&new.h_scale) {
            return Ok(());
        }
        let placed = affine_mul(m, [1.0 / sx, 0.0, 0.0, 1.0 / sy, 0.0, 0.0]);
        self.set_lettering_placed(index, &new, Some(placed))
    }

    /// Fast path for live typing / lettering edits: re-parse only this `<text>`
    /// element wrapped in its root `<svg>` and ancestor `<g>` open tags instead
    /// of re-parsing the entire document. Returns `Ok(true)` when applied, or
    /// `Ok(false)` to fall back to `sync()` + full `import()`.
    fn try_set_lettering_incremental(
        &mut self,
        index: usize,
        spec: &TextSpec,
        placed: Option<Affine>,
    ) -> Result<bool> {
        if self.renaming.is_some()
            || self.xml.contains("<style")
            || self.xml.contains(":style")
            || self.xml.contains("<defs")
            || self.xml.contains(":defs")
            || self.xml.contains("<use")
            || self.xml.contains("<!ENTITY")
        {
            return Ok(false);
        }
        if !crate::svg::font_lacks(&spec.font, &spec.text).is_empty()
            || !crate::svg::font_lacks(&spec.font, &spec.case.apply(&spec.text)).is_empty()
        {
            return Ok(false);
        }
        let Some(s) = self.shapes.get(index) else {
            return Ok(false);
        };
        let id = s.id.clone();
        if id.is_empty()
            || !self.lettering_ids.contains(&id)
            || s.is_single_line()
            || self
                .removed_parts
                .contains(&(id.clone(), crate::svg::Part::Fill))
            || self.shapes.iter().filter(|sh| sh.id == id).count() != 1
        {
            return Ok(false);
        }
        let (range, el, mini, next_group) = {
            let Ok(doc) = crate::svg::parse_xml(&self.xml) else {
                return Ok(false);
            };
            let root = doc.root_element();
            let (hw, hh) = self.settings.hoop;
            if let Some((w, h)) = super::hoop_canvas(root)
                && ((w - hw).abs() > 1e-6 || (h - hh).abs() > 1e-6)
            {
                return Ok(false);
            }
            if root.attribute("class").is_some() || has_clip_path(root) {
                return Ok(false);
            }
            let Some(n) = doc.descendants().find(|n| {
                n.is_element()
                    && n.tag_name().name() == "text"
                    && n.attribute("id") == Some(id.as_str())
            }) else {
                return Ok(false);
            };
            if n.attribute("class").is_some() || has_clip_path(n) {
                return Ok(false);
            }
            let mut ancestors: Vec<(&str, &str)> = Vec::new();
            let mut cur = n.parent_element();
            while let Some(a) = cur {
                if a == root {
                    break;
                }
                if a.tag_name().name() != "g"
                    || a.attribute("class").is_some()
                    || has_clip_path(a)
                {
                    return Ok(false);
                }
                let Some((open, tag_name)) = open_tag(&self.xml[a.range()]) else {
                    return Ok(false);
                };
                ancestors.push((open, tag_name));
                cur = a.parent_element();
            }
            if cur != Some(root) {
                return Ok(false);
            }
            ancestors.reverse();
            let Some((root_open, root_name)) = open_tag(&self.xml[root.range()]) else {
                return Ok(false);
            };

            let was = lettering_of(n, s).and_then(|l| l.glyph_scale());
            let transform = placed
                .or_else(|| {
                    n.attribute("transform").map(|t| {
                        let mut m = super::edit::parse_transform(t);
                        if let Some((h, v)) = was {
                            m = affine_mul(m, [1.0 / h, 0.0, 0.0, 1.0 / v, 0.0, 0.0]);
                        }
                        m
                    })
                })
                .and_then(|m| {
                    let same = m
                        .iter()
                        .zip(crate::geom::IDENTITY)
                        .all(|(a, b)| (a - b).abs() < 1e-9);
                    (!same).then(|| super::edit::fmt_matrix(m))
                });
            let mut range = n.range();
            let mut arc_id = None;
            if let Some(prev) = n.prev_sibling_element()
                && prev.tag_name().name() == "path"
                && prev
                    .attribute("id")
                    .is_some_and(|i| i.starts_with("tl-arc-"))
            {
                range.start = prev.range().start;
                arc_id = prev.attribute("id").map(str::to_string);
            }
            let (arc_id, next_group) = match arc_id {
                Some(a) => (a, self.next_group),
                None => {
                    let ng = self.next_group + 1;
                    (format!("tl-arc-{ng}"), ng)
                }
            };
            let el = spec.element(&id, &arc_id, transform.as_deref());
            let mut mini = String::with_capacity(root_open.len() + el.len() + 128);
            mini.push_str(root_open);
            for &(open, _) in &ancestors {
                mini.push_str(open);
            }
            mini.push_str(&el);
            for &(_, name) in ancestors.iter().rev() {
                mini.push_str("</");
                mini.push_str(name);
                mini.push('>');
            }
            mini.push_str("</");
            mini.push_str(root_name);
            mini.push('>');
            (range, el, mini, next_group)
        };
        let Ok((mut new_shapes, mini_tree)) = svg::load_with_tree(mini.as_bytes()) else {
            return Ok(false);
        };
        // (Nothing drawn, as where a path has no room for a letter: the
        // whole document read again would find the same, twice over, and
        // a bracket dragged there asks every time it moves.)
        if new_shapes.is_empty() {
            bail!("the font draws nothing for that text");
        }
        if new_shapes.len() != 1 || new_shapes[0].id != id || new_shapes[0].is_single_line() {
            return Ok(false);
        }
        super::translate(&mut new_shapes, -self.offset);
        let new_shape = new_shapes.pop().unwrap();
        self.next_group = next_group;
        self.xml.replace_range(range, &el);
        self.rev = super::next_rev();
        self.plan_rev = self.rev;
        let s = &mut self.shapes[index];
        s.geometry = new_shape.geometry;
        s.origin = new_shape.origin;
        s.params.kind = Some(spec.kind);
        s.color = spec.color;
        s.paint = spec.color;
        self.text_trees.insert(id, std::sync::Arc::new(mini_tree));
        Ok(true)
    }

    /// [`Self::set_lettering`], put where `placed` says (its transform, less
    /// its glyph scale) instead of where it is.
    fn set_lettering_placed(
        &mut self,
        index: usize,
        spec: &TextSpec,
        placed: Option<Affine>,
    ) -> Result<()> {
        // (Nor only spaces: a text element with no letters has no outline,
        // and its object would be gone. The studio keeps the letters it
        // had, hidden, while all of them are deleted mid-edit.)
        if spec.text.trim().is_empty() {
            bail!("lettering can't be empty; delete the object instead");
        }
        if self.try_set_lettering_incremental(index, spec, placed)? {
            return Ok(());
        }
        let uid = self
            .shapes
            .get(index)
            .ok_or_else(|| anyhow!("no object {index}"))?
            .uid;
        self.sync()?;
        let s = self
            .shapes
            .iter()
            .find(|s| s.uid == uid)
            .ok_or_else(|| anyhow!("object vanished"))?;
        let id = s.id.clone();
        let doc = crate::svg::parse_xml(&self.xml).context("parsing document")?;
        let n = doc
            .descendants()
            .find(|n| {
                n.is_element()
                    && n.tag_name().name() == "text"
                    && n.attribute("id") == Some(id.as_str())
            })
            .ok_or_else(|| anyhow!("that object isn't lettering"))?;
        // Where it's been put: its transform, less the glyph scale it was
        // written with (which a move or a turn since has folded into one
        // matrix with the rest).
        let was = lettering_of(n, s).and_then(|l| l.glyph_scale());
        let transform = placed
            .or_else(|| {
                n.attribute("transform").map(|t| {
                    let mut m = super::edit::parse_transform(t);
                    if let Some((h, v)) = was {
                        m = affine_mul(m, [1.0 / h, 0.0, 0.0, 1.0 / v, 0.0, 0.0]);
                    }
                    m
                })
            })
            .and_then(|m| {
                let same = m
                    .iter()
                    .zip(crate::geom::IDENTITY)
                    .all(|(a, b)| (a - b).abs() < 1e-9);
                (!same).then(|| super::edit::fmt_matrix(m))
            });
        // The arc path sits right before the text, sharing its group.
        let mut range = n.range();
        let mut arc_id = None;
        if let Some(prev) = n.prev_sibling_element()
            && prev.tag_name().name() == "path"
            && prev
                .attribute("id")
                .is_some_and(|i| i.starts_with("tl-arc-"))
        {
            range.start = prev.range().start;
            arc_id = prev.attribute("id").map(str::to_string);
        }
        let arc_id = arc_id.unwrap_or_else(|| {
            self.next_group += 1;
            format!("tl-arc-{}", self.next_group)
        });
        // Keep the stitch settings already in the id.
        let el = spec.element(&id, &arc_id, transform.as_deref());
        drop(doc);
        let before = self.xml.clone();
        self.xml.replace_range(range, &el);
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        // (Text the font draws nothing for has no outline, and its object
        // isn't there to give back: the document is put as it was, and
        // the caller told, instead of the text vanishing.)
        let Some(s) = self.shapes.iter_mut().find(|s| s.uid == uid) else {
            self.xml = before;
            self.import(&map)?;
            bail!("the font draws nothing for that text");
        };
        s.params.kind = Some(spec.kind);
        s.color = spec.color;
        s.paint = spec.color;
        Ok(())
    }
}

/// The start tag `<name ...>` and its qualified tag name at the start of
/// `slice`, or `None` if it is self-closing or malformed.
fn open_tag(slice: &str) -> Option<(&str, &str)> {
    if !slice.starts_with('<') {
        return None;
    }
    let mut quote = None;
    for (i, c) in slice.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => {
                let tag = &slice[..=i];
                if tag.ends_with("/>") {
                    return None;
                }
                let name_end = tag[1..]
                    .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                    .unwrap_or(0);
                let name = &tag[1..1 + name_end];
                return (!name.is_empty()).then_some((tag, name));
            }
            _ => {}
        }
    }
    None
}

fn has_clip_path(n: roxmltree::Node) -> bool {
    n.attribute("clip-path").is_some()
        || n.attribute("style")
            .is_some_and(|s| s.to_ascii_lowercase().contains("clip-path"))
}

/// The lettering settings recorded on a `<text>` element (`s` is its shape).
fn lettering_of(n: roxmltree::Node, s: &crate::svg::Shape) -> Option<TextSpec> {
    if n.tag_name().name() != "text" {
        return None;
    }
    let kind = s.params.kind.unwrap_or(Kind::Fill);
    let Some(data) = n.attribute("data-tl-lettering") else {
        // Text that has been through Illustrator: what's in its id.
        return TextSpec::from_id(&s.id, s.color, kind);
    };
    // Lines are tspans; a textPath holds one line.
    let text: String = {
        let spans: Vec<String> = n
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "tspan")
            .map(|c| {
                c.descendants()
                    .filter(|d| d.is_text())
                    .filter_map(|d| d.text())
                    .collect()
            })
            .collect();
        if spans.is_empty() {
            n.descendants()
                .filter(|d| d.is_text())
                .filter_map(|d| d.text())
                .collect()
        } else {
            spans.join("\n")
        }
    };
    let mut spec = TextSpec::parse_data(data, text, s.color, kind);
    if data.contains("onpath=1")
        && let Some(prev) = n.prev_sibling_element()
        && prev.tag_name().name() == "path"
        && let Some(d) = prev.attribute(WHOLE_PATH).or_else(|| prev.attribute("d"))
    {
        // The baseline, back in design units.
        let mut p = crate::bezier::from_svg_d(d);
        for sp in &mut p {
            for a in &mut sp.anchors {
                a.p = a.p * 10.0;
                a.h_in = a.h_in * 10.0;
                a.h_out = a.h_out * 10.0;
            }
        }
        if spec.path_flip {
            p = p.iter().map(crate::bezier::reversed).collect();
        }
        spec.path = Some(p);
    }
    // Case was applied when set; what's stored is the set text. Keep
    // the setting but show the text as it is.
    Some(spec)
}

impl Document {
    /// Type › Create Outlines: the lettering becomes an ordinary shape of
    /// its glyph outlines (no longer editable as text), keeping its stitch
    /// settings and place in the order. Returns the new object's index.
    pub fn expand_lettering(&mut self, index: usize) -> Result<usize> {
        let Some(spec) = self.lettering(index) else {
            bail!("that object isn't lettering");
        };
        let s = &self.shapes[index];
        let Geometry::Fill { rings, .. } = &s.geometry else {
            // (A single-line font's letters are lines, with no outline.)
            bail!("the lettering has no outlines: its font draws letters as single lines");
        };
        // The glyph outlines as drawn (curves come flattened finely; a
        // refit would round the sharp corners of letters like A and V).
        let path = crate::bezier::from_rings(rings, 0.0);
        let (color, params) = (s.color, s.params.clone());
        // The text stays recorded in the name, for Convert to Text.
        let words = svg::name_words(&s.id);
        let base = words
            .iter()
            .filter(|w| w.as_str() != "text")
            .cloned()
            .collect::<Vec<_>>()
            .join("_");
        let name = format!(
            "{}_outlines_{}",
            if base.is_empty() { "text" } else { &base },
            spec.id_tokens().join("_")
        );
        let id = self.insert_shape(&path, Some(index), &name)?;
        let uid_old = self.shapes[index].uid;
        let map = self.uid_map(&HashMap::new());
        self.import(&map)?;
        if let Some(old) = self.shapes.iter().position(|s| s.uid == uid_old) {
            self.delete(old)?;
        }
        let i = self
            .shapes
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| anyhow!("outlines vanished"))?;
        self.shapes[i].params = params;
        self.shapes[i].color = color;
        self.shapes[i].paint = color;
        Ok(i)
    }

    /// The id that records the text shape `k` was made from: its own, or a
    /// group's around it (Illustrator's Create Outlines makes a group of
    /// glyphs and gives it the text's name).
    fn type_source(&self, k: usize) -> Option<String> {
        let s = self.shapes.get(k)?;
        if self.lettering_ids.contains(&s.id) {
            return None;
        }
        std::iter::once(&s.id)
            .chain(s.groups.iter().rev())
            .chain(std::iter::once(&s.label))
            .find(|id| has_type_tokens(id))
            .cloned()
    }

    /// True if shape `k` is outlines that can become text again.
    pub fn records_text(&self, k: usize) -> bool {
        self.type_source(k).is_some()
    }

    /// Type › Convert to Text: outlines that record the text they came from
    /// (ZigZag's Create Outlines, or Illustrator's) become that text again,
    /// editable, with the outlines' stitch settings, centered where they were
    /// and in their place in the sewing order. Every outline from the same
    /// text goes (Illustrator makes one per letter). Point edits made to the
    /// outlines don't carry over. Returns the new text's index.
    pub fn restore_lettering(&mut self, index: usize) -> Result<usize> {
        let src = self
            .type_source(index)
            .ok_or_else(|| anyhow!("these outlines don't record any text"))?;
        self.sync()?;
        // (Syncing may have renamed things: look again.)
        let index = (0..self.shapes.len())
            .find(|&k| {
                self.type_source(k)
                    .is_some_and(|t| type_tokens(&t) == type_tokens(&src))
            })
            .ok_or_else(|| anyhow!("the outlines went away"))?;
        let src = self.type_source(index).unwrap_or(src);
        let s = &self.shapes[index];
        let spec = TextSpec::from_id(&src, s.color, s.params.kind.unwrap_or(Kind::Fill))
            .ok_or_else(|| anyhow!("the text recorded there can't be read"))?;
        let params = s.params.clone();
        let members: Vec<usize> = (0..self.shapes.len())
            .filter(|&k| self.type_source(k).as_deref() == Some(src.as_str()))
            .collect();
        let picked: Vec<crate::svg::Shape> =
            members.iter().map(|&k| self.shapes[k].clone()).collect();
        let c = svg::shapes_bounds(&picked).center();
        let at = members[0];
        let words: Vec<String> = svg::name_words(&src)
            .into_iter()
            .filter(|w| w != "outlines" && w != "text")
            .collect();
        let name = format!(
            "text_{}",
            if words.is_empty() {
                "lettering".into()
            } else {
                words.join("_")
            }
        );
        self.delete_many(&members)?;
        // An Illustrator outline group left empty goes too.
        self.drop_empty_groups(|id| id == src)?;
        let j = self.add_lettering_named(&spec, (c.x / 10.0, c.y / 10.0), Some(&name))?;
        Ok(self.settle_new_text(j, params, at))
    }

    /// Remove groups chosen by `which` that draw nothing any more (a text's
    /// invisible baseline path doesn't count).
    fn drop_empty_groups(&mut self, which: impl Fn(&str) -> bool) -> Result<()> {
        let mut ranges: Vec<std::ops::Range<usize>> = {
            let doc = crate::svg::parse_xml(&self.xml).context("parsing document")?;
            doc.descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "g")
                .filter(|n| n.attribute("id").is_some_and(&which))
                .filter(|n| {
                    !n.descendants().any(|d| {
                        d.is_element()
                            && super::DRAWABLE.contains(&d.tag_name().name())
                            && !d.attribute("id").is_some_and(|i| i.starts_with("tl-arc-"))
                    })
                })
                .map(|n| n.range())
                .collect()
        };
        if ranges.is_empty() {
            return Ok(());
        }
        // Keep outermost non-overlapping ranges only.
        ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        let mut outer: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for r in ranges {
            if outer.last().is_none_or(|(o, _)| r.start >= o.end) {
                outer.push((r, String::new()));
            }
        }
        self.xml = super::apply_edits(&self.xml, outer);
        Ok(())
    }

    /// After adding text to stand in for another object: its stitch settings,
    /// and its place in the sewing order. Returns its index.
    fn settle_new_text(&mut self, j: usize, params: crate::params::Params, at: usize) -> usize {
        self.shapes[j].params = params;
        let s = self.shapes.remove(j);
        let at = at.min(self.shapes.len());
        self.shapes.insert(at, s);
        at
    }

    /// Live type that has been through Illustrator (its record in its id,
    /// ZigZag's own attributes gone, Illustrator's idea of the layout)
    /// becomes ZigZag text again on opening: the recorded settings, centered
    /// where it was, at its rotation, in its place in the sewing order.
    pub(super) fn adopt_foreign_lettering(&mut self) -> Result<()> {
        let ids: Vec<String> = {
            let doc = crate::svg::parse_xml(&self.xml).context("parsing document")?;
            doc.descendants()
                .filter(|n| {
                    n.is_element()
                        && n.tag_name().name() == "text"
                        && n.attribute("data-tl-lettering").is_none()
                })
                .filter_map(|n| n.attribute("id"))
                .filter(|id| has_type_tokens(id))
                .map(str::to_string)
                .collect()
        };
        if ids.is_empty() {
            return Ok(());
        }
        let tree = self.parsed()?;
        let angles: HashMap<String, f64> = ids
            .iter()
            .filter_map(|id| {
                let t = tree.node_by_id(id)?.abs_transform();
                Some((id.clone(), (t.ky as f64).atan2(t.sx as f64).to_degrees()))
            })
            .collect();
        drop(tree);
        for id in ids {
            let Some(i) = self.shapes.iter().position(|s| s.id == id) else {
                continue;
            };
            let s = &self.shapes[i];
            let Some(spec) = TextSpec::from_id(&id, s.color, s.params.kind.unwrap_or(Kind::Fill))
            else {
                continue;
            };
            let params = s.params.clone();
            let c = svg::shapes_bounds(&self.shapes[i..=i]).center();
            self.delete(i)?;
            self.drop_empty_groups(|g| g.starts_with("tl-lettering-"))?;
            let j = self.add_lettering_named(&spec, (c.x / 10.0, c.y / 10.0), Some(&id))?;
            let j = self.settle_new_text(j, params, i);
            let angle = angles.get(&id).copied().unwrap_or(0.0);
            if angle.abs() > 0.05 {
                // The recorded route is already where it goes: the rotation
                // that turns the text into place mustn't turn it again.
                let via = self.shapes[j].params.via.take();
                let uid = self.shapes[j].uid;
                self.transform(&[j], crate::geom::rotate_about(c, angle))?;
                if let Some(k) = self.shapes.iter().position(|s| s.uid == uid) {
                    self.shapes[k].params.via = via;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_offered_leave_out_the_systems_own() {
        // (A Mac has eighty-odd of them, an iPad sixty: `.Keycaps`,
        // `.SF Compact`, `.LastResort`…)
        let fonts = font_families();
        assert!(fonts.iter().all(|f| !f.starts_with('.')), "{fonts:?}");
        // And what a new text is set in is one of those offered, where
        // there are any.
        assert!(fonts.is_empty() || fonts.contains(&default_font()));
    }

    #[test]
    fn a_font_this_computer_hasnt_got_is_set_in_one_like_it() {
        // What kind of letters a font has, read from its letters (these
        // say nothing of themselves) or its own description.
        assert_eq!(svg::font_like("Dancing Script"), Some(svg::FontLike::Script));
        assert_eq!(svg::font_like("Oswald"), Some(svg::FontLike::Sans));
        assert_eq!(svg::font_like("Graduate"), Some(svg::FontLike::Serif));
        assert_eq!(svg::font_like("No Such Font Anywhere"), None);
        // Lettering in a script font names others like it after it…
        let set = |font: &str| {
            let mut d = Document::empty();
            let spec = TextSpec {
                text: "Ivy".into(),
                font: font.into(),
                ..TextSpec::default()
            };
            d.add_lettering(&spec, (0.0, 0.0)).unwrap();
            d
        };
        let saved = set("Satisfy").to_svg().unwrap();
        assert!(
            saved.contains(r#"font-family="'Satisfy', 'Dancing Script', cursive""#),
            "{saved}"
        );
        // …so on a computer without it (here, a font no one has), it's
        // drawn in one of those, and still says which font it's in.
        let gone = saved.replace("Satisfy", "Gone Script");
        let mut d = Document::from_svg(&gone, "t", None).unwrap();
        let spec = d.lettering(0).unwrap();
        assert_eq!(spec.font, "Gone Script");
        assert_eq!(spec.like, Some(svg::FontLike::Script));
        assert!(!d.shapes.is_empty(), "drawn");
        // Changed there, it's set in the stand-in (as Dancing Script is, at
        // that size) and keeps saying what the font is like.
        d.set_lettering(0, &TextSpec { size_mm: 12.0, ..spec.clone() }).unwrap();
        let mut dancing = set("Dancing Script");
        let like_it = TextSpec { size_mm: 12.0, ..dancing.lettering(0).unwrap() };
        dancing.set_lettering(0, &like_it).unwrap();
        let width = |d: &Document| svg::shapes_bounds(&d.shapes).width();
        assert!(
            (width(&d) - width(&dancing)).abs() < 0.02 * width(&dancing),
            "{} vs {}",
            width(&d),
            width(&dancing)
        );
        assert!(d.to_svg().unwrap().contains("'Gone Script', 'Dancing Script', cursive"));
    }

    #[test]
    fn lines_alignment_scale_and_case_round_trip() {
        let mut d = Document::empty();
        let spec = TextSpec {
            text: "camp\nfire".into(),
            size_mm: 6.0,
            leading: 1.2,
            align: Align::Left,
            h_scale: 120.0,
            v_scale: 90.0,
            case: Case::Upper,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let b = svg::shapes_bounds(&d.shapes[i..=i]);
        // Two lines of 6 mm caps at 90% vertical scale, 1.2 leading:
        // about (6 + 7.2) × 0.9 = 11.9 mm tall.
        assert!((b.height() - 119.0).abs() < 12.0, "{}", b.height());
        let back = d.lettering(i).unwrap();
        assert_eq!(back.text, "CAMP\nFIRE", "case applied, lines kept");
        assert_eq!(back.align, Align::Left);
        assert_eq!(back.case, Case::Upper);
        assert!((back.h_scale - 120.0).abs() < 1e-9 && (back.v_scale - 90.0).abs() < 1e-9);
        assert!((back.leading - 1.2).abs() < 1e-9);
        let saved = d.to_svg().unwrap();
        let e = Document::from_svg(&saved, "t", None).unwrap();
        assert_eq!(e.lettering(0).unwrap().text, "CAMP\nFIRE");
        assert_eq!(Case::Title.apply("hello big WORLD"), "Hello Big World");
    }

    /// Text on a path with no end of its own (all there was before it
    /// could have one) is written just as it was.
    #[test]
    fn text_with_no_end_on_its_path_is_written_as_before() {
        let path = crate::bezier::from_svg_d("M -300 0 C -300 -150 300 -150 300 0");
        let closed = crate::bezier::ellipse(P::new(-200.0, -200.0), P::new(200.0, 200.0));
        for (path, flip) in [(&path, false), (&path, true), (&closed, false), (&closed, true)] {
            for (align, at) in [(Align::Left, 0.0), (Align::Center, 0.25), (Align::Right, 0.75)] {
                let spec = TextSpec {
                    path: Some(path.clone()),
                    path_flip: flip,
                    path_offset: at,
                    align,
                    ..TextSpec::default()
                };
                let el = spec.element("t", "tl-arc-1", None);
                // (As it was worked out: scaled point by point.)
                let mut p = path.clone();
                if flip {
                    p = p.iter().map(crate::bezier::reversed).collect();
                }
                for a in p.iter_mut().flat_map(|sp| &mut sp.anchors) {
                    a.p = a.p * 0.1;
                    a.h_in = a.h_in * 0.1;
                    a.h_out = a.h_out * 0.1;
                }
                let d = crate::bezier::to_svg_d(&p);
                let start = format!("<path id=\"tl-arc-1\" d=\"{d}\" fill=\"none\" stroke=\"none\"/>");
                assert!(el.starts_with(&start), "{el}");
                let offset = crate::params::fmt_num(at * 100.0);
                assert!(el.contains(&format!("startOffset=\"{offset}%\"")), "{el}");
                assert!(!el.contains(";end=") && !el.contains(WHOLE_PATH), "{el}");
                // Where it's aligned to in the room it's said to have is
                // where it was.
                let (s, e) = spec.path_span(path[0].closed);
                let anchor = match align {
                    Align::Left => s,
                    Align::Center => (s + e) / 2.0,
                    Align::Right => e,
                };
                assert!((anchor - at).abs() < 1e-9 && s >= 0.0 && e <= 1.0, "{align:?}");
            }
        }
    }

    /// Given an end, its letters are aligned between the two, and none are
    /// past them; round a circle they go on over its start. The whole path
    /// comes back from the file, as does its record in an id.
    #[test]
    fn text_has_its_room_along_its_path() {
        let mut d = Document::empty();
        let line = crate::bezier::line(P::new(-500.0, 0.0), P::new(500.0, 0.0));
        let spec = TextSpec {
            text: "HHH".into(),
            size_mm: 5.0,
            path: Some(line),
            path_offset: 0.2,
            path_end: Some(0.8),
            align: Align::Left,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let bounds = |d: &Document| svg::shapes_bounds(&d.shapes[i..=i]);
        let left = bounds(&d);
        assert!((left.min.x + 300.0).abs() < 12.0, "{left:?}");
        for (align, want) in [(Align::Center, 0.0), (Align::Right, 300.0)] {
            d.set_lettering(i, &TextSpec { align, ..spec.clone() }).unwrap();
            let b = bounds(&d);
            let at = if align == Align::Center { b.center().x } else { b.max.x };
            assert!((at - want).abs() < 12.0, "{align:?}: {b:?}");
            assert!((b.width() - left.width()).abs() < 1.0);
        }
        // Too short for them all: those that fit. For none: as it was.
        d.set_lettering(i, &TextSpec { path_end: Some(0.27), ..spec.clone() }).unwrap();
        assert!(bounds(&d).width() < left.width() * 0.8, "{:?}", bounds(&d));
        assert!(d.set_lettering(i, &TextSpec { path_end: Some(0.2), ..spec.clone() }).is_ok());
        d.set_lettering(i, &spec).unwrap();
        let back = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let again = back.lettering(0).unwrap();
        assert_eq!((again.path_offset, again.path_end), (0.2, Some(0.8)));
        let ends = again.path.as_ref().unwrap()[0].anchors.clone();
        assert!(ends[0].p.dist(P::new(-500.0, 0.0)) < 0.1, "{ends:?}");
        assert!(ends.last().unwrap().p.dist(P::new(500.0, 0.0)) < 0.1, "{ends:?}");
        let id = spec.id_tokens().join("_");
        let recorded = TextSpec::from_id(&id, spec.color, spec.kind).unwrap();
        assert_eq!((recorded.path_offset, recorded.path_end), (0.2, Some(0.8)));

        // Round a circle, across where it starts.
        let circle = crate::bezier::ellipse(P::new(-200.0, -200.0), P::new(200.0, 200.0));
        let round = TextSpec {
            text: "HHHHHH".into(),
            path: Some(circle.clone()),
            path_offset: 0.9,
            path_end: None,
            ..spec.clone()
        };
        let cut = d.add_lettering(&round, (0.0, 0.0)).unwrap();
        let cut_w = d.per_letter_area(cut);
        let whole = TextSpec { path_end: Some(0.9), ..round.clone() };
        assert_eq!(whole.path_span(true), (0.9, 1.9));
        d.set_lettering(cut, &whole).unwrap();
        assert!(d.per_letter_area(cut) > cut_w * 1.3, "the rest go on over the start");
        let some = TextSpec { path_end: Some(0.15), ..round };
        let (s, e) = some.path_span(true);
        assert!((s - 0.9).abs() < 1e-9 && (e - 1.15).abs() < 1e-9);
    }

    impl Document {
        /// How much the letters of `i` cover.
        fn per_letter_area(&self, i: usize) -> f64 {
            let Geometry::Fill { rings, .. } = &self.shapes[i].geometry else {
                panic!("no outlines");
            };
            let area = |r: &Vec<P>| {
                let next = r.iter().cycle().skip(1);
                r.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0
            };
            rings.iter().map(area).sum::<f64>().abs()
        }
    }

    /// Flipped, text keeps its place along its path: its room runs between
    /// the same two points, the other way.
    #[test]
    fn flipped_text_stays_where_it_is() {
        let open = crate::bezier::from_svg_d("M -300 0 C -300 -150 300 -150 300 0");
        let closed = crate::bezier::ellipse(P::new(-200.0, -100.0), P::new(200.0, 100.0));
        for path in [open, closed] {
            for (s, e) in [(0.1, 0.4), (0.55, 0.95)] {
                let mut spec = TextSpec {
                    path: Some(path.clone()),
                    path_offset: s,
                    path_end: Some(e),
                    ..TextSpec::default()
                };
                let ends = |t: &TextSpec| {
                    let m = t.measured_path().unwrap();
                    let (s, e) = t.path_span(m.closed);
                    (m.at(s).0, m.at(e).0)
                };
                let was = ends(&spec);
                spec.flip_path();
                let now = ends(&spec);
                assert!(spec.path_flip);
                assert!(was.0.dist(now.1) < 1.0 && was.1.dist(now.0) < 1.0, "{was:?} {now:?}");
                spec.flip_path();
                let again = ends(&spec);
                assert!(was.0.dist(again.0) < 1.0 && was.1.dist(again.1) < 1.0);
            }
        }
    }

    /// A copy of text on a path has a baseline of its own: it's text on a
    /// path still, and what's done to the original's doesn't move it.
    #[test]
    fn a_copy_of_text_on_a_path_has_its_own_path() {
        let mut d = Document::empty();
        let path = vec![crate::bezier::SubPath {
            anchors: vec![
                crate::bezier::Anchor::corner(P::new(-300.0, 0.0)),
                crate::bezier::Anchor::corner(P::new(0.0, -150.0)),
                crate::bezier::Anchor::corner(P::new(300.0, 0.0)),
            ],
            closed: false,
        }];
        let spec = TextSpec {
            text: "WAVE TEXT".into(),
            size_mm: 5.0,
            path: Some(path),
            align: Align::Left,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let copies = d.duplicate(&[i], P::new(0.0, 400.0)).unwrap();
        assert_eq!(copies.len(), 1);
        let j = copies[0];
        let i = (0..d.shapes.len()).find(|&k| k != j).unwrap();
        let copy = d.lettering(j).expect("still text");
        assert!(copy.path.is_some(), "on a path of its own");
        let xml = d.to_svg().unwrap();
        assert_eq!(xml.matches("<path id=\"tl-arc-").count(), 2, "{xml}");
        assert_eq!(xml.matches("<textPath").count(), 2);
        // The original's room is cut short: the copy keeps all its letters.
        let was = svg::shapes_bounds(&d.shapes[j..=j]);
        let uid = d.shapes[j].uid;
        let mut short = d.lettering(i).unwrap();
        short.path_end = Some(0.5);
        d.set_lettering(i, &short).unwrap();
        d.sync().unwrap();
        let map = d.uid_map(&HashMap::new());
        d.import(&map).unwrap();
        let j = d.shapes.iter().position(|s| s.uid == uid).unwrap();
        let now = svg::shapes_bounds(&d.shapes[j..=j]);
        assert!((now.width() - was.width()).abs() < 1.0, "{} then {}", was.width(), now.width());
        assert_eq!(d.lettering(j).unwrap().text, "WAVE TEXT");
    }

    #[test]
    fn type_on_a_path_follows_it_and_round_trips() {
        let mut d = Document::empty();
        // A wave, 60 mm wide, in design units relative to the text origin.
        let path = vec![crate::bezier::SubPath {
            anchors: vec![
                crate::bezier::Anchor::corner(P::new(-300.0, 0.0)),
                crate::bezier::Anchor::corner(P::new(0.0, -150.0)),
                crate::bezier::Anchor::corner(P::new(300.0, 0.0)),
            ],
            closed: false,
        }];
        let spec = TextSpec {
            text: "WAVE TEXT".into(),
            size_mm: 5.0,
            path: Some(path.clone()),
            align: Align::Left,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let b = svg::shapes_bounds(&d.shapes[i..=i]);
        assert!(b.width() > 250.0, "spread along the path: {}", b.width());
        assert!(b.height() > 100.0, "rises with the wave: {}", b.height());
        let back = d.lettering(i).unwrap();
        let p = back.path.clone().expect("path kept");
        assert_eq!(p[0].anchors.len(), 3);
        assert!(
            p[0].anchors[1].p.dist(P::new(0.0, -150.0)) < 1.0,
            "{:?}",
            p[0].anchors[1].p
        );
        // Flipped: still the same path when read back.
        let flipped = TextSpec {
            path_flip: true,
            ..back.clone()
        };
        d.set_lettering(i, &flipped).unwrap();
        let again = d.lettering(i).unwrap();
        assert!(again.path_flip);
        assert!(
            again.path.unwrap()[0].anchors[0]
                .p
                .dist(P::new(-300.0, 0.0))
                < 1.0
        );
        let saved = d.to_svg().unwrap();
        let e = Document::from_svg(&saved, "t", None).unwrap();
        assert!(e.lettering(0).unwrap().path.is_some());
    }

    #[test]
    #[ignore]
    fn bench_typing() {
        let mut d = Document::open(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/badge.svg"
        )))
        .unwrap();
        let i = d
            .add_lettering(
                &TextSpec {
                    text: "C".into(),
                    ..TextSpec::default()
                },
                (0.0, 30.0),
            )
            .unwrap();
        let mut spec = d.lettering(i).unwrap();
        let t = std::time::Instant::now();
        for ch in "AMPFIRE".chars() {
            spec.text.push(ch);
            d.set_lettering(i, &spec).unwrap();
        }
        let per = t.elapsed().as_secs_f64() * 1000.0 / 7.0;
        eprintln!("set_lettering: {per:.1} ms per keystroke");
        let t = std::time::Instant::now();
        let _ = d.plan();
        eprintln!("plan: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        let mut cache = crate::design::PlanCache::default();
        let _ = d.plan_cached(&mut cache);
        spec.text.push('S');
        d.set_lettering(i, &spec).unwrap();
        let t = std::time::Instant::now();
        let _ = d.plan_cached(&mut cache);
        eprintln!(
            "plan_cached after a keystroke: {:.1} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }

    #[test]
    fn kerning_moves_the_pair_and_round_trips() {
        let mut d = Document::empty();
        let spec = TextSpec {
            text: "AV".into(),
            size_mm: 10.0,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let wide = svg::shapes_bounds(&d.shapes[i..=i]).width();
        let mut tight = spec.clone();
        tight.set_kern(1, -2.0);
        d.set_lettering(i, &tight).unwrap();
        let narrow = svg::shapes_bounds(&d.shapes[i..=i]).width();
        assert!(
            (wide - narrow - 20.0).abs() < 2.0,
            "2 mm tighter: {wide} -> {narrow}"
        );
        let back = d.lettering(i).unwrap();
        assert_eq!(back.kern, vec![(1, -2.0)]);
        assert!((back.kern_at(1) + 2.0).abs() < 1e-9);
        let saved = d.to_svg().unwrap();
        assert!(saved.contains("dx=\"0 -2\""), "{saved}");
        let e = Document::from_svg(&saved, "t", None).unwrap();
        assert_eq!(e.lettering(0).unwrap().kern, vec![(1, -2.0)]);
        // Zero removes it.
        let mut none = back.clone();
        none.set_kern(1, 0.0);
        assert!(none.kern.is_empty());
    }

    /// An id as Illustrator writes it back: `=` and `%` escaped.
    fn illustrator_id(id: &str) -> String {
        id.replace('%', "_x25_").replace('=', "_x3D_")
    }

    #[test]
    fn text_settings_round_trip_through_an_id() {
        let spec = TextSpec {
            text: "Camp_Fire 2026\nHi; #1 ✓".into(),
            font: "Helvetica Neue".into(),
            size_mm: 7.5,
            spacing_mm: 0.4,
            arc_mm: 30.0,
            bold: true,
            align: Align::Left,
            h_scale: 90.0,
            case: Case::Upper,
            kern: vec![(2, -0.3)],
            kind: Kind::Fill,
            ..TextSpec::default()
        };
        let id = format!("text_camp_satin_w=2_{}", spec.id_tokens().join("_"));
        for id in [id.clone(), illustrator_id(&id)] {
            assert!(has_type_tokens(&id), "{id}");
            let back = TextSpec::from_id(&id, [1, 2, 3], Kind::Fill).unwrap();
            assert_eq!(back.text, spec.text);
            assert_eq!(back.font, spec.font);
            assert_eq!(back.size_mm, 7.5);
            assert_eq!(back.spacing_mm, 0.4);
            assert_eq!(back.arc_mm, 30.0);
            assert!(back.bold);
            assert_eq!(back.align, Align::Left);
            assert_eq!(back.h_scale, 90.0);
            assert_eq!(back.case, Case::Upper);
            assert_eq!(back.kern, vec![(2, -0.3)]);
            // The stitch settings in the same id are untouched by it.
            let p = crate::params::Params::parse(&id);
            assert_eq!(p.kind, Some(Kind::Satin));
            assert_eq!(p.width, Some(2.0));
        }
    }

    #[test]
    fn saved_text_records_itself_in_its_id() {
        let mut d = Document::empty();
        d.add_lettering(
            &TextSpec {
                text: "CAMP".into(),
                ..TextSpec::default()
            },
            (0.0, 0.0),
        )
        .unwrap();
        let out = d.to_svg().unwrap();
        assert!(out.contains("txt=CAMP"), "{out}");
        assert!(out.contains("type=font"), "{out}");
    }

    #[test]
    fn live_text_back_from_illustrator_is_text_again() {
        // ZigZag text as Illustrator writes it out: the record in the id,
        // `data-tl-lettering` gone, its own transform and font attributes.
        let spec = TextSpec {
            text: "CAMP".into(),
            size_mm: 10.0,
            kind: Kind::Satin,
            ..TextSpec::default()
        };
        let id = illustrator_id(&format!(
            "text_CAMP_satin_s=0.3_{}",
            spec.id_tokens().join("_")
        ));
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><g id="tl-lettering-1"><text id="{id}" transform="matrix(1 0 0 1 30 50)" font-family="{}" font-size="14" fill="#123456">CAMP</text></g><circle id="dot" cx="80" cy="80" r="5" fill="red"/></svg>"##,
            spec.font
        );
        let d = Document::from_svg(&svg, "t", None).unwrap();
        let i = (0..d.shapes.len())
            .find(|&i| d.lettering(i).is_some())
            .expect("the text is text");
        let back = d.lettering(i).unwrap();
        assert_eq!(back.text, "CAMP");
        assert_eq!(back.size_mm, 10.0);
        assert_eq!(d.shapes[i].params.kind, Some(Kind::Satin));
        assert_eq!(d.shapes[i].params.spacing, Some(0.3));
        assert_eq!(d.shapes[i].color, [0x12, 0x34, 0x56]);
        assert_eq!(i, 0, "keeps its place in the sewing order");
        assert!(d.xml.contains("data-tl-lettering"), "ZigZag's own text now");
        assert_eq!(
            d.xml.matches("id=\"tl-lettering-").count(),
            1,
            "the emptied group is gone, only the new one is left: {}",
            d.xml
        );
        // Its cap height is what was recorded (10 mm, design units ×10).
        let b = svg::shapes_bounds(&d.shapes[i..=i]);
        assert!((b.height() - 100.0).abs() < 15.0, "{b:?}");
    }

    #[test]
    fn a_route_on_live_text_back_from_illustrator_isnt_rotated_twice() {
        // The route is already in the hoop's mm; the rotation that turns the
        // text into place mustn't carry it round again.
        let spec = TextSpec { text: "CAMP".into(), size_mm: 10.0, kind: Kind::Satin, ..TextSpec::default() };
        let id = illustrator_id(&format!("text_CAMP_satin_via=10:20+20:20_{}", spec.id_tokens().join("_")));
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><text id="{id}" transform="matrix(0 1 -1 0 30 50)" font-family="{}" font-size="14" fill="#123456">CAMP</text></svg>"##,
            spec.font
        );
        let d = Document::from_svg(&svg, "t", None).unwrap();
        let i = (0..d.shapes.len()).find(|&i| d.lettering(i).is_some()).expect("the text is text");
        assert_eq!(d.shapes[i].params.via, Some(vec![crate::params::LinePoint::corner(10.0, 20.0), crate::params::LinePoint::corner(20.0, 20.0)]));
    }

    #[test]
    fn outlines_convert_back_to_text() {
        let mut d = Document::empty();
        let i = d
            .add_lettering(
                &TextSpec {
                    text: "HIKE".into(),
                    ..TextSpec::default()
                },
                (5.0, -3.0),
            )
            .unwrap();
        d.shapes[i].params.angle = Some(30.0);
        let j = d.expand_lettering(i).unwrap();
        assert!(d.records_text(j), "the outlines remember the text");
        // Still remembered after a save and reopen.
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        let j = (0..d.shapes.len()).find(|&k| d.records_text(k)).unwrap();
        assert!(d.lettering(j).is_none());
        let before = svg::shapes_bounds(&d.shapes[j..=j]);
        let k = d.restore_lettering(j).unwrap();
        let back = d.lettering(k).expect("text again");
        assert_eq!(back.text, "HIKE");
        assert_eq!(d.shapes[k].params.angle, Some(30.0), "stitch settings kept");
        assert_eq!(d.shapes.len(), 1);
        let after = svg::shapes_bounds(&d.shapes[k..=k]);
        assert!(
            (after.center() - before.center()).len() < 3.0,
            "{before:?} {after:?}"
        );
        assert!((after.width() - before.width()).abs() < 3.0);
    }

    #[test]
    fn illustrator_outlines_of_our_text_convert_back_to_one_text() {
        // Illustrator's Create Outlines: a group named like the text, one
        // path per letter.
        let spec = TextSpec {
            text: "AB".into(),
            ..TextSpec::default()
        };
        let gid = illustrator_id(&format!("text_AB_fill_{}", spec.id_tokens().join("_")));
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><g id="{gid}"><path d="M10 10H20V30H10Z" fill="#000"/><path d="M25 10H35V30H25Z" fill="#000"/></g></svg>"##
        );
        let mut d = Document::from_svg(&svg, "t", None).unwrap();
        assert_eq!(d.shapes.len(), 2);
        assert!(d.records_text(0) && d.records_text(1));
        let k = d.restore_lettering(1).unwrap();
        assert_eq!(d.shapes.len(), 1, "both letters became one text");
        assert_eq!(d.lettering(k).unwrap().text, "AB");
        assert_eq!(d.shapes[k].params.kind.unwrap_or(Kind::Fill), Kind::Fill);
        assert!(!d.xml.contains(&gid), "the empty group went too");
    }

    #[test]
    fn create_outlines_makes_a_plain_shape_with_the_same_stitches() {
        let mut d = Document::empty();
        let i = d
            .add_lettering(
                &TextSpec {
                    text: "AB".into(),
                    ..TextSpec::default()
                },
                (0.0, 0.0),
            )
            .unwrap();
        let before = svg::shapes_bounds(&d.shapes[i..=i]);
        let j = d.expand_lettering(i).unwrap();
        assert!(d.lettering(j).is_none(), "no longer text");
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[j].params.kind, Some(Kind::Satin));
        let after = svg::shapes_bounds(&d.shapes[j..=j]);
        assert!(
            (after.width() - before.width()).abs() < 3.0
                && (after.height() - before.height()).abs() < 3.0,
            "{before:?} vs {after:?}"
        );
        assert!(d.edit_path(j).is_ok(), "editable point by point now");
    }

    #[test]
    fn text_is_edited_point_by_point_like_any_shape() {
        let mut d = Document::empty();
        let i = d
            .add_lettering(
                &TextSpec {
                    text: "AB".into(),
                    ..TextSpec::default()
                },
                (0.0, 0.0),
            )
            .unwrap();
        // Its outline reads as a path; writing one back turns it into plain paths.
        let path = d.edit_path(i).unwrap();
        assert!(path.len() >= 2, "two letters, several rings");
        let before = svg::shapes_bounds(&d.shapes);
        let moved = crate::bezier::transform(&path, crate::geom::translation(P::new(0.0, -50.0)));
        d.set_path(i, &moved).unwrap();
        assert_eq!(d.shapes.len(), 1);
        assert!(d.lettering(0).is_none(), "plain paths now");
        let b = svg::shapes_bounds(&d.shapes);
        assert!(
            (b.min.y - (before.min.y - 50.0)).abs() < 1.0,
            "moved up 5 mm: {before:?} -> {b:?}"
        );
        assert_eq!(d.shapes[0].params.kind, Some(Kind::Satin));
        // Simplify and Pathfinder work on text too.
        let mut e = Document::empty();
        let t = e
            .add_lettering(
                &TextSpec {
                    text: "O".into(),
                    ..TextSpec::default()
                },
                (0.0, 0.0),
            )
            .unwrap();
        let sq = e
            .add_drawing(
                &[
                    P::new(-10.0, -10.0),
                    P::new(80.0, -10.0),
                    P::new(80.0, 80.0),
                    P::new(-10.0, 80.0),
                ],
                true,
                [0, 0, 0],
                Kind::Fill,
            )
            .unwrap();
        e.pathfinder(&[t, sq], crate::boolean::PathOp::Unite)
            .unwrap();
        assert_eq!(e.shapes.len(), 1);
        assert!(e.lettering(0).is_none());
    }

    #[test]
    fn straight_lettering_has_requested_cap_height_and_round_trips() {
        let mut d = Document::empty();
        let spec = TextSpec {
            text: "HAT".into(),
            size_mm: 10.0,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, -10.0)).unwrap();
        let b = svg::shapes_bounds(&d.shapes[i..=i]);
        assert!(
            (b.height() - 100.0).abs() < 4.0,
            "10 mm caps: {}",
            b.height()
        );
        assert!(
            (b.center().y + 100.0).abs() < 4.0,
            "centered at y = -10 mm: {}",
            b.center().y
        );
        assert_eq!(d.shapes[i].params.kind, Some(Kind::Satin));
        let back = d.lettering(i).unwrap();
        assert_eq!(back.text, "HAT");
        assert_eq!(back.size_mm, 10.0);
        assert_eq!(back.font, spec.font);

        // Saved and reopened, it's still editable lettering with its stitch type.
        let saved = d.to_svg().unwrap();
        assert!(saved.contains(">HAT</tspan></text>"), "{saved}");
        let e = Document::from_svg(&saved, "t", None).unwrap();
        assert!(e.lettering(0).is_some());
        assert_eq!(e.shapes[0].params.kind, Some(Kind::Satin));
    }

    #[test]
    fn lettering_scaled_as_a_shape_says_its_new_height() {
        // Scaled by its handles to twice the size: drawn twice as big, and
        // its settings say so (16 mm), its transform only where it is.
        let mut d = Document::empty();
        let spec = TextSpec {
            text: "ROB".into(),
            size_mm: 8.0,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let bounds = |d: &Document| svg::shapes_bounds(&d.shapes[i..=i]);
        let b = bounds(&d);
        let c = b.center();
        let about = |k: f64, kx: f64| -> Affine {
            affine_mul(
                crate::geom::translation(c),
                affine_mul(
                    [kx, 0.0, 0.0, k, 0.0, 0.0],
                    crate::geom::translation(P::new(-c.x, -c.y)),
                ),
            )
        };
        d.transform(&[i], about(2.0, 2.0)).unwrap();
        let got = d.lettering(i).unwrap();
        assert!((got.size_mm - 16.0).abs() < 0.05, "{}", got.size_mm);
        assert!((got.spacing_mm - spec.spacing_mm * 2.0).abs() < 0.01);
        assert!((got.h_scale - 100.0).abs() < 0.1);
        let b2 = bounds(&d);
        assert!(
            (b2.width() / b.width() - 2.0).abs() < 0.02,
            "{} {}",
            b.width(),
            b2.width()
        );
        assert!((b2.height() / b.height() - 2.0).abs() < 0.02);
        assert!(b2.center().dist(c) < 1.0);
        // Stretched across only: as wide again and a half, the same height.
        d.transform(&[i], about(1.0, 1.5)).unwrap();
        let got = d.lettering(i).unwrap();
        assert!((got.size_mm - 16.0).abs() < 0.05, "{}", got.size_mm);
        assert!((got.h_scale - 150.0).abs() < 0.2, "{}", got.h_scale);
        let b3 = bounds(&d);
        assert!((b3.width() / b2.width() - 1.5).abs() < 0.03);
        assert!((b3.height() / b2.height() - 1.0).abs() < 0.02);
        // And it's still where it was.
        assert!(b3.center().dist(c) < 1.0);
    }

    #[test]
    fn scaled_lettering_can_be_edited_and_moved_and_edited_again() {
        // The glyph scale and where the lettering has been put are one
        // transform on the element; an edit takes them apart again. (It
        // wrote two transforms, which no longer parsed.)
        let mut d = Document::empty();
        let mut spec = TextSpec {
            text: "CAMP".into(),
            size_mm: 10.0,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        let size = |d: &Document, i: usize| {
            let b = svg::shapes_bounds(&d.shapes[i..=i]);
            (b.width(), b.height(), b.center())
        };
        let (w, h, _) = size(&d, i);
        spec.h_scale = 150.0;
        d.set_lettering(i, &spec).unwrap();
        let (w1, h1, _) = size(&d, i);
        assert!((w1 / w - 1.5).abs() < 0.02 && (h1 / h - 1.0).abs() < 0.02);
        // Edited again: still once and a half as wide, not more.
        spec.text = "CAMP".into();
        spec.color = [0, 170, 0];
        d.set_lettering(i, &spec).unwrap();
        let (w2, h2, _) = size(&d, i);
        assert!((w2 - w1).abs() < 1.0 && (h2 - h1).abs() < 1.0, "{w1} {w2}");
        // Moved (the move and the scale become one matrix), then edited:
        // it stays where it was moved to, at the scale it's set to.
        d.transform(&[i], crate::geom::translation(P::new(200.0, -100.0)))
            .unwrap();
        let (_, _, c) = size(&d, i);
        spec.v_scale = 50.0;
        d.set_lettering(i, &spec).unwrap();
        let (w3, h3, c3) = size(&d, i);
        assert!((w3 - w1).abs() < 1.0, "{w1} {w3}");
        assert!((h3 / h - 0.5).abs() < 0.03, "{h} {h3}");
        assert!((c3.x - c.x).abs() < 2.0, "{c:?} {c3:?}");
        // And back to no scale at all.
        spec.h_scale = 100.0;
        spec.v_scale = 100.0;
        d.set_lettering(i, &spec).unwrap();
        let (w4, h4, c4) = size(&d, i);
        assert!((w4 - w).abs() < 1.0 && (h4 - h).abs() < 1.0);
        assert!((c4.x - c.x).abs() < 2.0, "{c:?} {c4:?}");
        // Saved and opened again, it's the same.
        let saved = d.to_svg().unwrap();
        let e = Document::from_svg(&saved, "t", None).unwrap();
        assert!(e.lettering(0).is_some());
    }

    #[test]
    fn editing_keeps_position_and_arcs_bend_the_baseline() {
        let mut d = Document::empty();
        let spec = TextSpec {
            text: "ABC".into(),
            size_mm: 6.0,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (5.0, 5.0)).unwrap();
        d.transform(&[i], crate::geom::translation(P::new(100.0, 0.0)))
            .unwrap();
        let before = svg::shapes_bounds(&d.shapes[i..=i]);
        let wide = TextSpec {
            text: "ABCDEF".into(),
            ..spec.clone()
        };
        d.set_lettering(i, &wide).unwrap();
        let after = svg::shapes_bounds(&d.shapes[i..=i]);
        assert!(after.width() > before.width() * 1.6);
        assert!(
            (after.center().x - before.center().x).abs() < 3.0,
            "stays centered where it was moved"
        );
        assert_eq!(d.lettering(i).unwrap().text, "ABCDEF");

        let flat_h = after.height();
        let arched = TextSpec {
            arc_mm: 20.0,
            ..wide.clone()
        };
        d.set_lettering(i, &arched).unwrap();
        let arc_b = svg::shapes_bounds(&d.shapes[i..=i]);
        assert!(
            arc_b.height() > flat_h * 1.3,
            "arched text is taller: {} vs {flat_h}",
            arc_b.height()
        );
        let mut e = Document::empty();
        let k = e
            .add_lettering(
                &TextSpec {
                    arc_mm: -20.0,
                    ..spec.clone()
                },
                (0.0, 30.0),
            )
            .unwrap();
        let c = svg::shapes_bounds(&e.shapes[k..=k]).center();
        assert!(
            c.dist(P::new(0.0, 300.0)) < 1.5,
            "arched lettering is centered where asked: {c:?}"
        );
        assert_eq!(d.lettering(i).unwrap().arc_mm, 20.0);
        let n_paths = d.to_svg().unwrap().matches("tl-arc-").count();
        let again = TextSpec {
            arc_mm: -20.0,
            ..wide
        };
        d.set_lettering(i, &again).unwrap();
        assert_eq!(
            d.to_svg().unwrap().matches("tl-arc-").count(),
            n_paths,
            "arc path replaced, not duplicated"
        );
    }

    #[test]
    fn incremental_set_lettering_matches_full_import_and_respects_style() {
        // (a) Plain document without <style>/<defs>: incremental set_lettering
        // produces the exact same Shape::geometry and GlyphBoxes as a fresh
        // Document::from_svg(&doc.xml, ...).
        let base = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
          <rect id="frame" x="0" y="0" width="100" height="100" fill="#eeeeee"/>
        </svg>"##;
        let mut doc = Document::from_svg(base, "t", None).unwrap();
        let i = doc
            .add_lettering(
                &TextSpec {
                    text: "C".into(),
                    size_mm: 8.0,
                    ..TextSpec::default()
                },
                (0.0, 0.0),
            )
            .unwrap();
        let mut spec = doc.lettering(i).unwrap();
        for (text, arc) in [("CA", 0.0), ("CAMP", 0.0), ("CAMP", 30.0)] {
            spec.text = text.into();
            spec.arc_mm = arc;
            doc.set_lettering(i, &spec).unwrap();
            let id = doc.shapes[i].id.clone();
            assert!(
                doc.text_trees.contains_key(&id),
                "expected incremental path for {text:?} arc={arc}"
            );
            let fresh = Document::from_svg(&doc.xml, "t", None).unwrap();
            assert_eq!(fresh.offset, doc.offset);
            let j = fresh
                .shapes
                .iter()
                .position(|s| s.id == id)
                .expect("lettering present in fresh import");
            match (&doc.shapes[i].geometry, &fresh.shapes[j].geometry) {
                (
                    Geometry::Fill {
                        rings: r1,
                        rule: rule1,
                    },
                    Geometry::Fill {
                        rings: r2,
                        rule: rule2,
                    },
                ) => {
                    assert_eq!(rule1, rule2, "fill rule for {text:?} arc={arc}");
                    assert_eq!(r1, r2, "geometry rings for {text:?} arc={arc}");
                }
                (
                    Geometry::Stroke {
                        lines: l1,
                        width: w1,
                    },
                    Geometry::Stroke {
                        lines: l2,
                        width: w2,
                    },
                ) => {
                    assert_eq!(l1, l2);
                    assert!((w1 - w2).abs() < 1e-9);
                }
                (a, b) => panic!("geometry variant mismatch: {a:?} vs {b:?}"),
            }
            let (carets, boxes) = doc.carets_and_boxes(i);
            assert_eq!(boxes, fresh.glyph_boxes(j), "glyph boxes for {text:?} arc={arc}");
            assert_eq!(carets.at, fresh.carets(j).at, "carets for {text:?} arc={arc}");
        }

        // (b) When <style> is present in the SVG, incremental path is rejected
        // and full import runs so stylesheet rules are respected.
        let styled = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
          <style>text { letter-spacing: 6px; }</style>
          <rect id="frame" x="0" y="0" width="100" height="100" fill="#eeeeee"/>
        </svg>"##;
        let mut sdoc = Document::from_svg(styled, "t", None).unwrap();
        let si = sdoc
            .add_lettering(
                &TextSpec {
                    text: "AB".into(),
                    size_mm: 8.0,
                    ..TextSpec::default()
                },
                (0.0, 0.0),
            )
            .unwrap();
        let mut sspec = sdoc.lettering(si).unwrap();
        sspec.text = "ABCD".into();
        sdoc.set_lettering(si, &sspec).unwrap();
        assert!(
            sdoc.text_trees.is_empty(),
            "style tag must fall back to full import"
        );
        let sfresh = Document::from_svg(&sdoc.xml, "t", None).unwrap();
        let sj = sfresh
            .shapes
            .iter()
            .position(|s| s.id == sdoc.shapes[si].id)
            .unwrap();
        assert_eq!(sdoc.glyph_boxes(si), sfresh.glyph_boxes(sj));
        // Confirm the <style> letter-spacing rule actually widened the text
        // compared to an unstyled document with the same spec.
        let mut udoc = Document::from_svg(base, "t", None).unwrap();
        let ui = udoc.add_lettering(&sspec, (0.0, 0.0)).unwrap();
        let sw = svg::shapes_bounds(&sdoc.shapes[si..=si]).width();
        let uw = svg::shapes_bounds(&udoc.shapes[ui..=ui]).width();
        assert!(
            sw > uw + 30.0,
            "stylesheet letter-spacing should widen text: styled={sw} vs unstyled={uw}"
        );
    }

    #[test]
    fn set_lettering_syncs_single_line_stroke_width_and_unsynced_params() {
        let mut d = Document::empty();
        let mut spec = TextSpec {
            text: "AB".into(),
            font: "Hershey Sans".into(),
            size_mm: 10.0,
            kind: Kind::Satin,
            ..TextSpec::default()
        };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        assert!(d.shapes[i].is_single_line());
        // Mutate in-memory params without calling sync() first, simulating the
        // Studio inspector changing stroke/satin width before typing, then
        // clearing it back to default.
        for (width, text) in [(Some(2.4), "ABC"), (None, "ABCD")] {
            d.shapes[i].params.width = width;
            spec.text = text.into();
            d.set_lettering(i, &spec).unwrap();
            let fresh = Document::from_svg(&d.xml, "t", None).unwrap();
            assert_eq!(d.shapes[i].params, fresh.shapes[i].params);
            match (&d.shapes[i].geometry, &fresh.shapes[i].geometry) {
                (Geometry::Stroke { width: w1, .. }, Geometry::Stroke { width: w2, .. }) => {
                    assert!((w1 - w2).abs() < 1e-9, "stale stroke width: {w1} vs {w2}");
                }
                (a, b) => panic!("expected stroke geometry, got {a:?} vs {b:?}"),
            }
        }
    }

    #[test]
    fn a_new_text_leaves_its_letters_unlinked_unless_asked() {
        let mut d = Document::empty();
        let spec = TextSpec { text: "Elisa".into(), font: "Oswald".into(), ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        assert_eq!(d.shapes[i].params.link, None);
        assert!(d.letter_marks().is_empty());
        // And it's saved: saving and reopening keeps it.
        let back = Document::from_svg(&d.to_svg().unwrap(), "t", None).unwrap();
        assert_eq!(back.shapes[i].params.link, None);
    }

    #[test]
    fn the_documents_text_link_is_what_a_new_text_gets_and_is_saved() {
        use crate::params::Join;
        let spec = TextSpec { text: "Elisa".into(), font: "Oswald".into(), ..TextSpec::default() };
        let mut d = Document::empty();
        assert_eq!(d.settings.text_link, None);
        assert!(!d.to_svg().unwrap().contains("textlink="));
        let old = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        for (set, want, saved) in [
            (Some(Some((1.5, Join::Run))), Some((1.5, Join::Run)), "textlink=1.5r"),
            (Some(None), None, "textlink=off"),
            (None, None, ""),
        ] {
            d.settings.text_link = set;
            let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
            assert_eq!(d.shapes[i].params.link, want);
            // Texts already there keep theirs.
            assert_eq!(d.shapes[old].params.link, None);
            let svg = d.to_svg().unwrap();
            assert!(svg.contains(saved));
            assert_eq!(Document::from_svg(&svg, "t", None).unwrap().settings.text_link, set);
        }
    }

    #[test]
    fn a_linked_text_adds_no_cuts_or_jumps_inside_its_letters() {
        // In satin, in Fredoka (as `text_in`). In Arial, where these were found, the
        // E has several columns; "Elisa" needed the search for an order of its
        // columns (4 against 1 without it), and the r (stem and arm) that leaves
        // for its neighbour, the fallback from the exit to the plain order.
        for text in ["EF", "Elisa", "fieldstone", "Hello World", "World", "Carla", "Mario", "Embroidery", "Brother"] {
            let mut d = Document::empty();
            let spec = TextSpec { text: text.into(), font: "Fredoka".into(), size_mm: 20.0, ..TextSpec::default() };
            let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
            d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
            let marks = d.letter_places(i, &[]);
            // A run's letter is the one at the middle of its points (the rule of
            // `letter_now`); counts the boundaries (cut or jump) with both runs
            // in the same letter.
            let letter = |r: &crate::design::Run| {
                let n = r.pts.len().max(1) as f64;
                let mid = r.pts.iter().fold(crate::geom::P::default(), |a, &q| a + q) * (1.0 / n);
                crate::design::letter_at(&marks, mid)
            };
            let inside = |design: &crate::design::Design| -> usize {
                design.blocks.iter().flat_map(|b| b.runs.windows(2)).filter(|w| letter(&w[0]) == letter(&w[1])).count()
            };
            let linked = crate::design::plan("p", &d.shapes, &d.plan_options());
            d.shapes[i].params.link = None;
            let plain = crate::design::plan("p", &d.shapes, &d.plan_options());
            assert!(inside(&linked) <= inside(&plain), "{text}: {} > {}", inside(&linked), inside(&plain));
            assert!(linked.trim_count() <= plain.trim_count(), "{text}: trims {} > {}", linked.trim_count(), plain.trim_count());
        }
    }

    /// A text of `kind` at 20 mm in a new document, its letters linked the usual way. In
    /// Fredoka: ZigZag's own, so the same on every machine (the default face isn't).
    fn text_in(text: &str, kind: Kind) -> (Document, usize) {
        let mut d = Document::empty();
        let spec = TextSpec { text: text.into(), font: "Fredoka".into(), size_mm: 20.0, kind, ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
        (d, i)
    }

    /// Whether the straight line from `a` to `b` crosses a stitch of `runs`.
    fn crosses_stitches(runs: &[&crate::design::Run], a: P, b: P) -> bool {
        let side = |p: P, q: P, r: P| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
        runs.iter().any(|r| {
            r.pts.windows(2).any(|w| {
                side(a, b, w[0]) * side(a, b, w[1]) < 0.0 && side(w[0], w[1], a) * side(w[0], w[1], b) < 0.0
            })
        })
    }

    /// The jumps (a run begun with no cut) of the design, as the stitch
    /// it left from, the one it came to, and whether the line crosses what
    /// was sewn before it in the block.
    fn jumps(design: &crate::design::Design) -> Vec<(P, P, bool)> {
        let mut out = Vec::new();
        for b in &design.blocks {
            for k in 1..b.runs.len() {
                if !b.runs[k].trim_before {
                    let (a, c) = (*b.runs[k - 1].pts.last().unwrap(), b.runs[k].pts[0]);
                    let before: Vec<&crate::design::Run> = b.runs[..k].iter().collect();
                    out.push((a, c, crosses_stitches(&before, a, c)));
                }
            }
        }
        out
    }

    #[test]
    fn a_letters_link_never_runs_over_the_stitches_already_sewn() {
        use crate::params::{Join, Link};
        for text in ["Carla", "Mario", "Fred", "Embroidery"] {
            // Every letter says Jump; and a text that links across 12 mm.
            for said in [true, false] {
                let (mut d, i) = text_in(text, Kind::Satin);
                if said {
                    let n = d.letter_places(i, &[]).len();
                    d.shapes[i].params.letters = Some((0..n).map(|k| (k, Link::Jump)).collect());
                } else {
                    d.shapes[i].params.link = Some((12.0, Join::Jump));
                }
                let design = crate::design::plan("p", &d.shapes, &d.plan_options());
                let over = jumps(&design).iter().filter(|j| j.2).count();
                assert_eq!(over, 0, "{text} (said {said}): {over} jumps over sewn stitches");
            }
        }
    }

    #[test]
    fn a_running_stitch_letters_link_never_runs_over_the_stitches_already_sewn() {
        use crate::params::Link;
        // (A running-stitch text has no rows sewn to guard against: its own
        // stitches are what the link mustn't cross.)
        for text in ["Carla", "Mario", "Fred", "Embroidery", "Happy Birthday"] {
            let (mut d, i) = text_in(text, Kind::Run);
            let n = d.letter_places(i, &[]).len();
            d.shapes[i].params.letters = Some((0..n).map(|k| (k, Link::Jump)).collect());
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            let over = jumps(&design).iter().filter(|j| j.2).count();
            assert_eq!(over, 0, "{text}: {over} jumps over sewn stitches");
        }
    }

    #[test]
    fn an_automatic_link_is_no_longer_than_its_limit() {
        // The default limit is 3 mm: a jump may be that plus what the exit
        // and the entry are off the nearest points by.
        let limit = crate::params::DEFAULT_LINK.0 * 10.0 + 2.0 * crate::design::LINK_TOLERANCE;
        for text in ["rrr", "fieldstone", "Brother", "Fred", "Thanks", "Arthur", "Elisa"] {
            let (d, _) = text_in(text, Kind::Satin);
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            for (a, b, _) in jumps(&design) {
                assert!(a.dist(b) <= limit, "{text}: a jump of {:.1} mm", a.dist(b) / 10.0);
            }
        }
    }

    #[test]
    fn a_linked_fill_text_is_no_worse_than_plain() {
        for text in ["Elisa", "fieldstone", "Arthur", "Terry", "Brother"] {
            let (mut d, i) = text_in(text, Kind::Fill);
            let marks = d.letter_places(i, &[]);
            // How many runs each letter is sewn in beyond one (by the middle
            // of the run's points, as `letter_now` has it): the cuts and
            // jumps inside letters. Counted by letter, not by neighbouring
            // runs: a linked text sews a letter's parts one after the other,
            // where plain sews an i's dot elsewhere and pays that cut between
            // letters, so the neighbours differ though the cut is the same.
            let fragments = |design: &crate::design::Design| -> usize {
                let mut n: HashMap<Option<usize>, usize> = HashMap::new();
                for r in design.blocks.iter().flat_map(|b| b.runs.iter()) {
                    let k = r.pts.len().max(1) as f64;
                    let mid = r.pts.iter().fold(P::default(), |a, &q| a + q) * (1.0 / k);
                    *n.entry(crate::design::letter_at(&marks, mid)).or_default() += 1;
                }
                n.values().map(|c| c - 1).sum()
            };
            let runs = |design: &crate::design::Design| design.blocks.iter().map(|b| b.runs.len()).sum::<usize>();
            let linked = crate::design::plan("p", &d.shapes, &d.plan_options());
            d.shapes[i].params.link = None;
            let plain = crate::design::plan("p", &d.shapes, &d.plan_options());
            assert!(fragments(&linked) <= fragments(&plain), "{text}: {} > {}", fragments(&linked), fragments(&plain));
            assert!(runs(&linked) <= runs(&plain), "{text}: runs {} > {}", runs(&linked), runs(&plain));
            assert!(linked.trim_count() <= plain.trim_count(), "{text}: trims {} > {}", linked.trim_count(), plain.trim_count());
        }
    }

    /// The letters of satin text `text` (20 mm) that are cut from the next
    /// though the gap between their outlines is within `mm`: each as the
    /// letter, the gap (mm), and whether linking it anyway (as a letter that
    /// says Jump has it, its exit kept whatever it costs) leaves the cuts as
    /// many: the cut is then only moved inside the letter, and the planner
    /// is right to keep it where it is. Also the cuts the text has, linked
    /// and plain.
    fn missed_links(text: &str, mm: f64) -> (Vec<(usize, f64, bool)>, usize, usize) {
        use crate::params::{Join, Link};
        let (mut d, i) = text_in(text, Kind::Satin);
        d.shapes[i].params.link = None;
        let plain = crate::design::plan("p", &d.shapes, &d.plan_options());
        d.shapes[i].params.link = Some((mm, Join::Jump));
        let marks = d.letter_places(i, &[]);
        // (A run is of the letter its points' middle is in, as `letter_now`
        // has it.)
        let letter = |r: &crate::design::Run| {
            let n = r.pts.len().max(1) as f64;
            let mid = r.pts.iter().fold(P::default(), |a, &q| a + q) * (1.0 / n);
            crate::design::letter_at(&marks, mid)
        };
        // The gap between the outlines of letter `g` and the next (each
        // outline is of the letter its middle is in, as the planner has it).
        let Geometry::Fill { rings, .. } = &d.shapes[i].geometry else { panic!("a satin text is a fill") };
        let of = |g: usize| -> Vec<&Vec<P>> {
            rings
                .iter()
                .filter(|r| {
                    let n = r.len().max(1) as f64;
                    crate::design::letter_at(&marks, r.iter().fold(P::default(), |a, &q| a + q) * (1.0 / n)) == Some(g)
                })
                .collect()
        };
        let near = |p: P, a: P, b: P| {
            let v = b - a;
            let t = if v.dot(v) > 0.0 { ((p - a).dot(v) / v.dot(v)).clamp(0.0, 1.0) } else { 0.0 };
            p.dist(a + v * t)
        };
        let gap = |g: usize| -> f64 {
            let (xs, ys) = (of(g), of(g + 1));
            let to = |from: &[&Vec<P>], onto: &[&Vec<P>]| {
                from.iter()
                    .flat_map(|r| r.iter())
                    .flat_map(|&p| onto.iter().flat_map(move |r| (0..r.len()).map(move |k| near(p, r[k], r[(k + 1) % r.len()]))))
                    .fold(f64::INFINITY, f64::min)
            };
            to(&xs, &ys).min(to(&ys, &xs)) / 10.0
        };
        let linked = crate::design::plan("p", &d.shapes, &d.plan_options());
        let runs: Vec<&crate::design::Run> = linked.blocks.iter().flat_map(|b| b.runs.iter()).collect();
        let mut out = Vec::new();
        for w in runs.windows(2) {
            let (Some(a), Some(b)) = (letter(w[0]), letter(w[1])) else { continue };
            // (The boundary from a letter to the next one in the text.)
            if b != a + 1 || !w[1].trim_before || gap(a) > mm {
                continue;
            }
            // (Linked all the same: no fewer cuts, if it only moves the cut.)
            let mut said = d.clone();
            said.shapes[i].params.letters = Some(vec![(a, Link::Jump)]);
            let said = crate::design::plan("p", &said.shapes, &said.plan_options());
            out.push((a, gap(a), said.trim_count() >= linked.trim_count()));
        }
        (out, linked.trim_count(), plain.trim_count())
    }

    /// The planner's travel for the thread's lead into the h of "Arthur"
    /// (linked 3 mm): travel whose both ends are in the h (letter 3), where
    /// the t's link would never have been.
    fn h_leads(opt: &crate::design::PlanOptions) -> (crate::design::Design, Vec<crate::design::Travel>) {
        use crate::params::{Join, Link};
        let _ = Link::Jump;
        let (mut d, i) = text_in("Arthur", Kind::Satin);
        d.shapes[i].params.link = Some((3.0, Join::Jump));
        let marks = d.letter_places(i, &[]);
        let design = crate::design::plan("p", &d.shapes, opt);
        let leads = design
            .travels
            .iter()
            .filter(|t| {
                let pts = &design.blocks[t.block].runs[t.run].pts;
                let at = |k: usize| crate::design::letter_at(&marks, pts[k]);
                at(t.from) == Some(3) && at(t.to) == Some(3) && pts[t.from].dist(pts[t.to]) > opt.max_jump_no_trim
            })
            .cloned()
            .collect();
        (design, leads)
    }

    #[test]
    fn the_lead_into_a_letter_is_a_recorded_travel_the_checks_can_see() {
        let (d, i) = text_in("Arthur", Kind::Satin);
        let (design, leads) = h_leads(&d.plan_options());
        assert!(!leads.is_empty(), "no lead into the h among {:?}", design.travels);
        let _ = i;
        let exposed = crate::checks::exposed_travel(&design);
        assert!(exposed.is_empty(), "the lead shows: {exposed:?}");
    }

    #[test]
    fn a_lead_is_only_ever_hidden_travel() {
        let (d, _) = text_in("Arthur", Kind::Satin);
        for opt in [
            crate::design::PlanOptions { connect: 300.0, ..d.plan_options() },
            crate::design::PlanOptions { blend: 300.0, ..d.plan_options() },
        ] {
            let (design, _) = h_leads(&opt);
            // Every travel taken in the open or by blending is one the plan
            // says so of (a bridge, a blend): a lead is neither, so it can't
            // have been taken that way.
            let count = |h| design.travels.iter().filter(|t| t.how == h).count();
            assert!(count(crate::design::TravelHow::Open) <= design.bridges.len(), "an open travel with no bridge");
            assert!(count(crate::design::TravelHow::Blend) <= design.blends.len(), "a blend travel with no blend");
        }
    }

    #[test]
    fn a_linked_text_links_the_letters_that_are_within_its_limit() {
        // (Letters with a dot, the i of Elisa, Mario and Michael at 4 mm,
        // can still miss a link within the limit: their chosen order
        // doesn't end at their exit. A known, separate limitation. Elisa's
        // i links at 3 mm only with the stem-in-one-piece columns.)
        // "Arthur": the t and the h are 2.7 mm apart, and the h began in its
        // arch, far from the entry the link goes to (the column search took
        // the way on from the entry as free, under the h's own columns, but
        // the thread was never taken to the entry), so the link was cut: a
        // 19 mm cut for a gap of 2.7. The same for Fred's e and d.
        for (text, mm) in [("Arthur", 4.0), ("Arthur", 3.0), ("Fred", 3.0)] {
            let (missed, linked, plain) = missed_links(text, mm);
            // (Only a letter whose exit can't be had without a cut inside it
            // that plain doesn't make: the r, whose arm and stem take one
            // for the exit.)
            let loose: Vec<_> = missed.iter().filter(|m| !m.2).collect();
            assert!(loose.is_empty(), "{text} at {mm} mm: cut though within the limit (letter, gap mm): {loose:?}");
            assert!(linked <= plain, "{text} at {mm} mm: trims {linked} > {plain}");
        }
        let (missed, linked, plain) = missed_links("Arthur", 4.0);
        assert!(linked < plain, "linking gains nothing: trims {linked} vs {plain}");
        assert!(missed.iter().all(|m| m.0 != 2), "the t and the h are cut: {missed:?}");
        let (missed, ..) = missed_links("Arthur", 3.0);
        assert!(missed.iter().all(|m| m.0 != 2), "the t and the h are cut: {missed:?}");
    }

    /// The point of letter `g`'s outlines nearest letter `h`'s: where the
    /// text's link leaves `g` for `h`.
    fn exit_towards(d: &Document, i: usize, g: usize, h: usize) -> P {
        let marks = d.letter_places(i, &[]);
        let Geometry::Fill { rings, .. } = &d.shapes[i].geometry else { panic!("a satin text is a fill") };
        let of = |g: usize| -> Vec<&Vec<P>> {
            rings
                .iter()
                .filter(|r| {
                    let n = r.len().max(1) as f64;
                    crate::design::letter_at(&marks, r.iter().fold(P::default(), |a, &q| a + q) * (1.0 / n)) == Some(g)
                })
                .collect()
        };
        let near = |p: P, a: P, b: P| {
            let v = b - a;
            let t = if v.dot(v) > 0.0 { ((p - a).dot(v) / v.dot(v)).clamp(0.0, 1.0) } else { 0.0 };
            p.dist(a + v * t)
        };
        let onto = of(h);
        of(g)
            .iter()
            .flat_map(|r| r.iter())
            .map(|&p| {
                let d = onto
                    .iter()
                    .flat_map(|r| (0..r.len()).map(move |k| (r[k], r[(k + 1) % r.len()])))
                    .map(|(a, b)| near(p, a, b))
                    .fold(f64::INFINITY, f64::min);
                (p, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
            .0
    }

    #[test]
    fn an_r_is_sewn_whole_and_leaves_from_its_arms_tip_for_the_t() {
        // "Arthur": the t's crossbar nearly touches the r's arm. The r was
        // (in Arial) sewn arm, then stem, and left from the stem's top for a 10 mm cut
        // to the t, when the arm's tip is a hop from it: the stem is sewn
        // as far as the arm, the thread goes back under the rest of it, and
        // the arm ends at its tip.
        use crate::params::Join;
        let (mut d, i) = text_in("Arthur", Kind::Satin);
        d.shapes[i].params.link = Some((3.0, Join::Jump));
        let marks = d.letter_places(i, &[]);
        let design = crate::design::plan("p", &d.shapes, &d.plan_options());
        // (A run is of the letters it has stitches in: one that goes from
        // the r into the t is of both.)
        let at = |q: P| crate::design::letter_at(&marks, q);
        let has = |r: &crate::design::Run, g: usize| r.pts.iter().any(|&q| at(q) == Some(g));
        let runs: Vec<&crate::design::Run> = design.blocks.iter().flat_map(|b| b.runs.iter()).collect();
        let inside = runs.windows(2).filter(|w| has(w[0], 1) && has(w[1], 1)).count();
        assert_eq!(inside, 0, "a cut or jump inside the r");
        // No run boundary (cut or jump) between the r's last stitch and the
        // t's first: the thread goes from one to the other in a run.
        let (mut last_r, mut first_t) = (None, None);
        for (k, r) in runs.iter().enumerate() {
            for (j, &q) in r.pts.iter().enumerate() {
                if at(q) == Some(1) {
                    last_r = Some((k, j));
                }
                if at(q) == Some(2) && first_t.is_none() {
                    first_t = Some((k, j));
                }
            }
        }
        let (last_r, first_t) = (last_r.unwrap(), first_t.unwrap());
        assert!(last_r.0 == first_t.0, "a cut or jump from the r to the t: {last_r:?} {first_t:?}");
    }

    #[test]
    fn a_linked_satin_letter_leaves_at_its_point_nearest_the_next_and_the_word_has_fewer_trims() {
        use crate::params::Join;
        // (The letter by its place among the letters, and the word's trims
        // unlinked, which linked are fewer. Only the trims count for the r of
        // Terry's end: in Arial, the y after it is beyond its reach.)
        for (text, r, reaches, before) in [
            ("Carla", 2, true, 4),
            ("Mario", 2, true, 7),
            ("Embroidery", 3, true, 11),
            ("Embroidery", 8, true, 11),
            ("Terry", 2, true, 4),
            ("Terry", 3, false, 4),
        ] {
            let (mut d, i) = text_in(text, Kind::Satin);
            let marks = d.letter_places(i, &[]);
            let at = |q: P| crate::design::letter_at(&marks, q);
            d.shapes[i].params.link = Some((3.0, Join::Jump));
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            assert!(design.trim_count() < before, "{text}: trims {} (were {before})", design.trim_count());
            if !reaches {
                continue;
            }
            // The run of the letter's last stitch goes on into the next
            // letter, or ends at the letter's point nearest it with no cut
            // before the next run.
            let runs: Vec<&crate::design::Run> = design.blocks.iter().flat_map(|b| b.runs.iter()).collect();
            let k = runs.iter().rposition(|run| run.pts.iter().any(|&q| at(q) == Some(r))).unwrap();
            let last = runs[k].pts.iter().rposition(|&q| at(q) == Some(r)).unwrap();
            if !runs[k].pts[last..].iter().any(|&q| at(q) == Some(r + 1)) {
                let exit = exit_towards(&d, i, r, r + 1);
                let left = *runs[k].pts.last().unwrap();
                assert!(
                    left.dist(exit) <= crate::design::LINK_TOLERANCE + 5.0,
                    "{text} r#{r}: leaves {:.1} mm from its point nearest the next letter",
                    left.dist(exit) / 10.0
                );
                assert!(!runs[k + 1].trim_before, "{text} r#{r}: cut from the letter to the next");
            }
        }
    }

    /// `text` in `font`, satin at 20 mm, linked at the usual 3 mm jump.
    fn font_text(text: &str, font: &str) -> (Document, usize) {
        let mut d = Document::empty();
        let spec = TextSpec { text: text.into(), font: font.into(), size_mm: 20.0, kind: Kind::Satin, ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
        (d, i)
    }

    /// The gap (mm) between the outlines of letters `g` and `h` of text `i`.
    fn outline_gap(d: &Document, i: usize, g: usize, h: usize) -> f64 {
        let marks = d.letter_places(i, &[]);
        let Geometry::Fill { rings, .. } = &d.shapes[i].geometry else { panic!("a satin text is a fill") };
        let of = |g: usize| -> Vec<&Vec<P>> {
            rings
                .iter()
                .filter(|r| {
                    let n = r.len().max(1) as f64;
                    crate::design::letter_at(&marks, r.iter().fold(P::default(), |a, &q| a + q) * (1.0 / n)) == Some(g)
                })
                .collect()
        };
        let near = |p: P, a: P, b: P| {
            let v = b - a;
            let t = if v.dot(v) > 0.0 { ((p - a).dot(v) / v.dot(v)).clamp(0.0, 1.0) } else { 0.0 };
            p.dist(a + v * t)
        };
        let to = |from: &[&Vec<P>], onto: &[&Vec<P>]| {
            from.iter()
                .flat_map(|r| r.iter())
                .flat_map(|&p| onto.iter().flat_map(move |r| (0..r.len()).map(move |k| near(p, r[k], r[(k + 1) % r.len()]))))
                .fold(f64::INFINITY, f64::min)
        };
        let (xs, ys) = (of(g), of(h));
        to(&xs, &ys).min(to(&ys, &xs)) / 10.0
    }

    /// The cuts of `design` from a letter of text `i` to another, as the two
    /// letters and how far (mm) the thread travels after the cut.
    fn cuts_between_letters(d: &Document, i: usize, design: &crate::design::Design) -> Vec<(usize, usize, f64)> {
        let marks = d.letter_places(i, &[]);
        let mut out = Vec::new();
        for b in &design.blocks {
            for w in b.runs.windows(2) {
                if !w[1].trim_before {
                    continue;
                }
                let (from, to) = (*w[0].pts.last().unwrap(), w[1].pts[0]);
                if let (Some(a), Some(c)) = (crate::design::letter_at(&marks, from), crate::design::letter_at(&marks, to))
                    && a != c
                {
                    out.push((a.min(c), a.max(c), from.dist(to) / 10.0));
                }
            }
        }
        out
    }

    #[test]
    fn a_cut_between_letters_travels_about_the_gap_between_them() {
        // Graduate's "minimum": each letter was left from wherever its
        // columns happened to end and the next begun from wherever its did
        // (travel after a cut of 7 to 16 mm, 73 mm in all) across a gap of
        // 4 mm between the outlines. Now each leaves at the end of a column
        // nearest the next and the next begins at the end nearest that.
        let (d, i) = font_text("minimum", "Graduate");
        let opt = d.plan_options();
        let plain_opt = crate::design::PlanOptions { cut_exits: crate::design::CutExits::Off, ..d.plan_options() };
        let design = crate::design::plan("p", &d.shapes, &opt);
        let plain = crate::design::plan("p", &d.shapes, &plain_opt);
        let cuts = cuts_between_letters(&d, i, &design);
        assert!(!cuts.is_empty(), "no cut between letters");
        for &(g, h, travel) in &cuts {
            let gap = outline_gap(&d, i, g, h);
            assert!(travel <= gap + 1.5, "letters {g}-{h}: travel {travel:.1} mm across a gap of {gap:.1} mm");
        }
        let total = |cuts: &[(usize, usize, f64)]| cuts.iter().map(|c| c.2).sum::<f64>();
        let before = cuts_between_letters(&d, i, &plain);
        assert!(total(&cuts) < 0.6 * total(&before), "travel {:.1} mm, was {:.1}", total(&cuts), total(&before));
        assert!(design.trim_count() <= plain.trim_count(), "trims {} > {}", design.trim_count(), plain.trim_count());
        // (Each leaving letter says where it aimed: a column's end.)
        assert!(design.exits.iter().any(|x| x.letter.is_some() && x.wanted.dist(x.reached) <= crate::design::LINK_TOLERANCE));
    }

    #[test]
    fn leaving_and_entering_at_column_ends_costs_no_letter_more() {
        // Whatever the face, a cut that leaves and enters near the next letter
        // is kept only where no letter is worse for it: crowded needle
        // points, thread off the shape or outside it, cloth left bare, and
        // cuts or jumps, in all, no more than sewn as before.
        for font in ["Graduate", "Righteous", "Fredoka", "Oswald"] {
            for word in ["Elisa", "Mario", "minimum"] {
                let (d, _) = font_text(word, font);
                let now = d.plan_options();
                let before = crate::design::PlanOptions { cut_exits: crate::design::CutExits::Off, ..d.plan_options() };
                let a = crate::design::measure::measured(&d.shapes, &[], &now);
                let b = crate::design::measure::measured(&d.shapes, &[], &before);
                let name = format!("{font} {word}");
                assert!(a.crowded <= b.crowded, "{name}: crowded {} > {}", a.crowded, b.crowded);
                assert!(a.astray <= b.astray && a.outside <= b.outside && a.bare <= b.bare, "{name}: {a:?} vs {b:?}");
                assert!(a.trims <= b.trims && a.exposed <= b.exposed, "{name}: trims {} > {}", a.trims, b.trims);
                let jumps = |o: &crate::design::PlanOptions| {
                    let p = crate::design::plan("p", &d.shapes, o);
                    p.blocks.iter().flat_map(|b| b.runs.iter().skip(1)).filter(|r| !r.trim_before).count()
                };
                assert!(a.trims + jumps(&now) <= b.trims + jumps(&before), "{name}: cuts and jumps");
            }
        }
    }

    #[test]
    fn a_text_with_no_link_is_sewn_as_it_was() {
        // The cuts leave and enter near the next letter only in a text that
        // links: one with no link (as a new text is, unless asked) is left to
        // the planner as it was.
        let (mut d, i) = font_text("minimum", "Graduate");
        d.shapes[i].params.link = None;
        let on = crate::design::plan("p", &d.shapes, &d.plan_options());
        let off = crate::design::plan("p", &d.shapes, &crate::design::PlanOptions { cut_exits: crate::design::CutExits::Off, ..d.plan_options() });
        let stitches = |p: &crate::design::Design| -> Vec<(bool, Vec<P>)> {
            p.blocks.iter().flat_map(|b| b.runs.iter().map(|r| (r.trim_before, r.pts.clone()))).collect()
        };
        assert!(stitches(&on) == stitches(&off), "a text with no link was planned differently");
    }

    /// Letter `c` of `font`, satin at 20 mm with `passes` of underlay, begun
    /// at `from` and ended at `to` (each: left, right, top or bottom of its
    /// outline); the plan, and the two points.
    fn begun_and_ended(font: &str, c: char, passes: u8, from: char, to: char) -> (Vec<(bool, Vec<P>)>, P, P) {
        let mut d = Document::empty();
        let spec = TextSpec { text: c.to_string(), font: font.into(), size_mm: 20.0, kind: Kind::Satin, ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        d.shapes[i].params.link = None;
        let Geometry::Fill { rings, .. } = d.shapes[i].geometry.clone() else { panic!("a satin text is a fill") };
        let pts: Vec<P> = rings.iter().flatten().copied().collect();
        let extreme = |side: char| {
            let key = |p: &P| match side {
                'L' => -p.x,
                'R' => p.x,
                'T' => -p.y,
                _ => p.y,
            };
            *pts.iter().max_by(|a, b| key(a).total_cmp(&key(b))).unwrap()
        };
        let (s, e) = (extreme(from), extreme(to));
        d.shapes[i].params.underlay = None;
        d.shapes[i].params.satin_underlay = Some(passes);
        let g = d.shapes[i].geometry.clone();
        d.shapes[i].params.start = crate::design::outline_param(&g, s);
        d.shapes[i].params.end = crate::design::outline_param(&g, e);
        let design = crate::design::plan("p", &d.shapes, &d.plan_options());
        let runs = design.blocks.iter().flat_map(|b| b.runs.iter().map(|r| (r.trim_before, r.pts.clone()))).collect();
        (runs, s, e)
    }

    #[test]
    fn a_chosen_entry_and_exit_are_kept_whatever_the_underlay() {
        use crate::params::underlay::{CENTER, CONTOUR, ZIGZAG};
        // Oswald's n begun at one end of a stem and ended at the other, or at
        // its two sides: the thread begins at the entry and the top stitching
        // ends at the exit, in one run, with the center line, the contour, the
        // zigzag, any together or none under it. (A column sewn with a center
        // line begins and ends at the same end; the way on from the entry to
        // the first column, hidden under it, and the order the columns are
        // sewn in, make that no matter.)
        for passes in [0, CENTER, CONTOUR, ZIGZAG, CONTOUR | ZIGZAG, CENTER | CONTOUR, CENTER | CONTOUR | ZIGZAG] {
            for (from, to) in [('B', 'T'), ('T', 'B'), ('L', 'R')] {
                let (runs, s, e) = begun_and_ended("Oswald", 'n', passes, from, to);
                let name = format!("underlay {passes:#b}, {from} to {to}");
                assert_eq!(runs.len(), 1, "{name}: a cut or jump inside the letter");
                let first = runs[0].1[0];
                let last = *runs[0].1.last().unwrap();
                assert!(first.dist(s) <= crate::design::LINK_TOLERANCE, "{name}: begins {:.1} mm from the entry", first.dist(s) / 10.0);
                assert!(last.dist(e) <= crate::design::LINK_TOLERANCE, "{name}: ends {:.1} mm from the exit", last.dist(e) / 10.0);
            }
        }
    }

    #[test]
    fn a_letter_ends_beside_the_next_whichever_of_its_strokes_that_takes() {
        // Stem and arch (or arm) overlap by a millimetre, and either may be sewn
        // last: the stem over the end carried under it, or the stroke after the
        // stem, its first rows on top of the stem's. Which is chosen by where the
        // letter then ends. Righteous's "Arthur": its cuts to the A and r end
        // shorter (45 mm in all of travel after them, 57 sewn the other way)
        // with no more trims or jumps, and the junction clean either way: the
        // columns are the same, so seams and skewed stitches are what they were,
        // and no more cloth bare, thread outside, or needle points heaped than
        // a few.
        let (d, i) = font_text("Arthur", "Righteous");
        let now = d.plan_options();
        let plain_opt = crate::design::PlanOptions { cut_exits: crate::design::CutExits::Off, ..d.plan_options() };
        let (a, b) = (crate::design::plan("p", &d.shapes, &now), crate::design::plan("p", &d.shapes, &plain_opt));
        let total = |p: &crate::design::Design| cuts_between_letters(&d, i, p).iter().map(|c| c.2).sum::<f64>();
        assert!(total(&a) <= 0.85 * total(&b), "travel {:.1} mm, was {:.1}", total(&a), total(&b));
        assert!(a.trim_count() <= b.trim_count());
        let (ma, mb) = (
            crate::design::measure::measured(&d.shapes, &[], &now),
            crate::design::measure::measured(&d.shapes, &[], &plain_opt),
        );
        assert!(ma.seams == mb.seams && ma.skewed == mb.skewed, "{ma:?} vs {mb:?}");
        assert!(ma.bare <= mb.bare && ma.outside <= mb.outside && ma.astray <= mb.astray, "{ma:?} vs {mb:?}");
        assert!(ma.crowded <= mb.crowded + 3, "crowded {} vs {}", ma.crowded, mb.crowded);
    }

    #[test]
    fn a_cut_leaves_for_the_letter_after_the_next_too() {
        // EMS Tech's "Ella": each cut left at the end of a column nearest the
        // next letter, and the next begun there, which for the l after the E
        // sewed it from an end that has it finish far from the next l (25 mm of
        // travel after the cuts). The end of the E is chosen with the
        // cut after the l in view, as a hand digitizer ends the E where the whole
        // word is shortest: no more cuts, and the travel after them 19 mm or so.
        let (d, i) = font_text("Ella", "EMS Tech");
        let design = crate::design::plan("p", &d.shapes, &d.plan_options());
        let travel: f64 = cuts_between_letters(&d, i, &design).iter().map(|c| c.2).sum();
        assert!(design.trim_count() <= 3, "{} trims", design.trim_count());
        assert!(travel <= 22.0, "travel after the cuts between letters {travel:.1} mm");
    }

    /// The cuts and the jumps (runs begun with no cut) with both ends in the one
    /// letter of text `i`.
    fn within_letters(d: &Document, i: usize, design: &crate::design::Design) -> (usize, usize) {
        let marks = d.letter_places(i, &[]);
        let (mut cuts, mut jumps) = (0, 0);
        for b in &design.blocks {
            for w in b.runs.windows(2) {
                let (from, to) = (*w[0].pts.last().unwrap(), w[1].pts[0]);
                if crate::design::letter_at(&marks, from) != crate::design::letter_at(&marks, to) {
                    continue;
                }
                if w[1].trim_before { cuts += 1 } else { jumps += 1 }
            }
        }
        (cuts, jumps)
    }

    #[test]
    fn the_parts_of_a_letter_within_the_link_limit_are_joined_by_a_jump() {
        // Oswald's "Elisa" with the limit at 5 mm: the dot of the i is 4.3 mm
        // from its stem, which was a cut inside the letter, as between two
        // letters that far apart it isn't. Now the thread hops from one to the
        // other; and with the limit at 3 mm, under that gap, it's still a cut.
        let (mut d, i) = font_text("Elisa", "Oswald");
        d.shapes[i].params.link = Some((5.0, crate::params::Join::Jump));
        let near = crate::design::plan("p", &d.shapes, &d.plan_options());
        assert_eq!(within_letters(&d, i, &near), (0, 1), "dot and stem within the limit");
        d.shapes[i].params.link = Some((3.0, crate::params::Join::Jump));
        let far = crate::design::plan("p", &d.shapes, &d.plan_options());
        assert_eq!(within_letters(&d, i, &far).0, 1, "dot and stem past the limit");
    }

    #[test]
    fn raising_the_link_limit_does_not_make_a_letters_cut_worse() {
        // Oswald's "Arthur": the h can't leave for a link across its 4.4 mm gap
        // to the u without splitting a stem (it would cost more than it saves), so
        // it ended wherever it ended, and the cut from there ran 8.6 mm in all.
        // A link its letter can't leave for is planned as the cut it is, leaving
        // at the end of a column nearest the next letter; and a bigger limit then
        // never has more cuts or travel than a smaller one.
        let (mut d, i) = font_text("Arthur", "Oswald");
        let at = |d: &mut Document, mm: f64| {
            d.shapes[i].params.link = Some((mm, crate::params::Join::Jump));
            let p = crate::design::plan("p", &d.shapes, &d.plan_options());
            let travel: f64 = p
                .blocks
                .iter()
                .flat_map(|b| b.runs.windows(2))
                .filter(|w| w[1].trim_before)
                .map(|w| w[0].pts.last().unwrap().dist(w[1].pts[0]) / 10.0)
                .sum();
            (p.trim_count(), travel)
        };
        let base = at(&mut d, 3.0);
        assert!(base.1 <= 6.0, "travel after the cuts at 3 mm: {:.1}", base.1);
        for mm in [3.5, 4.0, 4.5, 5.0] {
            let (trims, travel) = at(&mut d, mm);
            assert!(trims <= base.0 && travel <= base.1 + 0.05, "limit {mm}: {trims} trims, {travel:.1} mm after {} and {:.1}", base.0, base.1);
        }
    }

    #[test]
    fn a_satin_shape_told_where_to_begin_and_end_does_both_with_few_cuts() {
        use crate::params::underlay::{CENTER, CONTOUR, ZIGZAG};
        // Oswald's n at 30 mm made outlines (a plain satin shape, not text), begun at
        // the foot of its left stem and ended on the right stem's outer edge, 1.7 mm
        // below where its arch ends: no column ends there, so the last was left to
        // end where it did (1.7 mm from the point asked for, past the tolerance, in
        // three cuts with a center line under it, two with the contour). It's split to end at the
        // point, begun at the entry; and the way on from one column to the next, across
        // the inside of the letter (under what's still to be sewn, a hop of up to 3 mm),
        // is no cut: one run, with any underlay.
        for passes in [0, CENTER, CONTOUR, ZIGZAG] {
            let mut d = Document::empty();
            let spec = TextSpec { text: "n".into(), font: "Oswald".into(), size_mm: 30.0, kind: Kind::Satin, ..TextSpec::default() };
            let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
            d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
            let i = d.expand_lettering(i).unwrap();
            assert!(d.lettering(i).is_none(), "a plain shape");
            d.shapes[i].params.underlay = None;
            d.shapes[i].params.satin_underlay = Some(passes);
            d.shapes[i].params.start = Some(0.01);
            d.shapes[i].params.end = Some(0.3932);
            let g = d.shapes[i].geometry.clone();
            let (s, e) = (crate::design::outline_at(&g, 0.01).unwrap(), crate::design::outline_at(&g, 0.3932).unwrap());
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            let runs: Vec<_> = design.blocks.iter().flat_map(|b| b.runs.iter()).collect();
            let name = format!("underlay {passes:#b}");
            assert!(runs[0].pts[0].dist(s) <= crate::design::LINK_TOLERANCE, "{name}: begins away from the entry");
            let last = *runs.last().unwrap().pts.last().unwrap();
            assert!(last.dist(e) <= crate::design::LINK_TOLERANCE, "{name}: ends {:.1} mm from the exit", last.dist(e) / 10.0);
            assert!(runs.len() == 1, "{name}: {} cuts", runs.len() - 1);
        }
    }

    #[test]
    fn the_hop_between_columns_of_a_told_satin_stays_inside_the_letter() {
        use crate::params::underlay::{CENTER, CONTOUR, ZIGZAG};
        // The same n: the hop from one column to the next, across the notch between the
        // stem's top and the arch's, was a straight stitch over bare fabric. Now it bends
        // at the letter's inner corners: every stitch, sampled along its length, lies
        // within the outline (0.3 mm at most outside it), and it's still one run.
        for passes in [0, CENTER, CONTOUR, ZIGZAG] {
            let mut d = Document::empty();
            let spec = TextSpec { text: "n".into(), font: "Oswald".into(), size_mm: 30.0, kind: Kind::Satin, ..TextSpec::default() };
            let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
            d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
            let i = d.expand_lettering(i).unwrap();
            d.shapes[i].params.underlay = None;
            d.shapes[i].params.satin_underlay = Some(passes);
            d.shapes[i].params.start = Some(0.01);
            d.shapes[i].params.end = Some(0.3932);
            let Geometry::Fill { rings, rule } = d.shapes[i].geometry.clone() else { panic!("a fill") };
            let grown = crate::boolean::offset(&rings, rule, 3.0);
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            let runs: Vec<_> = design.blocks.iter().flat_map(|b| b.runs.iter()).collect();
            assert_eq!(runs.len(), 1, "underlay {passes:#b}: cuts");
            for run in &runs {
                for w in run.pts.windows(2) {
                    let n = (w[0].dist(w[1]) / 2.0).ceil().max(1.0) as usize;
                    for k in 0..=n {
                        let p = w[0].lerp(w[1], k as f64 / n as f64);
                        assert!(crate::geom::point_inside(&grown, crate::geom::FillRule::NonZero, p), "underlay {passes:#b}: stitch {:?}-{:?} leaves the letter at {p:?}", w[0], w[1]);
                    }
                }
            }
        }
    }

    /// `text` of `font`, satin at `size` mm and linked (a 3 mm jump), begun at the left
    /// end of its outline and, if `to` is given (0 to 1), ended there; the plan, and the two
    /// points (the end, if none, the plan's own).
    fn linked_begun_and_ended(text: &str, font: &str, size: f64, to: Option<f64>) -> (crate::design::Design, P, Option<P>) {
        let mut d = Document::empty();
        let spec = TextSpec { text: text.into(), font: font.into(), size_mm: size, kind: Kind::Satin, ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
        let g = d.shapes[i].geometry.clone();
        let Geometry::Fill { rings, .. } = g.clone() else { panic!("a satin text is a fill") };
        let left = *rings.iter().flatten().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        d.shapes[i].params.start = crate::design::outline_param(&g, left);
        d.shapes[i].params.end = to;
        let s = crate::design::outline_at(&g, d.shapes[i].params.start.unwrap()).unwrap();
        let e = to.and_then(|t| crate::design::outline_at(&g, t));
        (crate::design::plan("p", &d.shapes, &d.plan_options()), s, e)
    }

    #[test]
    fn a_linked_text_begins_and_ends_where_it_is_told() {
        // A linked text used to drop a start and end set by hand: Oswald's n
        // at 30 mm began 17 mm from its start and ended 9 mm from its end. The text's start is where its first letter
        // begins, its end where the last ends; the links between the letters stay.
        // (The start and end are fractions along the biggest ring of the outline, so
        // a point is on one letter's: the single letter, and the first of several.)
        for (text, size, to) in [("n", 30.0, Some(0.3932)), ("Elisa", 20.0, None)] {
            let (design, s, e) = linked_begun_and_ended(text, "Oswald", size, to);
            let runs: Vec<_> = design.blocks.iter().flat_map(|b| b.runs.iter()).collect();
            let first = runs[0].pts[0];
            if text == "n" {
                assert_eq!(runs.len(), 1, "n: cuts inside the letter");
            }
            assert!(first.dist(s) <= crate::design::LINK_TOLERANCE, "{text}: begins {:.1} mm from its start", first.dist(s) / 10.0);
            if let Some(e) = e {
                let last = *runs.last().unwrap().pts.last().unwrap();
                assert!(last.dist(e) <= crate::design::LINK_TOLERANCE, "{text}: ends {:.1} mm from its end", last.dist(e) / 10.0);
            }
        }
        // No more cuts than the text sewn the same with the link off, and none more
        // inside its letters.
        let (mut d, i) = font_text("Elisa", "Oswald");
        let g = d.shapes[i].geometry.clone();
        let Geometry::Fill { rings, .. } = g.clone() else { panic!("a satin text is a fill") };
        let left = *rings.iter().flatten().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        d.shapes[i].params.start = crate::design::outline_param(&g, left);
        let on = crate::design::plan("p", &d.shapes, &d.plan_options());
        d.shapes[i].params.link = None;
        let off = crate::design::plan("p", &d.shapes, &d.plan_options());
        assert!(on.trim_count() <= off.trim_count(), "{} trims, {} unlinked", on.trim_count(), off.trim_count());
        assert!(within_letters(&d, i, &on).0 <= within_letters(&d, i, &off).0, "cuts inside letters {:?} vs {:?}", within_letters(&d, i, &on), within_letters(&d, i, &off));
    }

    #[test]
    fn a_text_can_end_on_its_last_letter() {
        // An end marked on the last letter of "Elisa" used to be moved to the E
        // (the only outline start and end were kept along), so the text ended on
        // the wrong letter. Now it's kept on the letter it was marked on, saved and
        // read back as it was, and the text ends there.
        let mut d = Document::empty();
        let spec = TextSpec { text: "Elisa".into(), font: "Oswald".into(), size_mm: 20.0, kind: Kind::Satin, ..TextSpec::default() };
        let i = d.add_lettering(&spec, (0.0, 0.0)).unwrap();
        d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
        let g = d.shapes[i].geometry.clone();
        let Geometry::Fill { rings, .. } = g.clone() else { panic!("a satin text is a fill") };
        let right = *rings.iter().flatten().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let t = crate::design::outline_param(&g, right).unwrap();
        assert!(t >= 1.0, "kept along the E's outline: {t}");
        assert!(crate::design::outline_at(&g, t).unwrap().dist(right) < 1.0);
        let mut p = crate::params::Params::default();
        p.end = Some(t);
        let back = crate::params::Params::parse(&p.tokens().join(" "));
        assert!(crate::design::outline_at(&g, back.end.unwrap()).unwrap().dist(right) < 5.0, "read back elsewhere");
        d.shapes[i].params.end = Some(t);
        let design = crate::design::plan("p", &d.shapes, &d.plan_options());
        let last = *design.blocks.iter().flat_map(|b| b.runs.iter()).last().unwrap().pts.last().unwrap();
        assert!(last.dist(right) <= crate::design::LINK_TOLERANCE, "ends {:.1} mm from its end", last.dist(right) / 10.0);
    }

    #[test]
    fn letters_within_the_link_limit_are_linked_not_cut_whichever_part_of_the_letter_the_exit_is_on() {
        // Oswald's h and u are 2.7 mm apart, within the 3 mm link, but the nearest point of
        // the h is on its shoulder, the side of the right leg's column: no order of the h's
        // columns ends there, so the link was refused and the letters were cut 16 mm apart,
        // from the top of the h's stem. The h now ends at the shoulder (its last column split
        // there) and the thread hops across; and in "humor" the one column of the o split to
        // end beside the r takes the thread back to its far end along the half still to come,
        // not straight across the half sewn (51 rows of finished stitches under the thread).
        for (text, font, cuts) in [("hu", "Oswald", 0), ("humor", "Oswald", 0), ("Sassy", "Fredoka", 0)] {
            let (d, _) = font_text(text, font);
            let design = crate::design::plan("p", &d.shapes, &d.plan_options());
            assert_eq!(design.trim_count(), cuts, "{font} {text}: cuts");
            let shows: Vec<_> = crate::checks::exposed_travel(&design).into_iter().filter(|e| e.rows >= crate::checks::EXPOSED_ROWS).collect();
            assert!(shows.is_empty(), "{font} {text}: thread shows: {shows:?}");
        }
    }

    #[test]
    fn a_text_entered_after_a_cut_is_not_cut_inside_for_where_it_was_entered() {
        // "humor" with "Arthur" above it: the thread is cut between them, so the h was entered
        // at the point nearest Arthur, on its shoulder, the side of a column, and from there it
        // could not reach its exit toward the u: it missed it by 6 mm and was cut inside. The
        // entry is free after a cut, so it's chosen where the h can still reach its exit.
        let mut d = Document::empty();
        for (text, font, size, y) in [("Arthur", "Oswald", 18.0, -68.0), ("humor", "Oswald", 20.0, -38.0)] {
            let spec = TextSpec { text: text.into(), font: font.into(), size_mm: size, kind: Kind::Satin, ..TextSpec::default() };
            let i = d.add_lettering(&spec, (0.0, y)).unwrap();
            d.shapes[i].params.link = Some(crate::params::DEFAULT_LINK);
        }
        let design = crate::design::plan("p", &d.shapes, &d.plan_options());
        let in_humor = |p: P| p.y > -530.0;
        let mut inside = 0;
        for block in &design.blocks {
            for w in block.runs.windows(2) {
                let (from, to) = (*w[0].pts.last().unwrap(), *w[1].pts.first().unwrap());
                if w[1].trim_before && in_humor(from) && in_humor(to) {
                    inside += 1;
                }
            }
        }
        assert_eq!(inside, 0, "cuts inside humor");
    }
}
