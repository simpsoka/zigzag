use super::session::{NotFound, Refused, Report, Session, State, packets};
use super::sim::{Sim, SimConfig};
use super::stream::{self, Job, Options, decode, encode};
use super::*;
use crate::design::{Block, Design, Run};
use crate::formats::{ExportOptions, Lock, LockStyle};
use crate::geom::P;

fn run(pts: &[(f64, f64)]) -> Run {
    Run { pts: pts.iter().map(|&(x, y)| P::new(x, y)).collect(), trim_before: true }
}

fn design(blocks: Vec<Vec<Run>>) -> Design {
    let blocks = blocks.into_iter().enumerate().map(|(k, runs)| Block { color: [k as u8, 0, 0], runs }).collect();
    Design { name: "test".into(), blocks, ..Default::default() }
}

fn no_locks() -> ExportOptions {
    ExportOptions { lock: Lock::new(LockStyle::None, 0.4, 0), min_stitch: 0.0 }
}

/// Two colors, the second in two pieces.
fn two_colors() -> Design {
    design(vec![
        vec![run(&[(-100.0, 0.0), (-80.0, 10.0), (-60.0, -10.0), (-40.0, 20.0)])],
        vec![run(&[(40.0, 0.0), (60.0, 20.0), (80.0, -20.0)]), run(&[(40.0, 100.0), (60.0, 120.0), (80.0, 80.0)])],
    ])
}

fn job(d: &Design) -> Job {
    encode(d, &ExportOptions::default(), &Options::default()).unwrap()
}

/// Nobody at the machine, which sews only when told how much.
fn still() -> Sim {
    Sim::new(SimConfig { points_per_s: 0.0, person_s: None, ..Default::default() })
}

fn session(sim: &Sim) -> Session {
    Session::open(Box::new(sim.clone())).unwrap()
}

/// Worked out by hand from how the machine reads it.
#[test]
fn a_small_design_is_these_bytes() {
    let d = design(vec![vec![run(&[(0.0, 0.0), (20.0, -10.0), (20.0, 10.0)]), run(&[(100.0, 10.0), (100.0, -10.0)])]]);
    let j = encode(&d, &no_locks(), &Options::default()).unwrap();
    let (x, y) = ((-400i16).to_le_bytes(), (-650i16).to_le_bytes());
    let mut want = vec![0x98, 0x3a, 1, 30, 0, 0, x[0], x[1], y[0], y[1]];
    want.extend([0xbd, 0xc3, 0, 0, 10, 5, 0, 0x4a, 0xdf, 0, 0, 0, 0]);
    want.extend([0xbe, 40, 0, 0, 0, 0xff, 0, 0, 0, 0]);
    want.extend([0xbd, 0xc3, 0, 0, 0, 10, 0xdf, 0, 0, 0, 0, 0xbf]);
    want.resize(124, 0);
    assert_eq!(j.bytes, want);
    assert_eq!(j.hoop, Hoop::Small);
    // The start, three stitches, two that stay, two jumps, two stitches
    // and two that stay.
    assert_eq!(j.parts[0].sewn, [0, 1, 2, 3, 3, 3, 3, 3, 4, 5, 5, 5]);
    assert_eq!(j.design.blocks[0].runs.iter().map(|r| r.pts.clone()).collect::<Vec<_>>(), d.blocks[0].runs.iter().map(|r| r.pts.clone()).collect::<Vec<_>>());
}

#[test]
fn a_packet_is_marked_and_summed() {
    let j = job(&two_colors());
    let p = packets(&j);
    assert_eq!(p.len() * 124, j.bytes.len());
    for (k, p) in p.iter().enumerate() {
        assert_eq!((p.len(), p[0]), (128, 0xb9));
        assert_eq!(p[1..125], j.bytes[k * 124..(k + 1) * 124]);
        let s: u32 = p[..126].iter().map(|&b| u32::from(b)).sum();
        assert_eq!(p[126..], [s as u8, (s >> 8) as u8]);
    }
    let ends: Vec<u8> = p.iter().map(|p| p[125]).collect();
    assert_eq!(ends, [0xba, 0xba], "each part is a packet here, and ends one");
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.roll(10_001) as f64 / 10_000.0
    }
}

/// Any design: the simulated machine, which reads by itself, makes the
/// holes that were meant, in order, none outside the hoop.
#[test]
fn every_design_reads_back_as_it_was_meant() {
    let mut dice = Dice(7);
    for turn in 0..400 {
        let reach = [3.0, 12.0, 30.0, 90.0][dice.roll(4) as usize];
        let mut blocks = Vec::new();
        for _ in 0..=dice.roll(4) {
            let mut runs = Vec::new();
            for _ in 0..=dice.roll(5) {
                let mut at = P::new(dice.between(-790.0, 790.0), dice.between(-1290.0, 1290.0));
                let mut pts = vec![at];
                for _ in 0..dice.roll(60) {
                    // (Often straight across, where the speed can't change.)
                    let dy = if dice.roll(3) == 0 { 0.0 } else { dice.between(-reach, reach) };
                    at = P::new((at.x + dice.between(-reach, reach)).clamp(-800.0, 800.0), (at.y + dy).clamp(-1300.0, 1300.0));
                    pts.push(at);
                }
                runs.push(Run { pts, trim_before: dice.roll(2) == 0 });
            }
            blocks.push(runs);
        }
        let d = design(blocks);
        let o = Options { max_rpm: [250, 400, 600][dice.roll(3) as usize], ..Default::default() };
        let export = if dice.roll(2) == 0 { no_locks() } else { ExportOptions::default() };
        let j = encode(&d, &export, &o).unwrap_or_else(|e| panic!("design {turn}: {e:#}"));
        let sim = still();
        session(&sim).send(&j, |_| ()).unwrap();
        let seen = sim.design();
        assert_eq!(seen.len(), d.blocks.len());
        for ((s, p), (b, made)) in seen.iter().zip(&j.parts).zip(d.blocks.iter().zip(&j.design.blocks)) {
            assert_eq!(s.points, p.sewn.len());
            let mut holes = s.holes.clone();
            holes.dedup();
            let shown: Vec<At> = made.runs.iter().flat_map(|r| &r.pts).map(|p| ((p.x / 2.0) as i32 + 400, (-p.y / 2.0) as i32 + 650)).collect();
            assert_eq!(holes, shown, "design {turn}: what's shown is what's sewn");
            // Every corner of the design has its hole.
            let mut at = 0;
            for p in b.runs.iter().flat_map(|r| &r.pts) {
                let near = |h: &At| (f64::from(h.0) - 400.0 - p.x / 2.0).abs() <= 1.01 && (f64::from(h.1) - 650.0 + p.y / 2.0).abs() <= 2.01;
                at += holes[at..].iter().position(near).unwrap_or_else(|| panic!("design {turn}: no hole at {p:?}"));
            }
        }
        // Speeds: none faster than asked, or than the stitch's length
        // allows, and no code after a stitch that doesn't move in y.
        for r in decode(&j.bytes).unwrap() {
            let mut from = r.start;
            let mut before: Option<(i32, u16)> = None;
            for m in &r.moves {
                let (dx, dy) = (m.to.0 - from.0, m.to.1 - from.1);
                from = m.to;
                if !m.sews {
                    before = None;
                    continue;
                }
                let mm = f64::from(dx).hypot(f64::from(dy)) * 0.2;
                let most = [(2.4, 600), (3.2, 500), (4.2, 400), (5.0, 350), (6.0, 300)].iter().find(|l| mm <= l.0 + 1e-9).map_or(250, |l| l.1);
                if (dx, dy) != (0, 0) {
                    assert!(m.rpm <= most.min(o.max_rpm), "design {turn}: {mm} mm at {}", m.rpm);
                }
                if let Some((y, rpm)) = before {
                    assert!(rpm == m.rpm || y != 0 , "design {turn}: a speed after a level stitch");
                }
                before = Some((dy, m.rpm));
            }
        }
    }
}

#[test]
fn it_slows_before_a_long_stitch_and_not_for_every_one() {
    let mut pts = vec![(0.0, 0.0)];
    for k in 1..40 {
        pts.push((k as f64 * 2.0, if k % 2 == 0 { 0.0 } else { 20.0 }));
    }
    let (x, _) = pts[39];
    pts.push((x, -36.0));
    pts.extend((1..40).map(|k| (x + k as f64 * 2.0, if k % 2 == 0 { -36.0 } else { -16.0 })));
    let j = encode(&design(vec![vec![run(&pts)]]), &no_locks(), &Options { max_rpm: 600, ..Default::default() }).unwrap();
    let moves = &decode(&j.bytes).unwrap()[0].moves;
    let slow: Vec<usize> = moves.iter().enumerate().filter(|(k, m)| m.rpm == 250 || (m.rpm == 300 && *k < 80)).map(|(k, _)| k).collect();
    assert_eq!(slow, [38, 39, 40, 41, 42], "two stitches before, and two after");
    assert!(moves.iter().take(38).all(|m| m.rpm == 600));
}

#[test]
fn a_design_is_for_the_smallest_hoop_it_fits() {
    let at = |x: f64, y: f64| {
        let d = design(vec![vec![run(&[(0.0, 0.0), (x, y)])]]);
        encode(&d, &no_locks(), &Options::default()).map(|j| j.hoop)
    };
    assert_eq!(at(499.0, -499.0).unwrap(), Hoop::Small);
    assert_eq!(at(0.0, 502.0).unwrap(), Hoop::Medium);
    assert_eq!(at(652.0, 2.0).unwrap(), Hoop::Large);
    assert!(at(802.0, 2.0).is_err());
    assert!(at(2.0, -1302.0).is_err());
    for h in Hoop::ALL {
        let ((a, b), (c, d)) = h.field();
        assert!(h.holds((a, b)) && h.holds((c, d)) && !h.holds((a - 1, b)) && !h.holds((c, d + 1)));
    }
    assert_eq!(Hoop::Large.field(), ((-800, -1300), (0, 0)), "the largest starts at the machine's own zero");
}

#[test]
fn centered_or_where_it_is() {
    let d = design(vec![vec![run(&[(300.0, 300.0), (340.0, 380.0)])]]);
    let b = job(&d).design.bounds();
    assert!((b.center().x - 320.0).abs() <= 2.0 && (b.center().y - 340.0).abs() <= 2.0, "{b:?}");
    let j = encode(&d, &ExportOptions::default(), &Options { centered: true, ..Default::default() }).unwrap();
    let c = j.design.bounds().center();
    assert!(c.x.abs() <= 2.0 && c.y.abs() <= 2.0, "{c:?}");
}

#[test]
fn a_long_color_is_sent_in_parts_that_join() {
    let pts: Vec<(f64, f64)> = (0..20_000).map(|k| ((k % 400) as f64 * 2.0 - 400.0, (k / 400) as f64 * 10.0 + (k % 2) as f64 * 6.0)).collect();
    let j = job(&design(vec![vec![run(&pts)], vec![run(&[(0.0, 0.0), (10.0, 10.0)])]]));
    assert!(j.parts.len() >= 4, "{}", j.parts.len());
    assert!(j.parts.iter().all(|p| p.stitches() <= PART_STITCHES));
    let colors: Vec<u8> = j.parts.iter().map(|p| p.color[0]).collect();
    assert_eq!(colors.iter().filter(|&&c| c == 1).count(), 1);
    for w in j.design.blocks[..j.parts.len() - 1].windows(2) {
        let end = w[0].runs.last().unwrap().pts.iter().rev().take(6).copied().collect::<Vec<_>>();
        let start = w[1].runs[0].pts[0];
        assert!(end.iter().any(|p| p.dist(start) <= 3.0), "{end:?} then {start:?}");
    }
}

#[test]
fn what_cant_be_sewn_isnt_sent() {
    let bad = |d: &Design, o: &Options| encode(d, &ExportOptions::default(), o).unwrap_err().to_string();
    assert!(bad(&Design::default(), &Options::default()).contains("nothing to sew"));
    let many = design((0..100).map(|k| vec![run(&[(0.0, 0.0), (20.0, k as f64)])]).collect());
    assert!(bad(&many, &Options::default()).contains("99"));
    let nan = design(vec![vec![run(&[(f64::NAN, 0.0)])]]);
    assert!(bad(&nan, &Options::default()).contains("nothing to sew"));
    assert!(bad(&two_colors(), &Options { max_stitch_mm: 7.5, ..Default::default() }).contains("longest"));
    assert!(bad(&two_colors(), &Options { max_rpm: 100, ..Default::default() }).contains("slowest"));
}

/// Broken bytes are an error, never a panic or an endless loop.
#[test]
fn damaged_bytes_are_turned_down() {
    let j = job(&two_colors());
    let mut dice = Dice(3);
    for _ in 0..3000 {
        let mut b = j.bytes.clone();
        for _ in 0..=dice.roll(3) {
            let k = dice.roll(b.len() as u64) as usize;
            b[k] = dice.roll(256) as u8;
        }
        b.truncate(dice.roll(b.len() as u64 + 1) as usize);
        let _ = decode(&b);
    }
    let mut old = j.bytes.clone();
    old[..2].copy_from_slice(&10_500u16.to_le_bytes());
    assert!(decode(&old).unwrap_err().to_string().contains("older machine"));
    assert!(decode(&j.bytes[..50]).is_err());
}

#[test]
fn the_outline_goes_round_without_sewing() {
    let j = job(&two_colors());
    let o = j.outline();
    let r = &decode(&o.bytes).unwrap()[0];
    assert!(!r.sews && r.moves.iter().all(|m| !m.sews));
    assert_eq!(r.moves.last().unwrap().to, r.start);
    let b = j.design.bounds();
    let xs: Vec<i32> = r.moves.iter().map(|m| m.to.0).collect();
    assert_eq!(f64::from(xs.iter().max().unwrap() - xs.iter().min().unwrap()) * STEP, b.width());
    let sim = still();
    let mut s = session(&sim);
    s.send(&o, |_| ()).unwrap();
    assert!(sim.design()[0].holes.is_empty());
    assert!(o.is_on(&s.report().unwrap()));
}

/// What a real 600E said (firmware 1.09.02), sewing a design of one color.
#[test]
fn a_real_machines_answers() {
    let r = |s, part, at, n| Report::new(s, part, at, n, Some(1));
    let ready = r([0x33, 0, 0], 1, 1, 2935);
    assert_eq!((ready.state, ready.hoop), (State::Ready, Some(Hoop::Large)));
    assert_eq!(r([0x73, 0, 0], 1, 1, 2935).state, State::Sewing);
    assert_eq!(r([0x53, 0, 0], 1, 1290, 2935).state, State::Sewing);
    // A thread broke: the motor still running down, then not.
    for s in [0x93, 0x13] {
        let broke = r([s, 0x30, 0], 1, 16, 74);
        assert_eq!((broke.state, broke.notice, broke.point), (State::Paused, 6, 16));
        assert!(broke.trouble().unwrap().starts_with("E6: The top thread broke"));
    }
    // Cutting the thread at the end, then finished.
    for s in [0x1b, 0x5b] {
        assert_eq!(r([s, 0, 0], 1, 2935, 2935).state, State::Sewing);
    }
    assert_eq!(r([0x33, 0, 0], ALL_SEWN_SEEN, 2935, 2935).state, State::Done);
    // The hoop taken off, and the unit.
    assert_eq!(r([0x30, 0, 0], 1, 1, 74).hoop, None);
    assert_eq!(r([0x20, 0, 0], 1, 1, 74).state, State::NoUnit);
    assert_eq!(r([0x13, 0, 0], 1, 0, 0).state, State::Empty);
}
const ALL_SEWN_SEEN: u8 = 237;

/// A thread change works on a real machine, but what it reports then wasn't
/// written down: whether it still counts the color that ended or already the
/// next. Either is the next one's.
#[test]
fn a_thread_change_is_the_next_parts() {
    for r in [Report::new([0x1b, 0, 0], 1, 74, 74, Some(3)), Report::new([0x1b, 0, 0], 2, 1, 90, Some(3))] {
        assert_eq!((r.state, r.part, r.point), (State::ThreadChange, 1, 1));
    }
}

#[test]
fn a_job_from_start_to_finish() {
    let (sim, j) = (still(), job(&two_colors()));
    let mut s = session(&sim);
    assert_eq!((s.info.model.as_str(), s.info.firmware.as_str()), ("HCLASS0020", "1.09.02"));
    assert_eq!(s.report().unwrap().state, State::Empty);
    let mut went = Vec::new();
    s.send(&j, |f| went.push(f)).unwrap();
    assert_eq!(went.last(), Some(&1.0));
    let r = s.report().unwrap();
    assert_eq!((r.state, r.part, r.point), (State::Ready, 0, 1));
    assert!(j.is_on(&r));
    assert_eq!(j.sewn(r.part, r.point), 0);

    sim.press_start();
    sim.sew_on(5);
    let r = s.report().unwrap();
    assert_eq!((r.state, j.sewn(r.part, r.point)), (State::Sewing, 5));
    // The thread breaks; rethreaded, it goes on from there.
    sim.stop_for(6);
    let r = s.report().unwrap();
    assert_eq!((r.state, r.notice, r.point), (State::Paused, 6, 6));
    sim.press_start();
    let r = s.report().unwrap();
    assert_eq!((r.state, r.notice, r.point), (State::Sewing, 0, 6));
    // Stopped with its button.
    sim.press_start();
    assert_eq!(s.report().unwrap().state, State::Paused);
    sim.press_start();

    sim.finish_part();
    let r = s.report().unwrap();
    assert_eq!((r.state, r.part), (State::ThreadChange, 1));
    assert!(j.is_on(&r));
    assert_eq!(j.sewn(r.part, r.point), j.parts[0].stitches());
    sim.press_start();
    sim.finish_part();
    let r = s.report().unwrap();
    assert_eq!((r.state, r.part), (State::Done, 1));
    assert_eq!(j.sewn(r.part, r.point), j.stitches());
    assert!(j.is_on(&r));
}

/// It sews on without the computer, which then finds the same job.
#[test]
fn a_lost_connection_is_picked_up_again() {
    let (sim, j) = (still(), job(&two_colors()));
    let mut s = session(&sim);
    s.send(&j, |_| ()).unwrap();
    sim.press_start();
    sim.plug_in(false);
    assert!(s.report().is_err());
    sim.finish_part();
    sim.plug_in(true);
    let mut s = session(&sim);
    s.resume(&j);
    let r = s.report().unwrap();
    assert_eq!((r.state, r.part), (State::ThreadChange, 1));
    assert!(j.is_on(&r));
    let other = job(&design(vec![vec![run(&[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)])]]));
    assert!(!other.is_on(&r));
}

#[test]
fn a_machine_that_cant_take_it_keeps_what_it_has() {
    let j = job(&two_colors());
    let sim = Sim::new(SimConfig { unit: false, ..Default::default() });
    let e = session(&sim).send(&j, |_| ()).unwrap_err();
    assert!(e.to_string().contains("embroidery unit"), "{e:#}");

    let sim = still();
    let mut s = session(&sim);
    sim.busy_for(2);
    s.send(&j, |_| ()).unwrap();
    sim.press_start();
    assert!(s.send(&j, |_| ()).unwrap_err().to_string().contains("sewing"));
    assert_eq!(sim.design().len(), 2);
}

/// The machine turns a design down if the hoop that's on is too small.
#[test]
fn a_hoop_too_small_for_it() {
    let sim = still();
    sim.put_on(Some(Hoop::Small));
    let mut s = session(&sim);
    s.send(&job(&design(vec![vec![run(&[(0.0, 0.0), (0.0, 800.0)])]])), |_| ()).unwrap();
    sim.press_start();
    let r = s.report().unwrap();
    assert_eq!((r.notice, r.state, r.hoop), (12, State::Ready, Some(Hoop::Small)));
    sim.put_on(Some(Hoop::Medium));
    sim.press_start();
    assert_eq!(s.report().unwrap().state, State::Sewing);
}

#[test]
fn a_fault_says_so() {
    let sim = still();
    sim.break_down(4);
    let r = session(&sim).report().unwrap();
    assert!(r.trouble().unwrap().contains("number 4"));
}

#[test]
fn errors_say_what_happened() {
    assert!(Refused(0xff).to_string().contains("embroidery unit"));
    assert!(Refused(0x12).to_string().contains("0x12"));
    assert!(NotFound.to_string().contains("H|Class"));
    assert!(notice_help(0).is_none());
    for code in 1..32 {
        let h = notice_help(code).unwrap();
        assert!(!h.title.is_empty() && !h.steps.is_empty());
    }
}

/// The real design the docs send: what it takes, and that it fits.
#[test]
fn a_planned_design_goes_through() {
    let doc = crate::document::Document::open(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/mosaic.svg"))).unwrap();
    let d = doc.plan();
    let j = encode(&d, &doc.settings.export_options(), &Options { centered: true, ..Default::default() }).unwrap();
    assert!(j.stitches() >= d.stitch_count());
    let (a, b) = (j.design.bounds(), d.bounds());
    assert!((a.width() - b.width()).abs() <= 4.0 && (a.height() - b.height()).abs() <= 4.0);
    assert!(j.seconds() > j.stitches() as f64 * 60.0 / 400.0 - 1.0);
    let sim = still();
    session(&sim).send(&j, |_| ()).unwrap();
    assert_eq!(sim.design().iter().map(|p| p.points).collect::<Vec<_>>(), j.parts.iter().map(|p| p.sewn.len()).collect::<Vec<_>>());
    if let Ok(to) = std::env::var("ZIGZAG_HCLASS_OUT") {
        std::fs::write(to, &j.bytes).unwrap();
    }
    let _ = stream::RPM;
}
