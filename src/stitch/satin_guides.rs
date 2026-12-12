//! Authorial satin controls. The outline stays artwork; only derived rails
//! reach the existing satin generator. Directions can be drawn freely;
//! divisions and legacy direction endpoints can reference Bézier segments.
use super::satin::{Rails, pairs};
use crate::bezier::{self, BezPath};
use crate::geom::{
    Affine, FillRule, IDENTITY, P, Polyline, affine_apply, affine_inv, affine_mul, cross,
    point_inside, polyline_length,
};
use std::hash::{Hash, Hasher};

pub const ATTR: &str = "data-zigzag-satin";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bead {
    pub segment: usize,
    pub t: f64,
    pub slice: Option<u64>,
    pub free: Option<P>,
}
impl Bead {
    pub fn free(point: P) -> Self {
        Self {
            free: Some(point),
            ..Self::outline(0, 0.0)
        }
    }

    pub fn outline(segment: usize, t: f64) -> Self {
        Self {
            segment,
            t,
            slice: None,
            free: None,
        }
    }
    pub fn on_slice(slice: u64, t: f64) -> Self {
        Self {
            segment: 0,
            t,
            slice: Some(slice),
            free: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuideLine {
    pub id: u64,
    pub beads: [Bead; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SatinGuides {
    pub angle_lines: Vec<GuideLine>,
    pub slice_lines: Vec<GuideLine>,
    /// Unsupported or corrupt metadata falls back to automatic satin.
    pub invalid: bool,
    pub reverse: bool,
    /// Runtime outline, in the same units as Shape::geometry. Not serialized.
    pub outline: BezPath,
    /// Element coordinates to runtime design coordinates.
    frame: Affine,
}

fn hash_coord(value: f64, state: &mut impl Hasher) {
    // Hash must agree with f64's equality: -0.0 and 0.0 compare equal.
    (if value == 0.0 { 0 } else { value.to_bits() }).hash(state);
}

fn hash_point(point: P, state: &mut impl Hasher) {
    hash_coord(point.x, state);
    hash_coord(point.y, state);
}

impl Hash for Bead {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.segment.hash(state);
        hash_coord(self.t, state);
        self.slice.hash(state);
        if let Some(point) = self.free {
            hash_point(point, state);
        }
    }
}

impl Hash for GuideLine {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
        self.beads.hash(state);
    }
}

impl Hash for SatinGuides {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.angle_lines.hash(state);
        self.slice_lines.hash(state);
        self.invalid.hash(state);
        self.reverse.hash(state);
        self.outline.len().hash(state);
        for path in &self.outline {
            path.closed.hash(state);
            path.anchors.len().hash(state);
            for anchor in &path.anchors {
                hash_point(anchor.p, state);
                hash_point(anchor.h_in, state);
                hash_point(anchor.h_out, state);
            }
        }
    }
}

impl SatinGuides {
    pub fn new(outline: BezPath) -> Self {
        Self {
            angle_lines: vec![],
            slice_lines: vec![],
            invalid: false,
            reverse: false,
            outline,
            frame: IDENTITY,
        }
    }

    pub fn with_frame(mut self, frame: Affine) -> Self {
        self.frame = frame;
        self
    }

    pub fn read(text: &str, outline: BezPath) -> Self {
        Self::read_in_frame(text, outline, IDENTITY)
    }

    pub fn read_in_frame(text: &str, outline: BezPath, frame: Affine) -> Self {
        let mut out = Self::new(outline).with_frame(frame);
        let parsed = (|| -> Option<()> {
            let v: serde_json::Value = serde_json::from_str(text).ok()?;
            let version = v["version"].as_u64()?;
            if version != 1 && version != 2 {
                return None;
            }
            out.invalid = v["invalid"].as_bool()?;
            out.reverse = v["reverse"].as_bool().unwrap_or(false);
            let mut ids = std::collections::HashSet::new();
            for (key, target) in [
                ("angles", &mut out.angle_lines),
                ("slices", &mut out.slice_lines),
            ] {
                for row in v[key].as_array()? {
                    let a = row.as_array()?;
                    if a.len() != 5
                        && a.len() != 7
                        && !(version == 2 && key == "angles" && a.len() == 3)
                    {
                        return None;
                    }
                    let id = a[0].as_u64()?;
                    if !ids.insert(id) {
                        return None;
                    }
                    if a.len() == 3 {
                        let point = |i: usize| -> Option<Bead> {
                            let p = a[i].as_array()?;
                            if p.len() != 2 {
                                return None;
                            }
                            let q = affine_apply(frame, P::new(p[0].as_f64()?, p[1].as_f64()?));
                            (q.x.is_finite() && q.y.is_finite()).then_some(Bead::free(q))
                        };
                        target.push(GuideLine {
                            id,
                            beads: [point(1)?, point(2)?],
                        });
                        continue;
                    }
                    let bead = |i: usize, si: Option<usize>| -> Option<Bead> {
                        let segment = usize::try_from(a[i].as_u64()?).ok()?;
                        let t = a[i + 1].as_f64()?;
                        let slice = si.and_then(|k| a[k].as_u64());
                        (t.is_finite() && (0.0..=1.0).contains(&t)).then_some(Bead {
                            segment,
                            t,
                            slice,
                            free: None,
                        })
                    };
                    let (s0, s1) = if a.len() == 7 {
                        (Some(5), Some(6))
                    } else {
                        (None, None)
                    };
                    target.push(GuideLine {
                        id,
                        beads: [bead(1, s0)?, bead(3, s1)?],
                    });
                }
            }
            Some(())
        })();
        if parsed.is_none() {
            out.invalid = true;
        }
        out
    }

    pub fn text(&self) -> String {
        let inv = affine_inv(self.frame);
        let rows = |lines: &[GuideLine]| {
            lines
                .iter()
                .map(|l| {
                    if l.beads.iter().any(|b| b.free.is_some()) {
                        let local = self.line(l).zip(inv).map(|(line, inv)| {
                            line.map(|point| {
                                let q = affine_apply(inv, point);
                                [(q.x * 1e9).round() / 1e9, (q.y * 1e9).round() / 1e9]
                            })
                        });
                        return match local {
                            Some([a, b]) => serde_json::json!([l.id, a, b]),
                            None => serde_json::json!([l.id, null, null]),
                        };
                    }
                    let t0 = (l.beads[0].t * 1e9).round() / 1e9;
                    let t1 = (l.beads[1].t * 1e9).round() / 1e9;
                    if l.beads[0].slice.is_some() || l.beads[1].slice.is_some() {
                        serde_json::json!([
                            l.id,
                            l.beads[0].segment,
                            t0,
                            l.beads[1].segment,
                            t1,
                            l.beads[0].slice,
                            l.beads[1].slice
                        ])
                    } else {
                        serde_json::json!([l.id, l.beads[0].segment, t0, l.beads[1].segment, t1])
                    }
                })
                .collect::<Vec<_>>()
        };
        let version = if self
            .angle_lines
            .iter()
            .any(|l| l.beads.iter().any(|b| b.free.is_some()))
        {
            2
        } else {
            1
        };
        serde_json::json!({"version":version,"invalid":self.invalid,"reverse":self.reverse,"angles":rows(&self.angle_lines),"slices":rows(&self.slice_lines)}).to_string()
    }

    fn segment_cubic(&self, mut segment: usize) -> Option<[P; 4]> {
        for sub in &self.outline {
            let segs = sub.segments();
            if segment < segs.len() {
                let (a, z) = segs[segment];
                return Some(sub.cubic(a, z));
            }
            segment -= segs.len();
        }
        None
    }

    pub fn point(&self, b: Bead) -> Option<P> {
        if let Some(p) = b.free {
            return Some(p);
        }
        if !b.t.is_finite() || !(0.0..=1.0).contains(&b.t) {
            return None;
        }
        if let Some(sid) = b.slice {
            let l = self.slice_lines.iter().find(|l| l.id == sid)?;
            if l.beads[0].slice.is_some() || l.beads[1].slice.is_some() {
                return None;
            }
            let a = self.point(l.beads[0])?;
            let z = self.point(l.beads[1])?;
            return Some(a.lerp(z, b.t));
        }
        let c = self.segment_cubic(b.segment)?;
        Some(bezier::cubic_at(&c, b.t))
    }

    pub fn line(&self, l: &GuideLine) -> Option<[P; 2]> {
        Some([self.point(l.beads[0])?, self.point(l.beads[1])?])
    }

    /// Closest point on the authorial curve (and optionally on virtual divisions).
    pub fn nearest_for(&self, q: P, allow_slices: bool) -> Option<(Bead, f64)> {
        let mut best: Option<(Bead, f64)> = None;
        let mut offset = 0usize;
        for sub in &self.outline {
            let segs = sub.segments();
            for (local, (a, b)) in segs.iter().copied().enumerate() {
                let c = sub.cubic(a, b);
                let mut t = (0..=64).map(|i| i as f64 / 64.0).min_by(|a, b| {
                    bezier::cubic_at(&c, *a)
                        .dist(q)
                        .total_cmp(&bezier::cubic_at(&c, *b).dist(q))
                })?;
                let (mut lo, mut hi) = ((t - 1.0 / 64.0).max(0.0), (t + 1.0 / 64.0).min(1.0));
                for _ in 0..32 {
                    let (u, v) = ((2.0 * lo + hi) / 3.0, (lo + 2.0 * hi) / 3.0);
                    if bezier::cubic_at(&c, u).dist(q) < bezier::cubic_at(&c, v).dist(q) {
                        hi = v;
                    } else {
                        lo = u;
                    }
                }
                t = (lo + hi) * 0.5;
                let d = bezier::cubic_at(&c, t).dist(q);
                if best.as_ref().is_none_or(|(_, was)| d < *was) {
                    best = Some((Bead::outline(offset + local, t), d));
                }
            }
            offset += segs.len();
        }
        if allow_slices {
            for l in &self.slice_lines {
                let Some([a, b]) = self.line(l) else {
                    continue;
                };
                let d_vec = b - a;
                let len_sq = d_vec.dot(d_vec);
                if len_sq <= 1e-12 {
                    continue;
                }
                let t = ((q - a).dot(d_vec) / len_sq).clamp(0.0, 1.0);
                let d = q.dist(a.lerp(b, t));
                if best.as_ref().is_none_or(|(_, was)| d <= *was) {
                    best = Some((Bead::on_slice(l.id, t), d));
                }
            }
        }
        best
    }

    /// Closest point on the authorial curve, independent of render flattening.
    pub fn nearest(&self, q: P) -> Option<(Bead, f64)> {
        self.nearest_for(q, false)
    }

    pub fn add(&mut self, slice: bool, beads: [Bead; 2]) -> u64 {
        let id = self
            .angle_lines
            .iter()
            .chain(&self.slice_lines)
            .map(|l| l.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .unwrap_or_else(|| {
                (1..=self.angle_lines.len() as u64 + self.slice_lines.len() as u64 + 1)
                    .find(|id| {
                        !self
                            .angle_lines
                            .iter()
                            .chain(&self.slice_lines)
                            .any(|l| l.id == *id)
                    })
                    .unwrap()
            });
        let lines = if slice {
            &mut self.slice_lines
        } else {
            &mut self.angle_lines
        };
        lines.push(GuideLine { id, beads });
        id
    }

    /// Rounding changes segment counts but preserves the identity of the
    /// outline. Project authorial endpoints onto that known replacement.
    /// Free directions are already in the authorial coordinate system.
    pub fn reproject(&mut self, outline: BezPath) {
        let slice_pts: Option<Vec<_>> = self.slice_lines.iter().map(|l| self.line(l)).collect();
        let angle_pts: Option<Vec<_>> = self.angle_lines.iter().map(|l| self.line(l)).collect();
        self.outline = outline;
        let (Some(slice_pts), Some(angle_pts)) = (slice_pts, angle_pts) else {
            self.invalid = true;
            return;
        };
        let slice_beads: Option<Vec<_>> = slice_pts
            .into_iter()
            .map(|p| Some([self.nearest(p[0])?.0, self.nearest(p[1])?.0]))
            .collect();
        let Some(slice_beads) = slice_beads else {
            self.invalid = true;
            return;
        };
        for (line, beads) in self.slice_lines.iter_mut().zip(slice_beads) {
            line.beads = beads;
        }
        let angle_beads: Option<Vec<_>> = self
            .angle_lines
            .iter()
            .zip(angle_pts)
            .map(|(line, p)| {
                let b0 = if line.beads[0].slice.is_some() || line.beads[0].free.is_some() {
                    line.beads[0]
                } else {
                    self.nearest(p[0])?.0
                };
                let b1 = if line.beads[1].slice.is_some() || line.beads[1].free.is_some() {
                    line.beads[1]
                } else {
                    self.nearest(p[1])?.0
                };
                Some([b0, b1])
            })
            .collect();
        let Some(angle_beads) = angle_beads else {
            self.invalid = true;
            return;
        };
        for (line, beads) in self.angle_lines.iter_mut().zip(angle_beads) {
            line.beads = beads;
        }
    }

    pub fn transform(&mut self, m: Affine) {
        self.frame = affine_mul(m, self.frame);
        for bead in self.angle_lines.iter_mut().flat_map(|line| &mut line.beads) {
            bead.free = bead.free.map(|p| affine_apply(m, p));
        }
        self.outline = bezier::transform(&self.outline, m);
    }

    pub fn rails(&self) -> Result<Vec<Rails>, String> {
        if self.invalid {
            return Err(
                "Satin controls need repositioning (invalid data or changed outline topology)."
                    .into(),
            );
        }
        if self.outline.is_empty() || self.outline.iter().any(|s| !s.closed) {
            return Err("Guided satin needs closed outlines.".into());
        }
        let mut regions: Vec<Polyline> = crate::svg::flatten_bez(&self.outline)
            .into_iter()
            .map(|(mut ring, _)| {
                ring.dedup_by(|a, b| a.dist(*b) < 1e-6);
                if ring.len() > 1 && ring[0].dist(*ring.last().unwrap()) < 1e-6 {
                    ring.pop();
                }
                ring
            })
            .collect();
        if regions.iter().any(|ring| ring.len() < 3 || !simple(ring)) {
            return Err("Guided satin needs simple outlines without crossings.".into());
        }
        let mut unbridged = regions.len().saturating_sub(1);
        let mut split_slices = Vec::new();
        let mut all_slices = Vec::new();
        for l in &self.slice_lines {
            let p = self
                .line(l)
                .ok_or_else(|| format!("Division {} has an invalid bead.", l.id))?;
            if all_slices
                .iter()
                .any(|s: &[P; 2]| intersects(s[0], s[1], p[0], p[1]))
            {
                return Err(format!(
                    "Division {} crosses or touches another division.",
                    l.id
                ));
            }
            let found: Vec<_> = regions
                .iter()
                .enumerate()
                .filter_map(|(i, r)| split(r, p).map(|parts| (i, parts)))
                .collect();
            if found.len() == 1 {
                let (i, (a, b)) = found.into_iter().next().unwrap();
                regions.remove(i);
                regions.insert(i, b);
                regions.insert(i, a);
                split_slices.push(p);
                all_slices.push(p);
            } else if regions.len() > 1
                && let Some((ia, ib, a_param, b_param)) = find_bridge(&regions, p)
            {
                let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                let (pa, pb) = if ia < ib {
                    (a_param, b_param)
                } else {
                    (b_param, a_param)
                };
                let rb = regions.remove(hi);
                let ra = regions.remove(lo);
                regions.insert(lo, bridge(&ra, pa, &rb, pb));
                unbridged = unbridged.saturating_sub(1);
                all_slices.push(p);
            } else {
                return Err(format!("Division {} must cross exactly one region.", l.id));
            }
        }
        if unbridged > 0 {
            return Err("Add a virtual division across the hole to open it for satin.".into());
        }
        let adjacent =
            |r: &Polyline, s: &[P; 2]| boundary(r, s[0]).1 <= 1.2 && boundary(r, s[1]).1 <= 1.2;
        let mut edges = vec![vec![]; regions.len()];
        for s in &split_slices {
            let owners: Vec<_> = regions
                .iter()
                .enumerate()
                .filter(|(_, r)| adjacent(r, s))
                .map(|(i, _)| i)
                .collect();
            if owners.len() != 2 {
                return Err("Divisions must form connected regions.".into());
            }
            edges[owners[0]].push(owners[1]);
            edges[owners[1]].push(owners[0]);
        }
        let mut assigned = vec![vec![]; regions.len()];
        for l in &self.angle_lines {
            let p = self
                .line(l)
                .ok_or_else(|| format!("Direction {} has an invalid bead.", l.id))?;
            let free = l.beads.iter().any(|b| b.free.is_some());
            let mut owners = regions.iter().enumerate().flat_map(|(i, r)| {
                if free {
                    free_chords(r, p)
                } else if angle_chord(r, p) {
                    vec![p]
                } else {
                    Vec::new()
                }
                .into_iter()
                .map(move |chord| (i, chord))
            });
            let Some((owner, p)) = owners.next().filter(|_| owners.next().is_none()) else {
                return Err(format!("Direction {} must cross exactly one region.", l.id));
            };
            if assigned[owner]
                .iter()
                .any(|(_, s): &(u64, [P; 2])| intersects(s[0], s[1], p[0], p[1]))
            {
                return Err(format!(
                    "Direction {} crosses or touches another direction.",
                    l.id
                ));
            }
            assigned[owner].push((l.id, p));
        }
        let mut order = Vec::new();
        let start = edges.iter().position(|e| e.len() <= 1).unwrap_or(0);
        let mut stack = vec![start];
        while let Some(at) = stack.pop() {
            if order.contains(&at) {
                continue;
            }
            order.push(at);
            for &next in edges[at].iter().rev() {
                if !order.contains(&next) {
                    stack.push(next);
                }
            }
        }
        if order.len() != regions.len() {
            return Err("Divisions must form a connected sequence.".into());
        }
        let mut rails: Vec<Rails> = order
            .into_iter()
            .map(|i| {
                let caps: Vec<_> = split_slices
                    .iter()
                    .copied()
                    .filter(|slice| adjacent(&regions[i], slice))
                    .collect();
                region_rails(&regions[i], &assigned[i], &caps)
                    .map_err(|e| format!("Region {}: {e}", i + 1))
            })
            .collect::<Result<_, _>>()?;
        if self.reverse {
            rails.reverse();
            rails = rails.iter().map(super::satin::reversed).collect();
        }
        Ok(rails)
    }
}

/// Find the interior span indicated by the drawn line. Extending its ends
/// lets a digitizer grab and move either handle without snapping it to an edge.
fn free_chords(ring: &Polyline, [a, b]: [P; 2]) -> Vec<[P; 2]> {
    let d = b - a;
    let len = d.len();
    if len <= 1e-6 || !len.is_finite() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (&p, &q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let edge = q - p;
        let denom = cross(d, edge);
        if denom.abs() <= 1e-9 {
            continue;
        }
        let u = cross(p - a, d) / denom;
        if (-1e-9..=1.0 + 1e-9).contains(&u) {
            hits.push(cross(p - a, edge) / denom);
        }
    }
    hits.sort_by(f64::total_cmp);
    hits.dedup_by(|x, y| (*x - *y).abs() * len < 1e-6);
    hits.windows(2)
        .filter_map(|span| {
            let (lo, hi) = (span[0], span[1]);
            if hi.min(1.0) - lo.max(0.0) <= 1e-6 {
                return None;
            }
            let p = [a + d * lo, a + d * hi];
            angle_chord(ring, p).then_some(p)
        })
        .collect()
}

fn intersects(a: P, b: P, c: P, d: P) -> bool {
    let (u, v) = (b - a, d - c);
    let den = cross(u, v);
    if den.abs() < 1e-9 {
        return distance_segment(a, c, d) < 1e-6
            || distance_segment(b, c, d) < 1e-6
            || distance_segment(c, a, b) < 1e-6
            || distance_segment(d, a, b) < 1e-6;
    }
    let (t, s) = (cross(c - a, v) / den, cross(c - a, u) / den);
    (-1e-7..=1.0 + 1e-7).contains(&t) && (-1e-7..=1.0 + 1e-7).contains(&s)
}
fn distance_segment(q: P, a: P, b: P) -> f64 {
    let d = b - a;
    let t = if d.dot(d) > 1e-15 {
        ((q - a).dot(d) / d.dot(d)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    q.dist(a.lerp(b, t))
}
fn simple(r: &[P]) -> bool {
    (0..r.len()).all(|i| {
        (i + 1..r.len()).all(|j| {
            j == i + 1
                || (i == 0 && j == r.len() - 1)
                || !intersects(r[i], r[(i + 1) % r.len()], r[j], r[(j + 1) % r.len()])
        })
    })
}
/// Position measured in edge-index units (not arc length), and distance.
fn boundary(r: &[P], q: P) -> (f64, f64) {
    (0..r.len())
        .map(|i| {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let d = b - a;
            let t = if d.dot(d) > 1e-15 {
                ((q - a).dot(d) / d.dot(d)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (i as f64 + t, q.dist(a.lerp(b, t)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0.0, f64::INFINITY))
}
fn chord(r: &Polyline, p: [P; 2]) -> bool {
    if p[0].dist(p[1]) < 0.6 || boundary(r, p[0]).1 > 1.2 || boundary(r, p[1]).1 > 1.2 {
        return false;
    }
    if boundary(r, p[0].lerp(p[1], 0.5)).1 < 0.25 {
        return false;
    }
    // Check every boundary intersection, not only the chord midpoint.
    if (0..r.len()).any(|i| {
        intersects(p[0], p[1], r[i], r[(i + 1) % r.len()])
            && distance_segment(p[0], r[i], r[(i + 1) % r.len()]) > 1.2
            && distance_segment(p[1], r[i], r[(i + 1) % r.len()]) > 1.2
    }) {
        return false;
    }
    (1..16).all(|k| {
        point_inside(
            std::slice::from_ref(r),
            FillRule::EvenOdd,
            p[0].lerp(p[1], k as f64 / 16.0),
        )
    })
}
fn angle_chord(r: &Polyline, p: [P; 2]) -> bool {
    if p[0].dist(p[1]) < 0.6 || boundary(r, p[0]).1 > 1.2 || boundary(r, p[1]).1 > 1.2 {
        return false;
    }
    let mid = p[0].lerp(p[1], 0.5);
    if !point_inside(std::slice::from_ref(r), FillRule::EvenOdd, mid) || boundary(r, mid).1 < 0.15 {
        return false;
    }
    if (0..r.len()).any(|i| {
        intersects(p[0], p[1], r[i], r[(i + 1) % r.len()])
            && distance_segment(p[0], r[i], r[(i + 1) % r.len()]) > 1.2
            && distance_segment(p[1], r[i], r[(i + 1) % r.len()]) > 1.2
    }) {
        return false;
    }
    (1..8).all(|k| {
        let q = p[0].lerp(p[1], k as f64 / 8.0);
        point_inside(std::slice::from_ref(r), FillRule::EvenOdd, q) || boundary(r, q).1 < 0.25
    })
}
fn find_bridge(regions: &[Polyline], p: [P; 2]) -> Option<(usize, usize, f64, f64)> {
    if p[0].dist(p[1]) < 0.6 {
        return None;
    }
    let (ia, (ta, da)) = regions
        .iter()
        .enumerate()
        .map(|(i, r)| (i, boundary(r, p[0])))
        .min_by(|a, b| a.1.1.total_cmp(&b.1.1))?;
    let (ib, (tb, db)) = regions
        .iter()
        .enumerate()
        .map(|(i, r)| (i, boundary(r, p[1])))
        .min_by(|a, b| a.1.1.total_cmp(&b.1.1))?;
    if ia == ib || da > 1.2 || db > 1.2 {
        return None;
    }
    let mid = p[0].lerp(p[1], 0.5);
    if !point_inside(regions, FillRule::EvenOdd, mid) {
        return None;
    }
    for r in regions {
        if (0..r.len()).any(|i| {
            intersects(p[0], p[1], r[i], r[(i + 1) % r.len()])
                && distance_segment(p[0], r[i], r[(i + 1) % r.len()]) > 1.2
                && distance_segment(p[1], r[i], r[(i + 1) % r.len()]) > 1.2
        }) {
            return None;
        }
    }
    Some((ia, ib, ta, tb))
}
fn bridge(ra: &[P], a: f64, rb: &[P], b: f64) -> Polyline {
    let mut out = walk(ra, a, a);
    out.extend(walk(rb, b, b));
    out.dedup_by(|x, y| x.dist(*y) < 1e-7);
    out
}
fn walk(r: &[P], from: f64, to: f64) -> Polyline {
    let n = r.len() as f64;
    let to = if to <= from { to + n } else { to };
    let at = |t: f64| {
        let i = t.floor() as usize % r.len();
        r[i].lerp(r[(i + 1) % r.len()], t.fract())
    };
    let mut out = vec![at(from)];
    let mut k = from.floor() + 1.0;
    while k < to - 1e-9 {
        out.push(r[k as usize % r.len()]);
        k += 1.0;
    }
    out.push(at(to));
    out.dedup_by(|a, b| a.dist(*b) < 1e-7);
    out
}
fn split(r: &Polyline, p: [P; 2]) -> Option<(Polyline, Polyline)> {
    if !chord(r, p) {
        return None;
    }
    let (a, b) = (boundary(r, p[0]).0, boundary(r, p[1]).0);
    Some((walk(r, a, b), walk(r, b, a)))
}
fn arc_at(line: &[P], q: P) -> Option<f64> {
    let mut along = 0.0;
    for w in line.windows(2) {
        let d = w[1] - w[0];
        let len = d.len();
        if distance_segment(q, w[0], w[1]) < 0.6 && len > 1e-9 {
            return Some(along + ((q - w[0]).dot(d) / len).clamp(0.0, len));
        }
        along += len;
    }
    None
}
fn region_rails(r: &Polyline, lines: &[(u64, [P; 2])], caps: &[[P; 2]]) -> Result<Rails, String> {
    if lines.is_empty() {
        return Err("add a stitch direction before generating satin.".into());
    }
    // The direction of an SVG outline is an editing detail. Give derived
    // regions one winding so reversing the outline does not silently reverse
    // the sewing path before `SatinGuides::reverse` is applied.
    let normalized;
    let signed = (0..r.len())
        .map(|i| cross(r[i], r[(i + 1) % r.len()]))
        .sum::<f64>();
    let r = if signed < 0.0 {
        normalized = r.iter().rev().copied().collect();
        &normalized
    } else {
        r
    };
    // Prefer guided_caps (which preserves flat caps/divisions even when
    // direction lines are tilted) and fall back to axial_rails if needed.
    let (a, b) = match guided_caps(r, lines) {
        Ok(rails) => rails,
        Err(guided_err) => return axial_rails(r, lines).map_err(|_| guided_err),
    };
    if !caps.is_empty()
        && let Ok((forced_a, forced_b)) = forced_caps(r, a.clone(), b.clone(), caps)
        && let Ok(rails) = finish_rails(r, lines, forced_a, forced_b)
    {
        return Ok(rails);
    }
    finish_rails(r, lines, a, b).or_else(|guided_err| axial_rails(r, lines).map_err(|_| guided_err))
}

/// A virtual division is a real end of each derived region. Use its two
/// endpoints as that end's rail endpoints; a cap inferred solely from the
/// direction lines can otherwise collapse to a corner and fan stitches
/// across the region. The authorial outline and division stay untouched.
fn forced_caps(
    r: &Polyline,
    a: Polyline,
    b: Polyline,
    caps: &[[P; 2]],
) -> Result<(Polyline, Polyline), String> {
    if caps.is_empty() {
        return Ok((a, b));
    }
    if caps.len() > 2 {
        return Err("a satin region needs at most two virtual ends.".into());
    }
    let (mut start_a, mut start_b) = (*a.first().unwrap(), *b.first().unwrap());
    let (mut end_a, mut end_b) = (*a.last().unwrap(), *b.last().unwrap());
    let mut used = [false; 2];
    for cap in caps {
        // The split is one edge of this region's boundary. Its direction
        // identifies which endpoint belongs to each rail at either end.
        let edge = (0..r.len())
            .find_map(|i| {
                let (u, v) = (r[i], r[(i + 1) % r.len()]);
                let same = u.dist(cap[0]) < 1.2 && v.dist(cap[1]) < 1.2;
                let reverse = u.dist(cap[1]) < 1.2 && v.dist(cap[0]) < 1.2;
                (same || reverse).then_some((u, v))
            })
            .ok_or("virtual division is not a boundary of its region")?;
        let center = edge.0.lerp(edge.1, 0.5);
        let starts = center.dist(start_a.lerp(start_b, 0.5));
        let ends = center.dist(end_a.lerp(end_b, 0.5));
        let at_start = if used[0] {
            false
        } else if used[1] {
            true
        } else {
            starts <= ends
        };
        if at_start {
            start_a = edge.1;
            start_b = edge.0;
            used[0] = true;
        } else {
            end_a = edge.0;
            end_b = edge.1;
            used[1] = true;
        }
    }
    let mut b = walk(r, boundary(r, end_b).0, boundary(r, start_b).0);
    b.reverse();
    Ok((walk(r, boundary(r, start_a).0, boundary(r, end_a).0), b))
}

fn guided_caps(r: &Polyline, lines: &[(u64, [P; 2])]) -> Result<(Polyline, Polyline), String> {
    if lines.is_empty() {
        return Err("add a stitch direction before generating satin.".into());
    }
    let mut endpoints: Vec<_> = lines
        .iter()
        .flat_map(|(_, p)| [(boundary(r, p[0]).0, false), (boundary(r, p[1]).0, true)])
        .collect();
    endpoints.sort_by(|a, b| a.0.total_cmp(&b.0));
    let changes: Vec<_> = (0..endpoints.len())
        .filter(|&i| endpoints[i].1 != endpoints[(i + 1) % endpoints.len()].1)
        .collect();
    if changes.len() != 2 {
        return Err("direction endpoints must follow opposite sides".into());
    }
    let cap = |i: usize| -> (f64, f64) {
        let from = endpoints[i].0;
        let mut to = endpoints[(i + 1) % endpoints.len()].0;
        if to <= from {
            to += r.len() as f64;
        }
        let n = r.len();
        let at_param = |t: f64| {
            let idx = (t.floor() as usize) % n;
            r[idx].lerp(r[(idx + 1) % n], t.fract())
        };
        let mut corners = Vec::new();
        let mut k = from.floor() + 1.0;
        while k < to - 1e-6 {
            let idx = (k as usize) % n;
            let prev = r[(idx + n - 1) % n];
            let curr = r[idx];
            let next = r[(idx + 1) % n];
            let u_in = curr - prev;
            let u_out = next - curr;
            if u_in.len() > 1e-9 && u_out.len() > 1e-9 {
                let dot = (u_in * (1.0 / u_in.len())).dot(u_out * (1.0 / u_out.len()));
                if dot < 0.7 {
                    corners.push(k);
                }
            }
            k += 1.0;
        }
        if let (Some(&first_c), Some(&last_c)) = (corners.first(), corners.last()) {
            let p_from = at_param(from);
            let p_to = at_param(to);
            if p_from.dist(r[(first_c as usize) % n]) > 1e-6
                || p_to.dist(r[(last_c as usize) % n]) > 1e-6
            {
                return (first_c, last_c);
            }
        }
        let gap = walk(r, from, to);
        let half = polyline_length(&gap) * 0.5;
        let mut along = 0.0;
        // Return a boundary parameter, so both rails use exactly the same
        // point and keep the entire curved outline, including round ends.
        let mut t = from;
        while t < to - 1e-9 {
            let next = (t.floor() + 1.0).min(to);
            let segment = walk(r, t, next);
            let len = polyline_length(&segment);
            if along + len >= half && len > 1e-12 {
                let mid = t + (next - t) * (half - along) / len;
                return (mid, mid);
            }
            along += len;
            t = next;
        }
        (to, to)
    };
    let (end_a, end_b) = cap(*changes.iter().find(|&&i| !endpoints[i].1).unwrap());
    let (start_b, start_a) = cap(*changes.iter().find(|&&i| endpoints[i].1).unwrap());
    let a = walk(r, start_a, end_a);
    let mut b = walk(r, end_b, start_b);
    b.reverse();
    Ok((a, b))
}

fn axial_rails(r: &Polyline, lines: &[(u64, [P; 2])]) -> Result<Rails, String> {
    let Some((_, first)) = lines.first() else {
        return Err("add a stitch direction before generating satin.".into());
    };
    let d = first[1] - first[0];
    let v = P::new(-d.y, d.x) * (1.0 / d.len());
    let values: Vec<_> = r.iter().map(|p| p.dot(v)).collect();
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if hi - lo < 0.6 {
        return Err("the region has no column length.".into());
    }
    // Begin at the last vertex of the low cap, following the ring forward.
    let n = r.len();
    let start = (0..n)
        .find(|&i| (values[i] - lo).abs() < 1e-5 && (values[(i + 1) % n] - lo).abs() >= 1e-5)
        .ok_or("ambiguous start cap")?;
    let end = (1..n)
        .map(|k| (start + k) % n)
        .find(|&i| (values[i] - hi).abs() < 1e-5)
        .ok_or("ambiguous end cap")?;
    let end_b = (0..n)
        .find(|&i| (values[i] - hi).abs() < 1e-5 && (values[(i + 1) % n] - hi).abs() >= 1e-5)
        .ok_or("ambiguous end cap")?;
    let start_b = (1..=n)
        .map(|k| (end_b + k) % n)
        .find(|&i| (values[i] - lo).abs() < 1e-5)
        .ok_or("ambiguous start cap")?;
    let mut a = walk(r, start as f64, end as f64);
    let mut b = walk(r, end_b as f64, start_b as f64);
    b.reverse();
    if arc_at(&a, first[0]).is_none() && arc_at(&b, first[0]).is_some() {
        std::mem::swap(&mut a, &mut b);
    }
    finish_rails(r, lines, a, b)
}

fn finish_rails(
    r: &Polyline,
    lines: &[(u64, [P; 2])],
    a: Polyline,
    b: Polyline,
) -> Result<Rails, String> {
    let mut sync = Vec::new();
    for (id, p) in lines {
        let sa = arc_at(&a, p[0]).ok_or_else(|| {
            format!("direction {id}: first bead must be on the same side as the other first beads.")
        })?;
        let sb = arc_at(&b, p[1]).ok_or_else(|| {
            format!(
                "direction {id}: second bead must be on the opposite side; swap its ends if needed."
            )
        })?;
        sync.push((sa, sb));
    }
    sync.sort_by(|a, b| a.0.total_cmp(&b.0));
    if sync
        .windows(2)
        .any(|w| w[1].0 - w[0].0 < 1e-5 || w[1].1 - w[0].1 < 1e-5)
    {
        return Err("direction lines must advance along both sides.".into());
    }
    let (la, lb) = (polyline_length(&a), polyline_length(&b));
    if sync
        .iter()
        .any(|&(x, y)| x <= 1e-5 || y <= 1e-5 || x >= la - 1e-5 || y >= lb - 1e-5)
    {
        return Err("place direction lines inside the column, away from its end caps.".into());
    }
    let rails = Rails {
        a,
        b,
        closed: false,
        sync,
    };
    let area = |p: &[P]| {
        (0..p.len())
            .map(|i| cross(p[i], p[(i + 1) % p.len()]))
            .sum::<f64>()
            .abs()
            * 0.5
    };
    if (area(&rails.outline()[0]) - area(r)).abs() > area(r) * 1e-5 + 0.01 {
        return Err("ambiguous end caps; divide the outline into simpler regions.".into());
    }
    if pairs(&rails, 2.0).into_iter().any(|(a, b)| {
        !chord(r, [a, b])
            && a.dist(b) > 0.6
            && !(0..=16).all(|k| boundary(r, a.lerp(b, k as f64 / 16.0)).1 < 0.6)
    }) {
        return Err(
            "directions would sew outside this region; add a virtual division or adjust the lines."
                .into(),
        );
    }
    Ok(rails)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect() -> SatinGuides {
        SatinGuides::new(bezier::from_svg_d("M0 0H40V100H0Z"))
    }
    fn add(g: &mut SatinGuides, slice: bool, a: P, b: P) {
        let beads = [g.nearest(a).unwrap().0, g.nearest(b).unwrap().0];
        g.add(slice, beads);
    }
    #[test]
    fn satin_guides_curved_letter_c_follows_both_sides() {
        let mut g = SatinGuides::new(bezier::from_svg_d(
            "M100 0 C-30 0 -30 160 100 160 L100 140 C0 140 0 20 100 20 Z",
        ));
        for (a, b) in [
            (P::new(65.0, 3.0), P::new(65.0, 23.0)),
            (P::new(8.0, 40.0), P::new(30.0, 48.0)),
            (P::new(2.5, 80.0), P::new(25.0, 80.0)),
            (P::new(8.0, 120.0), P::new(30.0, 112.0)),
            (P::new(65.0, 157.0), P::new(65.0, 137.0)),
        ] {
            add(&mut g, false, a, b);
        }
        let rails = g.rails().unwrap();
        assert_eq!(rails.len(), 1);
        assert_eq!(rails[0].sync.len(), 5);
        assert!(pairs(&rails[0], 1.0).len() > 100);
    }

    #[test]
    fn satin_guides_single_direction_and_roundtrip() {
        let mut g = rect();
        assert!(g.rails().unwrap_err().contains("add a stitch direction"));
        add(&mut g, false, P::new(0.0, 50.0), P::new(40.0, 50.0));
        let r = g.rails().unwrap();
        assert_eq!(r.len(), 1);
        assert!((polyline_length(&r[0].a) - 100.0).abs() < 1e-4);
        assert!(
            pairs(&r[0], 10.0)
                .iter()
                .all(|(a, b)| (a.y - b.y).abs() < 0.01)
        );
        let saved = SatinGuides::read(&g.text(), g.outline.clone());
        assert_eq!(saved.angle_lines[0].id, g.angle_lines[0].id);
        assert!(
            saved.line(&saved.angle_lines[0]).unwrap()[0]
                .dist(g.line(&g.angle_lines[0]).unwrap()[0])
                < 1e-6
        );
        assert_eq!(saved.rails().unwrap().len(), 1);
    }
    #[test]
    fn satin_guides_virtual_divisions_keep_outline_and_require_each_direction() {
        let mut g = rect();
        let outline = g.outline.clone();
        add(&mut g, true, P::new(0.0, 50.0), P::new(40.0, 50.0));
        add(&mut g, false, P::new(0.0, 25.0), P::new(40.0, 25.0));
        assert!(g.rails().is_err());
        add(&mut g, false, P::new(0.0, 75.0), P::new(40.0, 75.0));
        assert_eq!(g.rails().unwrap().len(), 2);
        assert_eq!(g.outline, outline);
        let before = g.rails().unwrap()[0].a.clone();
        g.slice_lines[0].beads = [
            g.nearest(P::new(0.0, 60.0)).unwrap().0,
            g.nearest(P::new(40.0, 60.0)).unwrap().0,
        ];
        assert_ne!(g.rails().unwrap()[0].a, before);
    }
    #[test]
    fn satin_guides_crossings_and_corrupt_metadata_block() {
        let mut g = rect();
        add(&mut g, false, P::new(0.0, 20.0), P::new(40.0, 80.0));
        add(&mut g, false, P::new(0.0, 80.0), P::new(40.0, 20.0));
        assert!(g.rails().unwrap_err().contains("crosses"));
        for text in ["{}", r#"{"version":2}"#, "bad"] {
            assert!(SatinGuides::read(text, g.outline.clone()).rails().is_err());
        }
    }
}

#[cfg(test)]
mod shape_tests {
    use super::*;
    #[test]
    fn guide_cache_hash_tracks_controls_and_outline() {
        let mut g = SatinGuides::new(bezier::from_svg_d("M0 0H40V100H0Z"));
        let id = g.add(
            false,
            [
                g.nearest(P::new(0.0, 50.0)).unwrap().0,
                g.nearest(P::new(40.0, 50.0)).unwrap().0,
            ],
        );
        let hash = |g: &SatinGuides| {
            let mut state = std::collections::hash_map::DefaultHasher::new();
            g.hash(&mut state);
            state.finish()
        };
        let original = hash(&g);
        let line = g.angle_lines.iter_mut().find(|line| line.id == id).unwrap();
        line.beads[0].t = 0.25;
        assert_ne!(hash(&g), original);
        g.angle_lines.clear();
        assert_ne!(hash(&g), original);
        g.outline[0].anchors[0].p.x = 1.0;
        assert_ne!(hash(&g), original);
        let mut equal_zero = g.clone();
        equal_zero.outline[0].anchors[0].p.y = -0.0;
        assert_eq!(equal_zero, g);
        assert_eq!(hash(&equal_zero), hash(&g));
    }
    #[test]
    fn letter_l_division_caps_and_directions_keep_regular_spacing() {
        let d = crate::document::Document::from_svg(
            include_str!("../../examples/satin-path-letters.svg"),
            "letters",
            None,
        )
        .unwrap();
        let g = d
            .shapes
            .iter()
            .find(|s| s.id == "letter_L_satin")
            .unwrap()
            .satin_guides
            .clone()
            .unwrap();
        let cut = g.line(&g.slice_lines[0]).unwrap();
        let rails = g.rails().unwrap();
        assert_eq!(rails.len(), 2);
        for r in &rails {
            let ends = [
                [*r.a.first().unwrap(), *r.b.first().unwrap()],
                [*r.a.last().unwrap(), *r.b.last().unwrap()],
            ];
            assert!(
                ends.iter().any(|end| {
                    (end[0].dist(cut[0]) < 0.01 && end[1].dist(cut[1]) < 0.01)
                        || (end[0].dist(cut[1]) < 0.01 && end[1].dist(cut[0]) < 0.01)
                }),
                "the virtual division must bound both satin regions: {r:?}"
            );
            let ps = super::super::satin::pairs_leaning(r, 2.0, 0.0);
            assert!(ps.len() > 50);
            assert!(
                ps.windows(2)
                    .all(|w| { w[0].0.dist(w[1].0).max(w[0].1.dist(w[1].1)) < 2.1 }),
                "density should remain steady along the longer rail"
            );
            let [guide] = r.sync.as_slice() else {
                panic!("one direction in each region")
            };
            let (a, b) = (
                super::super::satin::Arc::new(&r.a).at(guide.0),
                super::super::satin::Arc::new(&r.b).at(guide.1),
            );
            let authored = g
                .angle_lines
                .iter()
                .find_map(|line| {
                    let [x, y] = g.line(line).unwrap();
                    ((a.dist(x) < 0.01 && b.dist(y) < 0.01)
                        || (a.dist(y) < 0.01 && b.dist(x) < 0.01))
                        .then_some([x, y])
                })
                .expect("a direction must be honoured by the derived rails");
            // Zig-zag style spaces its rungs three times as far apart. A
            // sampled stitch nearest the guide must still run its way.
            let sampled = super::super::satin::pairs_leaning(r, 6.0, 0.0);
            let nearest = sampled
                .iter()
                .min_by(|x, y| {
                    x.0.lerp(x.1, 0.5)
                        .dist(authored[0].lerp(authored[1], 0.5))
                        .total_cmp(&y.0.lerp(y.1, 0.5).dist(authored[0].lerp(authored[1], 0.5)))
                })
                .unwrap();
            let actual = nearest.1 - nearest.0;
            let wanted = authored[1] - authored[0];
            assert!(
                actual.dot(wanted).abs() / (actual.len() * wanted.len()) > 0.94,
                "stitches near the guide must follow its angle"
            );
        }
    }
    #[test]
    fn satin_guides_manual_elbow_has_distinct_directions_without_new_outlines() {
        let mut g = SatinGuides::new(bezier::from_svg_d("M0 0H120V40H40V120H0Z"));
        let mut add = |slice, a, b| {
            let beads = [g.nearest(a).unwrap().0, g.nearest(b).unwrap().0];
            g.add(slice, beads);
        };
        add(true, P::new(0.0, 0.0), P::new(40.0, 40.0));
        add(false, P::new(80.0, 0.0), P::new(80.0, 40.0));
        add(false, P::new(0.0, 80.0), P::new(40.0, 80.0));
        let r = g.rails().unwrap();
        assert_eq!(r.len(), 2);
        let dirs: Vec<_> = r
            .iter()
            .map(|r| {
                let (a, b) = pairs(r, 5.0)[5];
                (b - a) * (1.0 / (b - a).len())
            })
            .collect();
        assert!(dirs[0].dot(dirs[1]).abs() < 0.8);
        assert_eq!(g.outline.len(), 1);
    }
    #[test]
    fn satin_guides_curved_column_uses_each_authorial_direction() {
        let mut g = SatinGuides::new(bezier::from_svg_d(
            "M0 0C0 30 30 70 30 100L70 100C70 70 40 30 40 0Z",
        ));
        for t in [0.2, 0.5, 0.8] {
            g.add(false, [Bead::outline(0, t), Bead::outline(2, 1.0 - t)]);
        }
        let r = g.rails().unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].sync.len(), 3);
        for l in &g.angle_lines {
            let [a, b] = g.line(l).unwrap();
            assert!(r[0].sync.iter().any(|&(sa, sb)| {
                (arc_at(&r[0].a, a).unwrap() - sa).abs() < 0.01
                    && (arc_at(&r[0].b, b).unwrap() - sb).abs() < 0.01
            }));
        }
    }
    #[test]
    fn satin_guides_letter_r_with_hole_divisions_and_barrier_anchor() {
        let mut g = SatinGuides::new(bezier::from_svg_d(
            "M0 0H65C100 0 105 70 72 82L105 160H78L48 86H26V160H0ZM26 22V66H62C78 66 78 22 62 22Z",
        ));
        // 1. Bridge outer top to hole top.
        let s1 = g.add(
            true,
            [
                g.nearest(P::new(26.0, 0.0)).unwrap().0,
                g.nearest(P::new(26.0, 22.0)).unwrap().0,
            ],
        );
        // 2. Separate bowl from stem+leg.
        let _s2 = g.add(
            true,
            [
                g.nearest(P::new(26.0, 86.0)).unwrap().0,
                g.nearest(P::new(26.0, 66.0)).unwrap().0,
            ],
        );
        // 3. Separate leg from bowl/stem junction.
        let s3 = g.add(
            true,
            [
                g.nearest(P::new(48.0, 86.0)).unwrap().0,
                g.nearest(P::new(72.0, 82.0)).unwrap().0,
            ],
        );
        // Stem directions (one anchored onto barrier s1).
        g.add(
            false,
            [
                g.nearest(P::new(0.0, 11.0)).unwrap().0,
                Bead::on_slice(s1, 0.5),
            ],
        );
        g.add(
            false,
            [
                g.nearest(P::new(0.0, 140.0)).unwrap().0,
                g.nearest(P::new(26.0, 140.0)).unwrap().0,
            ],
        );
        // Bowl directions.
        g.add(
            false,
            [
                g.nearest(P::new(50.0, 0.0)).unwrap().0,
                g.nearest(P::new(50.0, 22.0)).unwrap().0,
            ],
        );
        g.add(
            false,
            [
                g.nearest(P::new(92.0, 44.0)).unwrap().0,
                g.nearest(P::new(74.0, 44.0)).unwrap().0,
            ],
        );
        g.add(
            false,
            [
                g.nearest(P::new(74.0, 72.0)).unwrap().0,
                g.nearest(P::new(62.0, 66.0)).unwrap().0,
            ],
        );
        // Leg directions (one anchored onto barrier s3).
        g.add(
            false,
            [
                Bead::on_slice(s3, 0.2),
                g.nearest(P::new(80.0, 100.0)).unwrap().0,
            ],
        );
        g.add(
            false,
            [
                g.nearest(P::new(66.0, 130.0)).unwrap().0,
                g.nearest(P::new(92.0, 130.0)).unwrap().0,
            ],
        );
        let r = g.rails().unwrap();
        assert_eq!(r.len(), 3);
        let saved = SatinGuides::read(&g.text(), g.outline.clone());
        assert!(!saved.invalid);
        assert_eq!(saved.rails().unwrap().len(), 3);
    }
}
