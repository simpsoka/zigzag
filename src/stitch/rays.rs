//! Contour fill's rows as rays: out from a middle, like a sunburst.
//!
//! Rays spread as they go, so there are twice as many from one distance out
//! to the next, twice as far. Rows that cover the cloth are sewn a band at a
//! time, in along one and back out beside it: pairs, with more of them begun
//! here and there across the band where the others leave room. Open ones are
//! each sewn there and back, so every one is as bold and nothing shows
//! between them.

use super::patterns::cut_at_outline;
use crate::geom::{Banded, FillRule, P, Polyline};

/// How far past where a band begins the last of its pairs do, as a share of
/// that distance: each somewhere else, for their ends not to show as a circle.
const SPREAD: f64 = 0.4;

/// The rays that open rows begin with.
const FEWEST: usize = 8;

fn direction(turns: f64) -> P {
    let t = std::f64::consts::TAU * turns;
    P::new(t.cos(), t.sin())
}

/// Somewhere from 0 to 1 for the `k`th of a row of things, far from where
/// those beside it are.
fn scattered(k: usize) -> f64 {
    (k as f64 * 0.618_034).fract()
}

/// One of a solid band's rays: its lines inside the shape, each from its
/// inner end out, and whether it's the one of its pair that's sewn outward.
struct Ray {
    lines: Vec<Polyline>,
    outward: bool,
}

/// Rays that cover the cloth, out to `reach`: lines of needle points `len`
/// apart, each in along a ray and back out along its neighbor for as long
/// as the shape lets it.
pub fn solid(rings: &[Polyline], rule: FillRule, center: P, spacing: f64, len: f64, reach: f64) -> Vec<Polyline> {
    let shape = Banded::new(rings, rule);
    let len = len.max(10.0);
    // Pairs round the innermost band, and how far out that goes.
    let mut pairs = ((std::f64::consts::TAU * len / spacing / 4.0).round() as usize).max(2) * 2;
    let mut from = 0.0;
    let mut to = len;
    let mut out = Vec::new();
    while from < reach {
        let mut rays = Vec::with_capacity(pairs * 2);
        for pair in 0..pairs {
            // (Every other one goes on from the band before.)
            let new = from == 0.0 || pair % 2 == 1;
            let begin = match from == 0.0 {
                true => to * (0.2 + SPREAD * scattered(pair)),
                false => from * (1.0 + SPREAD * scattered(pair / 2)),
            };
            let end = to * (1.0 + SPREAD * scattered(pair));
            // A pair's rays are half a pair's way apart where a band ends,
            // as far as from the next pair's. From there on, each comes
            // nearer to the other to make room for a new pair beside it.
            let aside = |r: f64| match r <= to {
                true if new => 0.25 * (r - begin) / (to - begin),
                true => 0.5 - 0.25 * (r - from) / (to - from),
                false => 0.25 - 0.125 * (r - to) / to,
            };
            for side in [-1.0, 1.0] {
                let at = |r: f64| center + direction((pair as f64 + side * aside(r)) / pairs as f64) * r;
                let shift = scattered(pair * 2 + usize::from(side > 0.0));
                let lines = cut_at_outline(&[at(begin), at(to), at(end)], rings, rule)
                    .iter()
                    .filter_map(|line| needle_points(line, center, len, shift))
                    .collect();
                rays.push(Ray { lines, outward: side > 0.0 });
            }
        }
        out.extend(there_and_back(rays, &shape, spacing * 2.0));
        pairs *= 2;
        (from, to) = (to, to * 2.0);
    }
    out
}

/// Needle points along a ray's line, a whole number of stitches from
/// `center` (and `shift` of one), but none right beside an end. None at all
/// for a scrap too short to hold.
fn needle_points(line: &[P], center: P, len: f64, shift: f64) -> Option<Polyline> {
    let (from, to) = (*line.first()?, *line.last()?);
    if from.dist(to) < 5.0 {
        return None;
    }
    let (near, last) = (from.dist(center) + len * 0.3, to.dist(center) - len * 0.3);
    let mut pts = vec![from];
    for w in line.windows(2) {
        let (a, b) = (w[0].dist(center), w[1].dist(center));
        let first = (a.max(near) / len - shift).ceil() as i64;
        let along = (first..).map(|n| (n as f64 + shift) * len).take_while(|r| *r < b.min(last));
        pts.extend(along.map(|r| w[0].lerp(w[1], (r - a) / (b - a))));
    }
    pts.push(to);
    Some(pts)
}

/// Which of the lines along the ray before (each from end to end) goes on
/// in the `k`th along this one: the only one beside it, if it's the only
/// one beside that.
fn goes_on(before: &[(P, P)], ray: &[(P, P)], k: usize) -> Option<usize> {
    let beside = |(a, b): (P, P), (c, d): (P, P)| (d - a).dot(b - a) > 0.0 && (b - c).dot(d - c) > 0.0;
    let mut found = (0..before.len()).filter(|&i| beside(before[i], ray[k]));
    let only = found.next().filter(|_| found.next().is_none())?;
    (ray.iter().filter(|r| beside(before[only], **r)).count() == 1).then_some(only)
}

fn ends(line: &Polyline) -> (P, P) {
    (line[0], line[line.len() - 1])
}

/// Neighboring rays sewn as one line, in along one and back out along the
/// next, while each has just one beside it and the step over (no longer than
/// `most`, or inside the shape) is out of sight.
fn there_and_back(rays: Vec<Ray>, shape: &Banded, most: f64) -> Vec<Polyline> {
    let mut done = Vec::new();
    // Lines that may go on, and the stretch of a ray each was last sewn along.
    let mut going: Vec<Polyline> = Vec::new();
    let mut last: Vec<(P, P)> = Vec::new();
    for ray in rays {
        let these: Vec<(P, P)> = ray.lines.iter().map(ends).collect();
        let mut next = Vec::new();
        for (k, mut pts) in ray.lines.into_iter().enumerate() {
            if !ray.outward {
                pts.reverse();
            }
            if let Some(i) = goes_on(&last, &these, k)
                && let Some(end) = going[i].last()
                && let step = end.dist(pts[0])
                && (step <= most || (step <= most * 4.0 && shape.segment_inside(*end, pts[0], 2.0)))
            {
                // (The two of a pair can begin at the very same point.)
                let same = usize::from(step < 1.0);
                let mut line = std::mem::take(&mut going[i]);
                line.extend(pts.drain(same..));
                pts = line;
            }
            next.push(pts);
        }
        done.extend(std::mem::replace(&mut going, next).into_iter().filter(|line| !line.is_empty()));
        last = these;
    }
    done.extend(going);
    done
}

/// Rays that let the cloth show, out to `reach`: each a line in from its
/// outer end, for its needle points to be placed along. Those side by side
/// are together, in order.
pub fn open(rings: &[Polyline], rule: FillRule, center: P, spacing: f64, reach: f64) -> Vec<Vec<Polyline>> {
    let mut count = FEWEST;
    // (Where there are to be twice as many.)
    let widest = |count: usize| count as f64 * spacing / std::f64::consts::TAU;
    let mut levels = vec![(count, widest(count) * 0.4)];
    while widest(count) < reach {
        levels.push((count * 2, widest(count)));
        count *= 2;
    }
    let mut done: Vec<Vec<Polyline>> = Vec::new();
    let mut going: Vec<Vec<Polyline>> = Vec::new();
    for k in 0..count {
        // (Each begins where the first of the levels it's in does.)
        let begin = levels.iter().find(|(n, _)| k % (count / n) == 0).map_or(0.0, |l| l.1);
        let way = direction(k as f64 / count as f64);
        let lines = cut_at_outline(&[center + way * reach.max(begin), center + way * begin], rings, rule);
        if lines.is_empty() && begin > levels[0].1 {
            // (One that would begin outside the shape parts nothing.)
            continue;
        }
        let last: Vec<(P, P)> = going.iter().filter_map(|group| group.last()).map(ends).collect();
        let these: Vec<(P, P)> = lines.iter().map(ends).collect();
        let mut next = Vec::new();
        for (i, line) in lines.into_iter().enumerate() {
            let mut group = goes_on(&last, &these, i).map_or_else(Vec::new, |i| std::mem::take(&mut going[i]));
            group.push(line);
            next.push(group);
        }
        done.extend(std::mem::replace(&mut going, next).into_iter().filter(|group| !group.is_empty()));
    }
    done.extend(going);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{point_inside, polyline_length};

    fn disc(center: P, r: f64) -> Polyline {
        (0..180).map(|k| center + direction(k as f64 / 180.0) * r).collect()
    }

    /// Of a line's stitches, those that go toward the middle or away from it.
    fn along_rays(line: &[P], center: P) -> usize {
        line.windows(2)
            .filter(|w| {
                let (a, b) = ((w[0] - center).norm(), (w[1] - w[0]).norm());
                a.dot(b).abs() > 0.999
            })
            .count()
    }

    #[test]
    fn solid_rays_cover_a_disc_evenly_in_one_line_a_band() {
        let c = P::new(300.0, 300.0);
        let (sp, len) = (4.5, 25.0);
        let lines = solid(&[disc(c, 190.0)], FillRule::NonZero, c, sp, len, 190.0);
        // To 2.5, 5, 10 and 20 mm.
        assert_eq!(lines.len(), 4);
        for line in &lines {
            assert!(along_rays(line, c) * 5 > line.len(), "{}", along_rays(line, c));
            assert!(line.windows(2).all(|w| w[0].dist(w[1]) < len * 1.7));
        }
        // How far apart they are, by how many go past each distance.
        for r in [40.0, 60.0, 75.0, 110.0, 130.0, 150.0, 185.0] {
            let past = lines
                .iter()
                .flat_map(|l| l.windows(2))
                .filter(|w| (w[0].dist(c) - r) * (w[1].dist(c) - r) < 0.0)
                .count();
            let gap = std::f64::consts::TAU * r / past as f64;
            assert!(gap > sp * 0.6 && gap < sp * 1.15, "{gap} at {r}");
        }
        // None in the very middle, and not far from it.
        let nearest = lines.iter().flatten().map(|p| p.dist(c)).fold(f64::MAX, f64::min);
        assert!(nearest > 3.0 && nearest < 10.0, "{nearest}");
    }

    #[test]
    fn rays_stay_in_a_ring_and_out_of_a_notch() {
        let c = P::new(0.0, 0.0);
        let ring = [disc(c, 200.0), disc(c, 90.0)];
        let notched = [vec![
            P::new(-200.0, -200.0), P::new(-20.0, -200.0), P::new(0.0, 60.0), P::new(20.0, -200.0),
            P::new(200.0, -200.0), P::new(200.0, 200.0), P::new(-200.0, 200.0),
        ]];
        for shape in [&ring[..], &notched[..]] {
            let grown = crate::boolean::offset(shape, FillRule::EvenOdd, 1.0);
            for line in solid(shape, FillRule::EvenOdd, c, 4.0, 25.0, 300.0) {
                assert!(line.iter().all(|p| point_inside(&grown, FillRule::EvenOdd, *p)));
                assert!(line.windows(2).all(|w| w[0].lerp(w[1], 0.5).dist(w[0]) < 21.0));
            }
        }
    }

    #[test]
    fn open_rays_are_twice_as_many_twice_as_far_out() {
        let c = P::new(0.0, 0.0);
        let groups = open(&[disc(c, 200.0)], FillRule::NonZero, c, 30.0, 220.0);
        assert_eq!(groups.len(), 1, "one after the other all the way round");
        let rays = &groups[0];
        let at = |r: f64| rays.iter().filter(|l| l[l.len() - 1].dist(c) < r).count();
        assert_eq!((at(30.0), at(60.0), at(100.0), rays.len()), (8, 16, 32, 64));
        assert!(rays.iter().all(|l| (l[0].dist(c) - 200.0).abs() < 0.5 && polyline_length(l) > 40.0));
        // From a middle that isn't in it, too.
        assert!(!open(&[disc(c, 200.0)], FillRule::NonZero, P::new(500.0, 0.0), 30.0, 720.0).is_empty());
    }
}
