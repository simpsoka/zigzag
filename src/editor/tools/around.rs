//! How far a shape put around a design reaches past it (see
//! `Document::add_shape_around`), and the gap a linked one leaves round it,
//! changed in the Stitch panel: the outline is drawn new at each value from
//! the design's own while it's dragged, and written once it's let go, as
//! one undo step.

use crate::document::Around;
use crate::editor::Editor;
use crate::editor::workspace::Workspace;

/// How far a new appliqué piece reaches past its design, mm.
pub const USUAL_MM: f64 = 3.0;
/// The distances an appliqué piece can have, mm.
pub const RANGE_MM: std::ops::RangeInclusive<f64> = 0.5..=30.0;
/// How far a new shape put around a design reaches past it, mm: as far
/// as an appliqué piece.
pub const SHAPE_MM: f64 = USUAL_MM;
/// The distances a shape around a design can have, mm.
pub const SHAPE_RANGE_MM: std::ops::RangeInclusive<f64> = 0.1..=100.0;
/// The gap a new shape around a design leaves round it, mm.
pub const GAP_MM: f64 = 1.0;
/// The gaps there are, mm.
pub const GAP_RANGE_MM: std::ops::RangeInclusive<f64> = 0.0..=20.0;
/// The gaps the Stitch panel's slider goes over, mm: short, so a small
/// one can be picked by the pointer.
pub const GAP_SLIDER_MM: std::ops::RangeInclusive<f64> = 0.0..=10.0;

/// The pieces last asked for, read from the document once for as long as
/// it's the same: the panel asks on every frame.
#[derive(Default)]
pub struct Found {
    asked: Option<(u64, Vec<usize>)>,
    /// None: not all of them were put around a design.
    pieces: Option<Vec<Around>>,
}

/// A distance or gap in hand.
pub struct Held {
    uids: Vec<usize>,
    /// The distance shown (design units).
    pub by: f64,
    /// The gap shown (design units; None: filled), when it's being changed.
    pub gap: Option<Option<f64>>,
    /// A Background's edge margin shown (design units), when it's being
    /// changed.
    pub margin: Option<f64>,
}

/// What's let go: for which objects, and the distance, gap and margin chosen,
/// each only if it's another than they had.
pub struct Chosen {
    pub uids: Vec<usize>,
    pub by: Option<f64>,
    pub gap: Option<Option<f64>>,
    pub margin: Option<f64>,
}

impl Workspace {
    /// The distances (design units) of the objects at `indices` from the
    /// designs they were put around: none unless every one of them was.
    /// While one's dragged, the distance shown.
    pub fn around_distances(&mut self, ed: &Editor, indices: &[usize]) -> Vec<f64> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| ed.doc.shapes.get(i)).map(|s| s.uid).collect();
        if let Some(held) = self.around.as_ref().filter(|h| h.uids == uids) {
            return vec![held.by];
        }
        let asked = Some((ed.doc.rev(), uids));
        if self.around_found.asked != asked {
            let pieces = ed.doc.arounds(indices);
            self.around_found =
                Found { asked, pieces: (pieces.len() == indices.len()).then_some(pieces) };
        }
        self.around_found.pieces.iter().flatten().map(|a| a.by).collect()
    }

    /// The gaps (design units; None: filled) of the pieces last asked for
    /// by [`Workspace::around_distances`]: none unless every one of them is
    /// linked to its design. While one's changed, the gap shown.
    pub fn around_gaps(&self) -> Vec<Option<f64>> {
        let Some(pieces) = self.around_found.pieces.as_ref().filter(|p| p.iter().all(|a| a.linked)) else {
            return Vec::new();
        };
        if let Some(gap) = self.around.as_ref().and_then(|h| h.gap) {
            return vec![gap];
        }
        pieces.iter().map(|a| a.gap).collect()
    }

    /// Whether every one of the pieces last asked for was made by Add
    /// Appliqué Around (see [`Around::applique`]): sewn as an appliqué, it
    /// has the appliqué's rows, not a shape's.
    ///
    /// [`Around::applique`]: crate::document::Around::applique
    pub fn around_applique(&self) -> bool {
        self.around_found.pieces.as_ref().is_some_and(|p| !p.is_empty() && p.iter().all(|a| a.applique))
    }

    /// The edge margin (design units) of the pieces last asked for, when
    /// they're all Backgrounds (see [`Around::background`]). While it's
    /// dragged, the margin shown.
    ///
    /// [`Around::background`]: crate::document::Around::background
    pub fn around_background(&self) -> Option<f64> {
        let pieces = self.around_found.pieces.as_ref()?;
        let first = pieces.first()?.background?;
        let held = self.around.as_ref().and_then(|h| h.margin);
        pieces.iter().all(|a| a.background.is_some()).then_some(held.unwrap_or(first))
    }

    /// Whether any of the pieces last asked for is a drawn shape used as a
    /// shape around (it has no distance).
    pub fn around_drawn(&self) -> bool {
        self.around_found.pieces.iter().flatten().any(|a| a.edge.is_some())
    }

    /// Show the pieces last asked for `by` units from their designs,
    /// without writing it: see [`Workspace::take_around`].
    pub fn show_around(&mut self, ed: &mut Editor, by: f64) {
        let (gap, margin) = self.around.as_ref().map_or((None, None), |h| (h.gap, h.margin));
        self.show(ed, by, gap, margin);
    }

    /// Show the linked pieces last asked for with a gap of `gap` units
    /// round their designs (None: filled), without writing it.
    pub fn show_around_gap(&mut self, ed: &mut Editor, gap: Option<f64>) {
        let Some(by) = self.around_by() else {
            return;
        };
        let margin = self.around.as_ref().and_then(|h| h.margin);
        self.show(ed, by, Some(gap), margin);
    }

    /// Show the Background last asked for `margin` units in from the hoop's
    /// edge, without writing it.
    pub fn show_background_margin(&mut self, ed: &mut Editor, margin: f64) {
        let Some(by) = self.around_by() else {
            return;
        };
        let gap = self.around.as_ref().and_then(|h| h.gap);
        self.show(ed, by, gap, Some(margin));
    }

    /// The distance shown of the pieces last asked for.
    fn around_by(&self) -> Option<f64> {
        let first = self.around_found.pieces.as_ref()?.first()?;
        Some(self.around.as_ref().map_or(first.by, |h| h.by))
    }

    fn show(&mut self, ed: &mut Editor, by: f64, gap: Option<Option<f64>>, margin: Option<f64>) {
        let (Some((_, uids)), Some(pieces)) = (&self.around_found.asked, &self.around_found.pieces) else {
            return;
        };
        if self.around.as_ref().is_some_and(|h| h.by == by && h.gap == gap && h.margin == margin) {
            return;
        }
        for a in pieces {
            let gap = gap.unwrap_or(a.gap);
            let edge = margin.filter(|_| a.background.is_some()).and_then(|m| ed.doc.hoop_edge(m));
            let path = match edge {
                Some(edge) => Around { edge: Some(edge), ..a.clone() }.drawn(by, gap),
                None => a.drawn(by, gap),
            };
            ed.doc.preview_path(a.index, &path);
        }
        self.around = Some(Held { uids: uids.clone(), by, gap, margin });
        ed.dirty = true;
    }

    /// Let go of a distance or gap: the document is as it was before, and
    /// what was chosen for which objects, if it's another than they had.
    pub fn take_around(&mut self, ed: &mut Editor) -> Option<Chosen> {
        let held = self.around.take()?;
        ed.doc = ed.stable.clone();
        ed.dirty = true;
        let pieces = self.around_found.pieces.iter().flatten();
        let by = (!pieces.clone().all(|a| (a.by - held.by).abs() < 1e-6)).then_some(held.by);
        let gap = held.gap.filter(|g| !pieces.clone().all(|a| a.gap == *g));
        let margin = held.margin.filter(|m| !pieces.clone().all(|a| a.background == Some(*m)));
        (by.is_some() || gap.is_some() || margin.is_some()).then_some(Chosen { uids: held.uids, by, gap, margin })
    }
}
