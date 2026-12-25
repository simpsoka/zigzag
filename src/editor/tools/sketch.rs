//! Reading the standard shape in a freehand stroke, for the Brush's hold
//! gesture: a straight line, rectangle or diamond, triangle, regular
//! polygon, star or ellipse. Anything else is left to the usual smoothing
//! (`bezier::fit_stroke`).
//!
//! The stroke is resampled round its outline and its corners are found
//! (Ramer–Douglas–Peucker on the closed loop). Corners that turn
//! consistently are a convex polygon (four right-ish corners a rectangle,
//! equal sides a diamond, three a triangle, five to eight a regular
//! polygon); corners that alternate are a star. A smooth loop is fitted
//! with an ellipse.

use crate::bezier::{self, Anchor, BezPath, SubPath};
use crate::geom::{cross, P};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

/// What a stroke was read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SketchKind {
    Line,
    Rect,
    Triangle,
    Diamond,
    Polygon(usize),
    Star(usize),
    Ellipse,
}

/// A recognized stroke, its shape in design units.
#[derive(Clone, Debug)]
pub struct Sketch {
    pub kind: SketchKind,
    pub path: BezPath,
}

/// How many samples the closed outline is resampled to.
const SAMPLES: usize = 256;
/// A corner turns at least this much (radians) for a convex polygon.
const MIN_CONVEX_TURN: f64 = 0.55; // ~32°
/// A star's corners turn at least this much, alternating sides.
const MIN_STAR_TURN: f64 = 0.31; // ~18°
/// Below this, a corner is noise in the outline and is dropped.
const COLLINEAR_TURN: f64 = 0.35; // ~20°

/// Recognize `samples` (design units, `px` screen points per design unit).
/// None when the stroke isn't a standard shape.
pub fn recognize(samples: &[P], px: f64) -> Option<Sketch> {
    let mut pts = Vec::with_capacity(samples.len());
    for &p in samples {
        if pts.last().is_none_or(|&q: &P| q.dist(p) > 1e-6) {
            pts.push(p);
        }
    }
    if pts.len() < 2 || !px.is_finite() || px <= 0.0 {
        return None;
    }
    let first = pts[0];
    let last = *pts.last().unwrap();
    let gap = first.dist(last);
    let length: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    if length * px < 12.0 {
        return None;
    }
    let mut min = pts[0];
    let mut max = pts[0];
    for &p in &pts {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let diag = (max.x - min.x).hypot(max.y - min.y);
    if diag * px < 12.0 {
        return None;
    }

    // A stroke that comes back round to where it began (within reason) is
    // a closed shape. Otherwise a straight enough stroke is a line.
    let closes = gap <= (18.0 / px).max(0.13 * diag) && length > gap * 1.5;
    if !closes {
        return line_of(&pts, px);
    }

    let contour = resample_closed(&pts, SAMPLES);
    if contour.len() < 8 {
        return None;
    }
    let area = signed_area(&contour).abs();
    if area < 1e-4 * diag * diag {
        return None;
    }
    let smooth = smooth_closed(&contour, 8);
    let eps = (2.5 / px).max(0.028 * diag);
    let min_edge = (2.0 / px).max(0.01 * diag);
    let mut verts = clean_vertices(closed_vertices(&smooth, eps, min_edge), min_edge);
    let mut poly = polygon_or_star(&verts, &contour);
    // A small dent from a hand's wobble on a side can spoil an otherwise
    // convex shape; take out up to two of them and try again.
    for _ in 0..2 {
        if poly.is_some() {
            break;
        }
        let Some(next) = without_dent(&verts) else {
            break;
        };
        verts = clean_vertices(next, min_edge);
        poly = polygon_or_star(&verts, &contour);
    }
    let ellipse = ellipse_of(&contour, diag);
    match (poly, ellipse) {
        (Some(poly), Some((ellipse, ellipse_err))) => {
            // Both fit (a small circle can look like a polygon after
            // simplification): keep the one closer to the stroke.
            let poly_err = corner_fit_error(&poly.path, &contour);
            if poly_err < ellipse_err * 0.57 {
                Some(poly)
            } else {
                Some(ellipse)
            }
        }
        (Some(poly), None) => Some(poly),
        (None, Some((ellipse, _))) => Some(ellipse),
        (None, None) => None,
    }
}

/// Root-mean-square distance (design units) from the stroke's contour to
/// the straight edges of a corner shape's path.
fn corner_fit_error(path: &BezPath, contour: &[P]) -> f64 {
    let corners: Vec<P> = path
        .iter()
        .flat_map(|sp| sp.anchors.iter().map(|a| a.p))
        .collect();
    let m = corners.len();
    if m < 2 || contour.is_empty() {
        return f64::INFINITY;
    }
    let sum: f64 = contour
        .iter()
        .map(|&q| {
            (0..m)
                .map(|i| dist_segment(q, corners[i], corners[(i + 1) % m]))
                .fold(f64::INFINITY, f64::min)
                .powi(2)
        })
        .sum();
    (sum / contour.len() as f64).sqrt()
}

fn line_of(pts: &[P], px: f64) -> Option<Sketch> {
    let a = pts[0];
    let b = *pts.last()?;
    let chord = a.dist(b);
    if chord * px < 8.0 {
        return None;
    }
    let length: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    if length > chord * 1.25 + 4.0 / px {
        return None;
    }
    let off = (5.0 / px).max(0.055 * chord);
    if pts.iter().any(|&p| dist_segment(p, a, b) > off) {
        return None;
    }
    Some(Sketch {
        kind: SketchKind::Line,
        path: bezier::line(a, b),
    })
}

fn resample_closed(samples: &[P], n: usize) -> Vec<P> {
    let mut pts = samples.to_vec();
    if pts.len() > 1 && pts[0].dist(*pts.last().unwrap()) < 1e-9 {
        pts.pop();
    }
    let m = pts.len();
    if m < 2 {
        return pts;
    }
    let mut seg = Vec::with_capacity(m);
    let mut total = 0.0;
    for i in 0..m {
        let a = pts[i];
        let b = pts[(i + 1) % m];
        let d = a.dist(b);
        seg.push(d);
        total += d;
    }
    if total <= 1e-9 {
        return pts;
    }
    let mut out = Vec::with_capacity(n);
    let mut k = 0usize;
    let mut done = 0.0;
    for i in 0..n {
        let target = total * i as f64 / n as f64;
        while k + 1 < m && done + seg[k] < target {
            done += seg[k];
            k += 1;
        }
        let a = pts[k];
        let b = pts[(k + 1) % m];
        let t = if seg[k] > 1e-12 { ((target - done) / seg[k]).clamp(0.0, 1.0) } else { 0.0 };
        out.push(a.lerp(b, t));
    }
    out
}

fn smooth_closed(pts: &[P], passes: usize) -> Vec<P> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut cur = pts.to_vec();
    for _ in 0..passes {
        let mut next = Vec::with_capacity(n);
        for i in 0..n {
            let a = cur[(i + n - 1) % n];
            let b = cur[i];
            let c = cur[(i + 1) % n];
            next.push((a + b * 2.0 + c) * 0.25);
        }
        cur = next;
    }
    cur
}

fn signed_area(pts: &[P]) -> f64 {
    let n = pts.len();
    let mut a = 0.0;
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        a += p.x * q.y - q.x * p.y;
    }
    a / 2.0
}

fn centroid(pts: &[P]) -> P {
    let n = pts.len();
    if n == 0 {
        return P::default();
    }
    let mut a = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        let cr = p.x * q.y - q.x * p.y;
        a += cr;
        cx += (p.x + q.x) * cr;
        cy += (p.y + q.y) * cr;
    }
    a *= 0.5;
    if a.abs() < 1e-12 {
        let s = pts.iter().fold(P::default(), |s, &p| s + p);
        return s * (1.0 / n as f64);
    }
    P::new(cx / (6.0 * a), cy / (6.0 * a))
}

fn dist_segment(p: P, a: P, b: P) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    if l2 < 1e-18 {
        return p.dist(a);
    }
    let t = ((p - a).dot(d) / l2).clamp(0.0, 1.0);
    p.dist(a + d * t)
}

fn rdp_keep(pts: &[P], eps: f64) -> Vec<usize> {
    let n = pts.len();
    if n <= 2 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    fn rec(pts: &[P], a: usize, b: usize, eps: f64, keep: &mut [bool]) {
        if b <= a + 1 {
            return;
        }
        let (pa, pb) = (pts[a], pts[b]);
        let mut best = 0.0;
        let mut at = None;
        for (i, &pt) in pts.iter().enumerate().take(b).skip(a + 1) {
            let d = dist_segment(pt, pa, pb);
            if d > best {
                best = d;
                at = Some(i);
            }
        }
        if best > eps
            && let Some(i) = at
        {
            keep[i] = true;
            rec(pts, a, i, eps, keep);
            rec(pts, i, b, eps, keep);
        }
    }
    rec(pts, 0, n - 1, eps, &mut keep);
    (0..n).filter(|&i| keep[i]).collect()
}

fn closed_vertices(pts: &[P], eps: f64, min_edge: f64) -> Vec<P> {
    let n = pts.len();
    if n < 4 {
        return Vec::new();
    }
    let p0 = pts[0];
    let far = (1..n).max_by(|&a, &b| pts[a].dist(p0).total_cmp(&pts[b].dist(p0))).unwrap_or(1);
    let chain_a: Vec<P> = pts[..=far].to_vec();
    let mut chain_b: Vec<P> = pts[far..].to_vec();
    chain_b.push(p0);
    let ka = rdp_keep(&chain_a, eps);
    let kb = rdp_keep(&chain_b, eps);
    let mut verts: Vec<P> = ka.iter().map(|&i| chain_a[i]).collect();
    for &i in kb.iter().skip(1) {
        if i + 1 == chain_b.len() {
            continue; // the same point as the start
        }
        verts.push(chain_b[i]);
    }
    // Drop tiny edges and near-straight points (a start in the middle of a
    // side, or two points at a rounded corner).
    loop {
        let m = verts.len();
        if m <= 3 {
            break;
        }
        let short = (0..m).find(|&i| verts[i].dist(verts[(i + 1) % m]) < min_edge);
        if let Some(i) = short {
            verts.remove((i + 1) % m);
            continue;
        }
        let flat = (0..m).find(|&i| turn(verts[(i + m - 1) % m], verts[i], verts[(i + 1) % m]).abs() < COLLINEAR_TURN);
        if let Some(i) = flat {
            verts.remove(i);
            continue;
        }
        break;
    }
    verts
}

/// The signed turn from `a` through `b` to `c` (radians, positive one way).
fn turn(a: P, b: P, c: P) -> f64 {
    let u = b - a;
    let v = c - b;
    cross(u, v).atan2(u.dot(v))
}

fn corner_polygon(pts: &[P]) -> BezPath {
    vec![SubPath {
        anchors: pts.iter().map(|&p| Anchor::corner(p)).collect(),
        closed: true,
    }]
}

/// Tidy the simplified corners: drop a small spur from a stroke that
/// overshot where it closed, fold the two sides of a rounded corner back
/// into one sharp corner, and drop any tiny or straight leftovers.
fn clean_vertices(mut verts: Vec<P>, min_edge: f64) -> Vec<P> {
    loop {
        let m = verts.len();
        if m <= 3 {
            return verts;
        }
        // A short spur that doubles back (an overshoot at the close).
        let mut changed = false;
        for i in 0..m {
            let prev = (i + m - 1) % m;
            let next = (i + 1) % m;
            let (e1, e2) = (verts[i].dist(verts[prev]), verts[i].dist(verts[next]));
            let t = turn(verts[prev], verts[i], verts[next]);
            if t.abs() > 2.0 && e1.min(e2) < e1.max(e2) * 0.3 {
                verts.remove(i);
                changed = true;
                break;
            }
        }
        if changed {
            continue;
        }
        // A rounded corner found as two near vertices on either side of the
        // bend: fold them into the corner where their outer edges meet.
        let mut merged = None;
        for i in 0..m {
            let j = (i + 1) % m;
            let prev = (i + m - 1) % m;
            let next = (j + 1) % m;
            let before = (prev + m - 1) % m;
            let after = (next + 1) % m;
            let ti = turn(verts[prev], verts[i], verts[j]);
            let tj = turn(verts[i], verts[j], verts[next]);
            let outer = verts[prev].dist(verts[i]).min(verts[j].dist(verts[next]));
            let edge = verts[i].dist(verts[j]);
            let combined = ti.abs() + tj.abs();
            // A star's point is bounded by notches that turn the other way,
            // so its two halves can be folded without fear of joining
            // two neighbouring points.
            let between_notches = turn(verts[before], verts[prev], verts[i]).signum()
                == -ti.signum()
                && turn(verts[j], verts[next], verts[after]).signum() == -ti.signum();
            let split = ti.abs().max(tj.abs()) < MIN_CONVEX_TURN;
            let short = edge < outer * 0.65
                || (edge < outer * 0.8
                    && (ti.abs().min(tj.abs()) < MIN_CONVEX_TURN || between_notches))
                || (split && edge < outer);
            if short
                && ti.signum() == tj.signum()
                && combined >= MIN_CONVEX_TURN * 0.75
                && (combined < 2.4 || between_notches)
            {
                let at = line_meeting(verts[prev], verts[i], verts[j], verts[next]).unwrap_or(
                    if ti.abs() >= tj.abs() { verts[i] } else { verts[j] },
                );
                let out: Vec<P> = verts
                    .iter()
                    .enumerate()
                    .filter(|&(k, _)| k != j)
                    .map(|(k, &v)| if k == i { at } else { v })
                    .collect();
                merged = Some(out);
                break;
            }
        }
        if let Some(out) = merged {
            verts = out;
            continue;
        }
        // A tiny edge or a near-straight point (a start in the middle of a
        // side, or a leftover from smoothing).
        if let Some(i) = (0..m).find(|&i| verts[i].dist(verts[(i + 1) % m]) < min_edge) {
            verts.remove((i + 1) % m);
            continue;
        }
        if let Some(i) = (0..m).find(|&i| turn(verts[(i + m - 1) % m], verts[i], verts[(i + 1) % m]).abs() < COLLINEAR_TURN) {
            verts.remove(i);
            continue;
        }
        return verts;
    }
}

/// `verts` without its shallowest inward dent (a vertex turning against
/// the outline), if it has one.
fn without_dent(verts: &[P]) -> Option<Vec<P>> {
    let m = verts.len();
    if m <= 3 {
        return None;
    }
    let turns: Vec<f64> = (0..m)
        .map(|i| turn(verts[(i + m - 1) % m], verts[i], verts[(i + 1) % m]))
        .collect();
    let orient = turns.iter().sum::<f64>().signum();
    let (i, _) = turns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.signum() != orient && t.abs() < 0.9)
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    let mut out = verts.to_vec();
    out.remove(i);
    Some(out)
}

/// Where the infinite lines through `a1`-`a2` and `b1`-`b2` meet, when
/// they do near the vertices they came from.
fn line_meeting(a1: P, a2: P, b1: P, b2: P) -> Option<P> {
    let d1 = a2 - a1;
    let d2 = b2 - b1;
    let den = cross(d1, d2);
    if den.abs() < 1e-12 {
        return None;
    }
    let q = b1 - a1;
    let t = cross(q, d2) / den;
    let u = cross(q, d1) / den;
    ((-0.75..=1.75).contains(&t) && (-0.75..=1.75).contains(&u)).then(|| a1 + d1 * t)
}

fn polygon_or_star(verts: &[P], contour: &[P]) -> Option<Sketch> {
    let m = verts.len();
    if !(3..=24).contains(&m) {
        return None;
    }
    let turns: Vec<f64> = (0..m)
        .map(|i| turn(verts[(i + m - 1) % m], verts[i], verts[(i + 1) % m]))
        .collect();
    if turns.iter().any(|t| t.abs() < MIN_STAR_TURN) {
        return None;
    }
    let orient = turns.iter().sum::<f64>().signum();
    let all_convex = turns
        .iter()
        .all(|&t| t.abs() >= MIN_CONVEX_TURN && t.signum() == orient);
    if all_convex {
        if m > 8 {
            return None;
        }
        return convex_polygon(verts, &turns, contour);
    }
    // A star: corners alternate between the points (turning with the
    // outline) and the notches between them (turning back).
    if m < 6 || !m.is_multiple_of(2) || m > 24 {
        return None;
    }
    let alternating = turns.iter().enumerate().all(|(i, &t)| {
        let want = if i % 2 == 0 { orient } else { -orient };
        t.signum() == want && t.abs() >= MIN_STAR_TURN
    });
    if !alternating {
        return None;
    }
    star_of(verts, &turns, orient, contour)
}

fn convex_polygon(verts: &[P], turns: &[f64], contour: &[P]) -> Option<Sketch> {
    let m = verts.len();
    if m == 4 {
        let sides: Vec<f64> = (0..4).map(|i| verts[i].dist(verts[(i + 1) % 4])).collect();
        let mean = sides.iter().sum::<f64>() / 4.0;
        let similar = mean > 1e-9 && sides.iter().all(|s| (*s - mean).abs() <= mean * 0.22);
        let right = turns.iter().all(|t| (t.abs() - FRAC_PI_2).abs() < 0.48);
        if right {
            let mut cs = 0.0;
            let mut sn = 0.0;
            for i in 0..4 {
                let e = verts[(i + 1) % 4] - verts[i];
                let a = e.y.atan2(e.x);
                cs += (4.0 * a).cos();
                sn += (4.0 * a).sin();
            }
            let theta = sn.atan2(cs) / 4.0;
            // A square stood on its corner is a diamond; a rectangle at an
            // angle is still a rectangle, turned.
            if similar && (theta.abs() - FRAC_PI_4).abs() < 0.24 {
                return Some(Sketch {
                    kind: SketchKind::Diamond,
                    path: diamond_path(verts),
                });
            }
            return Some(Sketch {
                kind: SketchKind::Rect,
                path: oriented_rect(verts, theta),
            });
        }
        // A rhombus: four equal sides (and so perpendicular diagonals).
        let c = verts.iter().fold(P::default(), |s, &p| s + p) * 0.25;
        let d1 = (verts[0] - verts[2]) * 0.5;
        let d2 = (verts[1] - verts[3]) * 0.5;
        let (l1, l2) = (d1.len(), d2.len());
        let perp = l1 > 1e-9 && l2 > 1e-9 && d1.dot(d2).abs() / (l1 * l2) < 0.4;
        let ratio = if l1.max(l2) > 1e-9 { l1.min(l2) / l1.max(l2) } else { 0.0 };
        if similar && perp && ratio > 0.1 {
            return Some(Sketch {
                kind: SketchKind::Diamond,
                path: corner_polygon(&[c + d1, c + d2, c - d1, c - d2]),
            });
        }
        return None;
    }
    if m == 3 {
        return Some(Sketch {
            kind: SketchKind::Triangle,
            path: corner_polygon(verts),
        });
    }
    if !(5..=8).contains(&m) {
        return None;
    }
    let c = centroid(contour);
    let mut cs = 0.0;
    let mut sn = 0.0;
    let mut r = 0.0;
    let k = m as f64;
    for &v in verts {
        let d = v - c;
        r += d.len();
        let a = d.y.atan2(d.x);
        cs += (k * a).cos();
        sn += (k * a).sin();
    }
    r /= k;
    if r <= 1e-9 || cs.hypot(sn) <= 1e-9 {
        return None;
    }
    let phase = sn.atan2(cs) / k;
    Some(Sketch {
        kind: SketchKind::Polygon(m),
        path: bezier::polygon(c, r, m, phase),
    })
}

fn oriented_rect(verts: &[P], mut theta: f64) -> BezPath {
    if theta.abs() < 0.035 || (theta.abs() - FRAC_PI_2).abs() < 0.035 {
        theta = 0.0;
    }
    let (co, si) = theta.sin_cos();
    let u = P::new(co, si);
    let v = P::new(-si, co);
    let mut min_u = f64::INFINITY;
    let mut max_u = f64::NEG_INFINITY;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &p in verts {
        let a = p.dot(u);
        let b = p.dot(v);
        min_u = min_u.min(a);
        max_u = max_u.max(a);
        min_v = min_v.min(b);
        max_v = max_v.max(b);
    }
    let local = bezier::rect(P::new(min_u, min_v), P::new(max_u, max_v), 0.0);
    bezier::transform(&local, [co, si, -si, co, 0.0, 0.0])
}

fn diamond_path(verts: &[P]) -> BezPath {
    let c = verts.iter().fold(P::default(), |s, &p| s + p) * 0.25;
    let d1 = (verts[0] - verts[2]) * 0.5;
    let d2 = (verts[1] - verts[3]) * 0.5;
    corner_polygon(&[c + d1, c + d2, c - d1, c - d2])
}

fn star_of(verts: &[P], turns: &[f64], orient: f64, contour: &[P]) -> Option<Sketch> {
    let m = verts.len();
    let n = m / 2;
    if !(3..=12).contains(&n) {
        return None;
    }
    let c = centroid(contour);
    let mut outer = Vec::new();
    let mut inner = Vec::new();
    for (i, &v) in verts.iter().enumerate() {
        let r = v.dist(c);
        if turns[i].signum() == orient {
            outer.push((v - c, r));
        } else {
            inner.push(r);
        }
    }
    if outer.len() != n || inner.len() != n {
        return None;
    }
    let r_out = outer.iter().map(|x| x.1).sum::<f64>() / n as f64;
    let r_in = inner.iter().sum::<f64>() / n as f64;
    if r_out <= 1e-9 || r_in / r_out < 0.12 || r_in / r_out > 0.88 {
        return None;
    }
    let k = n as f64;
    let (mut cs, mut sn) = (0.0, 0.0);
    for (d, _) in &outer {
        let a = d.y.atan2(d.x);
        cs += (k * a).cos();
        sn += (k * a).sin();
    }
    if cs.hypot(sn) <= 1e-9 {
        return None;
    }
    let phase = sn.atan2(cs) / k;
    Some(Sketch {
        kind: SketchKind::Star(n),
        path: bezier::star(c, r_out, r_in, n, phase),
    })
}

fn ellipse_of(contour: &[P], diag: f64) -> Option<(Sketch, f64)> {
    let c = centroid(contour);
    let n = contour.len() as f64;
    let mut cxx = 0.0;
    let mut cyy = 0.0;
    let mut cxy = 0.0;
    for &p in contour {
        let d = p - c;
        cxx += d.x * d.x;
        cyy += d.y * d.y;
        cxy += d.x * d.y;
    }
    cxx /= n;
    cyy /= n;
    cxy /= n;
    let mut theta = 0.5 * (2.0 * cxy).atan2(cxx - cyy);
    // A round enough circle has no axes to speak of: keep it upright.
    let tr = cxx + cyy;
    let det = ((cxx - cyy) * (cxx - cyy) / 4.0 + cxy * cxy).max(0.0).sqrt();
    if tr > 1e-12 && det / tr < 0.06 {
        theta = 0.0;
    }
    let (co, si) = theta.sin_cos();
    let u = P::new(co, si);
    let v = P::new(-si, co);
    let mut min_u = f64::INFINITY;
    let mut max_u = f64::NEG_INFINITY;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &p in contour {
        let d = p - c;
        let a = d.dot(u);
        let b = d.dot(v);
        min_u = min_u.min(a);
        max_u = max_u.max(a);
        min_v = min_v.min(b);
        max_v = max_v.max(b);
    }
    let mid_u = (min_u + max_u) / 2.0;
    let mid_v = (min_v + max_v) / 2.0;
    let a = (max_u - min_u) / 2.0;
    let b = (max_v - min_v) / 2.0;
    if a <= 1e-9 || b <= 1e-9 || a.min(b) * 2.0 < diag * 0.02 {
        return None;
    }
    let center = c + u * mid_u + v * mid_v;
    let mut sum = 0.0;
    let mut max_err: f64 = 0.0;
    for &p in contour {
        let d = p - center;
        let x = d.dot(u) / a;
        let y = d.dot(v) / b;
        let err = (x * x + y * y).sqrt() - 1.0;
        sum += err * err;
        max_err = max_err.max(err.abs());
    }
    let rms = (sum / n).sqrt();
    if rms > 0.06 || max_err > 0.14 {
        return None;
    }
    let local = bezier::ellipse(P::new(-a, -b), P::new(a, b));
    let path = bezier::transform(&local, [co, si, -si, co, center.x, center.y]);
    Some((
        Sketch {
            kind: SketchKind::Ellipse,
            path,
        },
        rms * (a + b) * 0.5,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn sample(points: &[P], per: usize) -> Vec<P> {
        let mut out = Vec::new();
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            for k in 0..per {
                out.push(a.lerp(b, k as f64 / per as f64));
            }
        }
        out.push(points[0]);
        out
    }

    fn rect_pts(w: f64, h: f64) -> Vec<P> {
        sample(
            &[P::new(0.0, 0.0), P::new(w, 0.0), P::new(w, h), P::new(0.0, h)],
            20,
        )
    }

    #[test]
    fn reads_a_rectangle_and_a_diamond() {
        let r = recognize(&rect_pts(240.0, 140.0), 1.0).expect("rectangle");
        assert_eq!(r.kind, SketchKind::Rect);
        assert_eq!(r.path[0].anchors.len(), 4);
        assert!(r.path[0].closed);
        let d = recognize(
            &sample(
                &[P::new(100.0, 0.0), P::new(200.0, 100.0), P::new(100.0, 200.0), P::new(0.0, 100.0)],
                20,
            ),
            1.0,
        )
        .expect("diamond");
        assert_eq!(d.kind, SketchKind::Diamond);
        assert_eq!(d.path[0].anchors.len(), 4);
    }

    #[test]
    fn reads_a_triangle_and_a_star() {
        let t = recognize(
            &sample(&[P::new(100.0, 0.0), P::new(200.0, 180.0), P::new(0.0, 180.0)], 20),
            1.0,
        )
        .expect("triangle");
        assert_eq!(t.kind, SketchKind::Triangle);
        assert_eq!(t.path[0].anchors.len(), 3);
        let mut star = Vec::new();
        for k in 0..10 {
            let a = -FRAC_PI_2 + k as f64 * TAU / 10.0;
            let r = if k % 2 == 0 { 120.0 } else { 55.0 };
            star.push(P::new(a.cos() * r, a.sin() * r));
        }
        let s = recognize(&sample(&star, 10), 1.0).expect("star");
        assert_eq!(s.kind, SketchKind::Star(5));
        assert_eq!(s.path[0].anchors.len(), 10);
    }

    #[test]
    fn reads_a_polygon_an_ellipse_and_a_line() {
        let hex = bezier::polygon(P::new(50.0, 60.0), 100.0, 6, 0.2);
        let mut pts: Vec<P> = Vec::new();
        for sp in &hex {
            for (a, b) in sp.segments() {
                pts.extend(bezier::sample(&sp.cubic(a, b), 12));
            }
        }
        let h = recognize(&pts, 1.0).expect("hexagon");
        assert_eq!(h.kind, SketchKind::Polygon(6));
        let circle: Vec<P> = (0..=64)
            .map(|k| {
                let a = k as f64 * TAU / 64.0;
                P::new(80.0 + a.cos() * 60.0, 70.0 + a.sin() * 40.0)
            })
            .collect();
        let c = recognize(&circle, 1.0).expect("ellipse");
        assert_eq!(c.kind, SketchKind::Ellipse);
        assert_eq!(c.path[0].anchors.len(), 4);
        let line = recognize(&[P::new(0.0, 0.0), P::new(50.0, 2.0), P::new(100.0, 0.0)], 1.0)
            .expect("line");
        assert_eq!(line.kind, SketchKind::Line);
    }

    #[test]
    fn reads_hand_drawn_shapes_with_wobble_and_rounded_corners() {
        fn poly(points: &[P], step: f64, overshoot: f64) -> Vec<P> {
            let mut pts = Vec::new();
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                let n = ((a.dist(b) / step).ceil() as usize).max(2);
                for k in 0..n {
                    pts.push(a.lerp(b, k as f64 / n as f64));
                }
            }
            if overshoot > 0.0 {
                let dir = points[1] - points[0];
                let len = dir.len().max(1e-9);
                for k in 1..=(overshoot / step).ceil() as usize {
                    pts.push(points[0] + dir * ((k as f64 * step).min(overshoot) / len));
                }
            } else {
                pts.push(points[0]);
            }
            pts
        }
        fn wobble(pts: &[P], amp: f64) -> Vec<P> {
            pts.iter()
                .enumerate()
                .map(|(i, p)| {
                    let t = i as f64;
                    let dx = ((t * 0.37 + 1.3).sin() * 0.6 + (t * 1.13 + 2.1).cos() * 0.4) * amp;
                    let dy = ((t * 0.41 + 0.7).cos() * 0.6 + (t * 0.97 + 1.9).sin() * 0.4) * amp;
                    P::new(p.x + dx, p.y + dy)
                })
                .collect()
        }
        fn rotate(pts: &[P], deg: f64) -> Vec<P> {
            let (s, c) = deg.to_radians().sin_cos();
            pts.iter().map(|p| P::new(p.x * c - p.y * s, p.x * s + p.y * c)).collect()
        }
        let rect = [P::new(0., 0.), P::new(240., 0.), P::new(240., 140.), P::new(0., 140.)];
        let mut r = wobble(&poly(&rect, 4.0, 10.0), 4.0);
        assert_eq!(recognize(&r, 1.0).expect("rectangle").kind, SketchKind::Rect);
        r = rotate(&poly(&rect, 4.0, 0.0), 45.0);
        assert_eq!(recognize(&r, 1.0).expect("turned rectangle").kind, SketchKind::Rect);
        let square = [P::new(0., 0.), P::new(200., 0.), P::new(200., 200.), P::new(0., 200.)];
        let diamond = rotate(&poly(&square, 4.0, 0.0), 45.0);
        assert_eq!(recognize(&diamond, 1.0).expect("diamond").kind, SketchKind::Diamond);
        let cut = [
            P::new(0., 20.), P::new(20., 0.), P::new(220., 0.), P::new(240., 20.),
            P::new(240., 120.), P::new(220., 140.), P::new(20., 140.), P::new(0., 120.),
        ];
        let c = wobble(&poly(&cut, 4.0, 0.0), 3.0);
        assert_eq!(recognize(&c, 1.0).expect("rounded rectangle").kind, SketchKind::Rect);
        let tri = [P::new(100., 0.), P::new(200., 180.), P::new(0., 180.)];
        let t = wobble(&poly(&tri, 4.0, 0.0), 4.0);
        assert_eq!(recognize(&t, 1.0).expect("triangle").kind, SketchKind::Triangle);
        let rhombus = [P::new(100., 0.), P::new(200., 150.), P::new(100., 300.), P::new(0., 150.)];
        let d = wobble(&poly(&rhombus, 4.0, 0.0), 4.0);
        assert_eq!(recognize(&d, 1.0).expect("rhombus").kind, SketchKind::Diamond);
        let hex: Vec<P> = (0..6)
            .map(|k| {
                let a = k as f64 * TAU / 6.0 + 0.2;
                P::new(a.cos() * 100.0, a.sin() * 100.0)
            })
            .collect();
        let h = wobble(&poly(&hex, 3.0, 0.0), 4.0);
        assert_eq!(recognize(&h, 1.0).expect("hexagon").kind, SketchKind::Polygon(6));
        let mut star = Vec::new();
        for k in 0..10 {
            let a = -FRAC_PI_2 + k as f64 * TAU / 10.0;
            let rad = if k % 2 == 0 { 120.0 } else { 55.0 };
            star.push(P::new(a.cos() * rad, a.sin() * rad));
        }
        let s = wobble(&poly(&star, 3.0, 0.0), 4.0);
        assert_eq!(recognize(&s, 1.0).expect("star").kind, SketchKind::Star(5));
        let circle: Vec<P> = (0..=120)
            .map(|k| {
                let a = k as f64 * TAU / 120.0;
                let rad = 100.0 * (1.0 + 0.04 * (a * 3.0).sin());
                P::new(a.cos() * rad, a.sin() * rad)
            })
            .collect();
        let c = wobble(&circle, 4.0);
        assert_eq!(recognize(&c, 1.0).expect("circle").kind, SketchKind::Ellipse);
    }

    #[test]
    fn a_wiggle_is_not_a_shape() {
        let wiggle: Vec<P> = (0..80)
            .map(|k| {
                let t = k as f64 / 79.0;
                P::new(t * 240.0, (t * TAU * 3.0).sin() * 35.0)
            })
            .collect();
        assert!(recognize(&wiggle, 1.0).is_none());
    }
}
