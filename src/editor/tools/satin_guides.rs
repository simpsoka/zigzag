//! Pointer gestures and authorial overlays for outline-based satin.
use crate::editor::{
    Editor,
    tool::Tool,
    workspace::{SystemCursor, Workspace},
};
use crate::editor::{
    input::{Button, CanvasInput},
    overlay::{Mark, Overlay},
};
use crate::geom::P;
use crate::params::Kind;
use crate::stitch::satin_guides::{Bead, GuideLine, SatinGuides};
use epaint::emath::{Align2, Pos2, Rect, Vec2};
use epaint::{Color32, Shape, Stroke};

/// Logical screen points: the same forgiving band inside and outside an edge.
pub const OUTLINE_HIT: f32 = 22.0;
const HANDLE_HIT: f32 = 14.0;
const LINE_HIT: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GuideHit {
    End(u64, usize),
    Line(u64),
}
impl GuideHit {
    pub fn id(self) -> u64 {
        match self {
            Self::End(id, _) | Self::Line(id) => id,
        }
    }
}

#[derive(Clone, Copy)]
pub enum GuideAction {
    Swap,
    Duplicate,
    Delete,
}

#[derive(Default)]
pub struct GuideEditor {
    pub slice: bool,
    pub selected: Option<(usize, bool, u64)>,
    pub drag: Option<GuideDrag>,
    pub hover: Option<GuideHit>,
    pub snap: Option<P>,
}

pub struct GuideDrag {
    uid: usize,
    revision: u64,
    base: SatinGuides,
    slice: bool,
    hit: Option<GuideHit>,
    press: Pos2,
    at: Pos2,
    from: P,
    to: P,
    start: Bead,
    end: Bead,
}

fn lines(g: &SatinGuides, slice: bool) -> &[GuideLine] {
    if slice {
        &g.slice_lines
    } else {
        &g.angle_lines
    }
}
fn lines_mut(g: &mut SatinGuides, slice: bool) -> &mut Vec<GuideLine> {
    if slice {
        &mut g.slice_lines
    } else {
        &mut g.angle_lines
    }
}

impl GuideDrag {
    fn preview(&self) -> SatinGuides {
        let mut g = self.base.clone();
        match self.hit {
            Some(GuideHit::End(id, k)) => {
                if let Some(l) = lines_mut(&mut g, self.slice)
                    .iter_mut()
                    .find(|l| l.id == id)
                {
                    l.beads[k] = self.end;
                }
            }
            Some(GuideHit::Line(id)) => {
                if let Some(l) = lines(&self.base, self.slice).iter().find(|l| l.id == id) {
                    let delta = self.to - self.from;
                    let beads = l.beads.map(|b| {
                        self.base
                            .point(b)
                            .and_then(|p| self.base.nearest_for(p + delta, !self.slice))
                            .map(|x| x.0)
                            .unwrap_or(b)
                    });
                    if let Some(l) = lines_mut(&mut g, self.slice)
                        .iter_mut()
                        .find(|l| l.id == id)
                    {
                        l.beads = beads;
                    }
                }
            }
            None => {
                let mut beads = [self.start, self.end];
                // Reverse drawing gestures should not silently make crossed
                // correspondences. Keep the orientation of the nearest guide.
                if !self.slice
                    && let Some([a, b]) = g
                        .point(beads[0])
                        .zip(g.point(beads[1]))
                        .map(|(a, b)| [a, b])
                {
                    let mid = a.lerp(b, 0.5);
                    let nearest = g
                        .angle_lines
                        .iter()
                        .filter_map(|l| g.line(l))
                        .min_by(|p, q| {
                            p[0].lerp(p[1], 0.5)
                                .dist(mid)
                                .total_cmp(&q[0].lerp(q[1], 0.5).dist(mid))
                        });
                    if nearest.is_some_and(|p| (b - a).dot(p[1] - p[0]) < 0.0) {
                        beads.swap(0, 1);
                    }
                }
                g.add(self.slice, beads);
            }
        }
        g
    }
}

impl Workspace {
    pub fn selected_satin_guides(&self, ed: &Editor) -> Option<usize> {
        ed.sel_index().filter(|&i| {
            ed.doc.shapes[i].params.kind == Some(Kind::Satin)
                && ed.doc.shapes[i].satin_guides.is_some()
        })
    }

    pub fn satin_guides_visible(&self, ed: &Editor, i: usize, slice: bool) -> bool {
        let s = &ed.doc.shapes[i];
        if s.params.hidden() || s.params.kind != Some(Kind::Satin) || s.satin_guides.is_none() {
            return false;
        }
        let preparing =
            ed.dirty || ed.planner.pending || ed.design.per_shape.get(i).copied().unwrap_or(0) == 0;
        preparing
            || (ed.sel_index() == Some(i)
                && self.tool == Tool::Angle
                && self.satin_guides.slice == slice)
    }

    fn satin_guide_hit(&self, g: &SatinGuides, rect: Rect, at: Pos2) -> Option<GuideHit> {
        let own = lines(g, self.satin_guides.slice);
        let mut ends = Vec::new();
        let mut bodies = Vec::new();
        for l in own {
            let Some(p) = g.line(l).map(|p| p.map(|q| self.view.to_screen(rect, q))) else {
                continue;
            };
            for (k, &end) in p.iter().enumerate() {
                let distance = end.distance(at);
                if distance <= HANDLE_HIT {
                    ends.push((distance, GuideHit::End(l.id, k)));
                }
            }
            let d = p[1] - p[0];
            let t = if d.length_sq() > 0.0 {
                ((at - p[0]).dot(d) / d.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = at.distance(p[0] + d * t);
            // Even a narrow column has a draggable middle. A large endpoint
            // capture radius must not consume its entire direction line.
            let length = d.length();
            let end_zone = HANDLE_HIT.min(length * 0.25);
            if t * length >= end_zone && (1.0 - t) * length >= end_zone && distance <= LINE_HIT {
                bodies.push((distance, GuideHit::Line(l.id)));
            }
        }
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        bodies.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(&(distance, hit)) = ends.first()
            && distance <= 5.0
        {
            return Some(hit);
        }
        bodies.first().or_else(|| ends.first()).map(|&(_, hit)| hit)
    }

    pub fn change_satin_guide(
        &mut self,
        ed: &mut Editor,
        i: usize,
        slice: bool,
        id: u64,
        action: GuideAction,
    ) {
        let Some(mut g) = ed.doc.shapes[i].satin_guides.clone() else {
            return;
        };
        let Some(at) = lines(&g, slice).iter().position(|l| l.id == id) else {
            return;
        };
        match action {
            GuideAction::Swap => lines_mut(&mut g, slice)[at].beads.swap(0, 1),
            GuideAction::Delete => {
                if slice {
                    let removed = lines(&g, true)[at].clone();
                    let pts = g.line(&removed);
                    lines_mut(&mut g, true).remove(at);
                    let mut angles = std::mem::take(&mut g.angle_lines);
                    for a in &mut angles {
                        for k in 0..2 {
                            if a.beads[k].slice == Some(id)
                                && let Some([pa, pb]) = pts
                                && let Some((b, _)) = g.nearest(pa.lerp(pb, a.beads[k].t))
                            {
                                a.beads[k] = b;
                            }
                        }
                    }
                    g.angle_lines = angles;
                } else {
                    lines_mut(&mut g, false).remove(at);
                }
                self.satin_guides.selected = None;
            }
            GuideAction::Duplicate => {
                let original = lines(&g, slice)[at].clone();
                let mut beads = original.beads;
                if let Some([a, b]) = g.line(&original) {
                    let d = b - a;
                    if d.len() > 1e-6 {
                        let delta = P::new(-d.y, d.x)
                            * (12.0 * 10.0 / self.view.scale.max(1.0) as f64 / d.len());
                        for sign in [1.0, -1.0] {
                            let shifted = [a, b].map(|p| g.nearest(p + delta * sign).unwrap().0);
                            if shifted
                                .iter()
                                .zip(original.beads)
                                .all(|(x, y)| g.point(*x).unwrap().dist(g.point(y).unwrap()) > 0.6)
                            {
                                beads = shifted;
                                break;
                            }
                        }
                    }
                }
                let id = g.add(slice, beads);
                self.satin_guides.selected = Some((ed.doc.shapes[i].uid, slice, id));
            }
        }
        self.satin_guides.drag = None;
        if let Err(e) = self.structural(ed, |d| d.set_satin_guides(i, g)) {
            self.status = e.to_string();
        }
    }

    pub fn satin_guide_canvas(
        &mut self,
        ed: &mut Editor,
        input: &CanvasInput,
        rect: Rect,
        pan: bool,
    ) {
        self.satin_guides.hover = None;
        self.satin_guides.snap = None;
        let Some(i) = self.selected_satin_guides(ed) else {
            self.satin_guides.drag = None;
            return;
        };
        if self.tool != Tool::Angle || pan || input.escape {
            self.satin_guides.drag = None;
            return;
        }
        let uid = ed.doc.shapes[i].uid;
        if self
            .satin_guides
            .drag
            .as_ref()
            .is_some_and(|d| d.uid != uid || d.revision != ed.doc.rev())
        {
            self.satin_guides.drag = None;
        }
        let Some(g) = ed.doc.shapes[i].satin_guides.clone() else {
            return;
        };
        self.want_cursor(crate::editor::cursor::Glyph::Cross(Some(
            crate::editor::icon::Icon::Angle,
        )));
        if let Some(at) = input.hover_pos() {
            self.satin_guides.hover = self.satin_guide_hit(&g, rect, at);
            self.satin_guides.snap = g
                .nearest_for(self.view.to_design(rect, at), !self.satin_guides.slice)
                .filter(|(_, d)| *d * self.view.scale as f64 / 10.0 <= OUTLINE_HIT as f64)
                .and_then(|(b, _)| g.point(b));
            if self.satin_guides.hover.is_some() {
                self.system_cursor = Some(SystemCursor::Grab);
            }
        }
        if input.secondary_clicked()
            && let Some(at) = input.interact_pointer_pos().or_else(|| input.hover_pos())
            && let Some(hit) = self.satin_guide_hit(&g, rect, at)
        {
            self.satin_guides.selected = Some((uid, self.satin_guides.slice, hit.id()));
        }
        // Capture the actual press, with drag-start as a fallback for window
        // backends that deliver the press and first move together.
        let pressed = input.buttons[Button::Primary.at()].pressed && input.hovered();
        if (pressed || input.drag_started_by(Button::Primary))
            && self.satin_guides.drag.is_none()
            && let Some(at) = input.press_origin.or(input.interact_pointer_pos())
        {
            let q = self.view.to_design(rect, at);
            let hit = self.satin_guide_hit(&g, rect, at);
            let nearest = g.nearest_for(q, !self.satin_guides.slice).filter(|(_, d)| {
                hit.is_some() || *d * self.view.scale as f64 / 10.0 <= OUTLINE_HIT as f64
            });
            if let Some((bead, _)) = nearest {
                let start = match hit {
                    Some(GuideHit::End(id, k)) => {
                        lines(&g, self.satin_guides.slice)
                            .iter()
                            .find(|l| l.id == id)
                            .unwrap()
                            .beads[k]
                    }
                    _ => bead,
                };
                self.satin_guides.selected = hit.map(|h| (uid, self.satin_guides.slice, h.id()));
                self.satin_guides.drag = Some(GuideDrag {
                    uid,
                    revision: ed.doc.rev(),
                    base: g,
                    slice: self.satin_guides.slice,
                    hit,
                    press: at,
                    at,
                    from: q,
                    to: q,
                    start,
                    end: start,
                });
            }
        }
        if let Some(d) = &mut self.satin_guides.drag
            && let Some(at) = input.interact_pointer_pos()
        {
            d.at = at;
            d.to = self.view.to_design(rect, at);
            if let Some((b, _)) = d.base.nearest_for(d.to, !d.slice) {
                d.end = b;
            }
            self.system_cursor = Some(SystemCursor::Grabbing);
            self.repaint = true;
        }
        if input.buttons[Button::Primary.at()].released
            && let Some(d) = self.satin_guides.drag.take()
        {
            if d.press.distance(d.at) < 3.0 {
                return;
            }
            let preview = d.preview();
            let changed = lines(&preview, d.slice) != lines(&d.base, d.slice);
            let span = preview
                .point(d.start)
                .zip(preview.point(d.end))
                .is_some_and(|(a, b)| a.dist(b) > 0.6);
            if changed && (d.hit.is_some() || span) {
                let id = d
                    .hit
                    .map(GuideHit::id)
                    .unwrap_or_else(|| lines(&preview, d.slice).last().unwrap().id);
                match self.structural(ed, |doc| doc.set_satin_guides(i, preview)) {
                    Ok(()) => self.satin_guides.selected = Some((uid, d.slice, id)),
                    Err(e) => self.status = e.to_string(),
                }
            }
        }
    }

    pub fn draw_satin_guides(
        &self,
        ed: &Editor,
        overlay: &mut Overlay,
        rect: Rect,
        _color: Color32,
    ) {
        for (i, s) in ed.doc.shapes.iter().enumerate() {
            let Some(saved) = s.satin_guides.as_ref() else {
                continue;
            };
            let selected = ed.sel_index() == Some(i);
            let preview = self
                .satin_guides
                .drag
                .as_ref()
                .filter(|d| d.uid == s.uid && d.revision == ed.doc.rev())
                .map(GuideDrag::preview);
            let g = preview.as_ref().unwrap_or(saved);
            for (slice, own) in [(false, &g.angle_lines), (true, &g.slice_lines)] {
                let peer_hint =
                    selected && self.tool == Tool::Angle && self.satin_guides.slice != slice;
                if !self.satin_guides_visible(ed, i, slice) && !peer_hint {
                    continue;
                }
                let editing =
                    selected && self.tool == Tool::Angle && self.satin_guides.slice == slice;
                let ink = if slice {
                    crate::editor::snap::MAGENTA
                } else {
                    self.look.accent
                };
                let ink = if editing {
                    ink
                } else if peer_hint {
                    ink.gamma_multiply(0.45)
                } else {
                    ink.gamma_multiply(0.65)
                };
                for l in own {
                    let Some(p) = g.line(l) else {
                        continue;
                    };
                    let p = p.map(|q| self.view.to_screen(rect, q));
                    let hot = editing
                        && (self.satin_guides.selected == Some((s.uid, slice, l.id))
                            || self.satin_guides.hover.is_some_and(|h| h.id() == l.id));
                    let stroke = Stroke::new(if hot { 2.5 } else { 1.8 }, ink);
                    let halo = Stroke::new(stroke.width + 2.5, self.look.toolbar);
                    if slice {
                        overlay.extend(Shape::dashed_line(&p, halo, 7.0, 4.0));
                        overlay.extend(Shape::dashed_line(&p, stroke, 7.0, 4.0));
                    } else {
                        overlay.line_segment(p, halo);
                        overlay.line_segment(p, stroke);
                        let v = p[1] - p[0];
                        if v.length() > 1.0 {
                            let d = v.normalized();
                            let n = Vec2::new(-d.y, d.x);
                            let head = (v.length() * 0.3).clamp(4.0, 9.0);
                            overlay.circle(p[0], 2.5, self.look.toolbar, stroke);
                            overlay.add(Shape::convex_polygon(
                                vec![
                                    p[1],
                                    p[1] - d * head + n * (head * 0.55),
                                    p[1] - d * head - n * (head * 0.55),
                                ],
                                ink,
                                halo,
                            ));
                        }
                    }
                    if editing && hot {
                        for (k, p) in p.into_iter().enumerate() {
                            if slice {
                                let points = vec![
                                    p + Vec2::new(0.0, -5.0),
                                    p + Vec2::new(5.0, 0.0),
                                    p + Vec2::new(0.0, 5.0),
                                    p + Vec2::new(-5.0, 0.0),
                                ];
                                overlay.add(Shape::convex_polygon(
                                    points,
                                    if k == 0 { ink } else { self.look.toolbar },
                                    Stroke::new(1.5, ink),
                                ));
                            } else {
                                overlay.circle(
                                    p,
                                    5.0,
                                    if k == 0 { self.look.toolbar } else { ink },
                                    Stroke::new(1.5, ink),
                                );
                            }
                        }
                        if !slice {
                            for (at, text) in [
                                (p[0] + Vec2::new(8.0, -26.0), crate::i18n::tr("Start")),
                                (p[1] + Vec2::new(8.0, 10.0), crate::i18n::tr("End")),
                            ] {
                                overlay.marks.push(Mark::Label {
                                    at,
                                    anchor: Align2::LEFT_TOP,
                                    text: text.into(),
                                    size: 11.0,
                                    color: ink,
                                    fill: self.look.toolbar,
                                    pad: Vec2::new(8.0, 5.0),
                                    radius: 4.0,
                                    keep_in: Some(rect),
                                });
                            }
                        }
                    }
                }
            }
        }
        if self.tool == Tool::Angle
            && self.satin_guides.drag.is_none()
            && let Some(p) = self.satin_guides.snap
        {
            let at = self.view.to_screen(rect, p);
            overlay.circle_stroke(at, 7.5, Stroke::new(1.5, self.look.accent));
        }
    }
}
