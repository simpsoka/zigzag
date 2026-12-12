//! Edits of an outline-based satin stay in the SVG and normal undo history.
use super::Document;
use crate::params::Kind;
use crate::stitch::satin_guides::SatinGuides;
use crate::svg::{Geometry, Part};
use anyhow::{Result, anyhow, bail};

impl Document {
    pub(super) fn require_unguided_outlines(&self, indices: &[usize]) -> Result<()> {
        if indices
            .iter()
            .filter_map(|&i| self.shapes.get(i))
            .any(|s| s.satin_guides.is_some())
        {
            bail!(
                "this operation replaces outline topology; use Direct Selection and virtual divisions for guided satin"
            );
        }
        Ok(())
    }

    /// Prepare a closed outline, without automatically inventing stitch angles.
    pub fn prepare_satin_path(&mut self, index: usize) -> Result<()> {
        let s = self
            .shapes
            .get(index)
            .ok_or_else(|| anyhow!("no object {index}"))?;
        if s.part != Part::Fill || !matches!(s.geometry, Geometry::Fill { .. }) {
            bail!("select a filled outline to prepare guided satin");
        }
        let guides = self.satin_guide_outline(index)?;
        let s = &mut self.shapes[index];
        s.params.kind = Some(Kind::Satin);
        s.params.border = None;
        s.stitches = None;
        s.satin_guides.get_or_insert(guides);
        self.sync()?;
        self.plan_rev = super::next_rev();
        Ok(())
    }

    pub fn satin_guide_outline(&self, index: usize) -> Result<SatinGuides> {
        let (outline, frame) = self.usvg_path(self.parsed()?.as_ref(), index)?;
        if outline.is_empty() || outline.iter().any(|sub| !sub.closed) {
            bail!("guided satin needs closed outlines");
        }
        Ok(SatinGuides::new(outline).with_frame(frame))
    }

    pub fn set_satin_guides(&mut self, index: usize, mut guides: SatinGuides) -> Result<()> {
        let outline = self.edit_path(index)?;
        let s = self
            .shapes
            .get_mut(index)
            .ok_or_else(|| anyhow!("no object {index}"))?;
        if s.params.kind != Some(Kind::Satin) || s.part != Part::Fill {
            bail!("select a filled satin outline to edit directions");
        }
        guides.outline = outline;
        s.stitches = None;
        s.satin_guides =
            (guides.invalid || !guides.angle_lines.is_empty() || !guides.slice_lines.is_empty())
                .then_some(guides);
        self.sync()?;
        self.plan_rev = super::next_rev();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{self, PlanCache};
    use crate::geom::{P, affine_apply, rotate_about, scale_about, translation};
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4mm" height="10mm" viewBox="0 0 40 100"><path id="band" fill="#123456" d="M0 0H40V100H0Z"/></svg>"##;
    fn prepared() -> Document {
        let mut d = Document::from_svg(SVG, "satin", None).unwrap();
        d.prepare_satin_path(0).unwrap();
        d
    }
    fn direction(d: &mut Document, y: f64) {
        let mut g = d.shapes[0].satin_guides.clone().unwrap();
        g.add(
            false,
            [P::new(-26.0, y), P::new(28.0, y)].map(crate::stitch::satin_guides::Bead::free),
        );
        d.set_satin_guides(0, g).unwrap();
    }
    fn point(d: &Document) -> P {
        let g = d.shapes[0].satin_guides.as_ref().unwrap();
        g.line(&g.angle_lines[0]).unwrap()[0]
    }
    fn assert_satin_fallback(d: &Document) {
        let plan = d.plan();
        assert!(plan.per_shape[0] > 0);
        let opt = d.plan_options();
        let issues = crate::checks::check(&d.shapes, &plan, &opt, None, opt.cloth);
        assert!(
            issues.iter().any(|issue| issue.shape == Some(0)
                && issue.level == crate::checks::Level::Warning
                && issue.message.starts_with(crate::checks::SAID_SATIN_GUIDES)),
            "{issues:?}"
        );
        let mut automatic = d.clone();
        automatic.shapes[0].satin_guides = None;
        let expected = automatic.plan();
        assert_eq!(plan.stitch_count(), expected.stitch_count());
        assert_eq!(plan.trim_count(), expected.trim_count());
    }

    #[test]
    fn satin_guides_document_roundtrip_and_fallback() {
        let mut d = prepared();
        assert_satin_fallback(&d);
        assert!(design::coverage(&d.shapes[0]).is_some());
        let mut reopened = Document::from_svg(&d.to_svg().unwrap(), "saved", None).unwrap();
        assert!(reopened.shapes[0].satin_guides.is_some());
        assert_satin_fallback(&reopened);
        direction(&mut reopened, 0.0);
        let guided_plan = reopened.plan();
        assert!(guided_plan.stitch_count() > 0);
        assert!(guided_plan.notes.is_empty(), "{:?}", guided_plan.notes);
        let xml = reopened.to_svg().unwrap();
        let r = Document::from_svg(&xml, "saved", None).unwrap();
        assert_eq!(r.plan().stitch_count(), reopened.plan().stitch_count());
        assert!(point(&r).dist(point(&reopened)) < 0.001);
        // Repeated sync must not gradually change the payload or name.
        for _ in 0..4 {
            reopened.sync().unwrap();
        }
        assert_eq!(xml, reopened.to_svg().unwrap());
        let mut g = reopened.shapes[0].satin_guides.clone().unwrap();
        g.angle_lines[0].beads = [P::new(-26.0, 150.0), P::new(28.0, 150.0)]
            .map(crate::stitch::satin_guides::Bead::free);
        assert!(g.rails().is_err());
        reopened.set_satin_guides(0, g.clone()).unwrap();
        assert_satin_fallback(&reopened);
        g.invalid = true;
        reopened.set_satin_guides(0, g).unwrap();
        assert_satin_fallback(&reopened);
        assert!(reopened.break_into_columns(&[0]).is_err());
        // Ordinary satin is still automatic.
        d.shapes[0].satin_guides = None;
        d.sync().unwrap();
        assert!(d.plan().stitch_count() > 0);
    }
    #[test]
    fn satin_guides_loaded_inside_transformed_group() {
        let mut base = prepared();
        direction(&mut base, 0.0);
        let base_svg = base.to_svg().unwrap();
        let attr = base_svg
            .split("data-zigzag-satin=\"")
            .nth(1)
            .and_then(|s| s.split('\"').next())
            .unwrap();
        let grouped_svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4mm" height="10mm" viewBox="0 0 40 100"><g transform="translate(15, 25) rotate(12)"><path id="band" fill="#123456" d="M0 0H40V100H0Z" data-zigzag-satin="{attr}"/></g></svg>"##
        );
        let d = Document::from_svg(&grouped_svg, "grouped", None).unwrap();
        let g = d.shapes[0].satin_guides.as_ref().unwrap();
        assert!(g.rails().is_ok());
        assert!(d.plan().stitch_count() > 0);
        let before = g.line(&g.angle_lines[0]).unwrap();
        let saved = d.to_svg().unwrap();
        let reopened = Document::from_svg(&saved, "reopened", None).unwrap();
        let again = reopened.shapes[0].satin_guides.as_ref().unwrap();
        let after = again.line(&again.angle_lines[0]).unwrap();
        assert!(before[0].dist(after[0]) < 0.001);
        assert!(before[1].dist(after[1]) < 0.001);
        assert_eq!(reopened.plan().stitch_count(), d.plan().stitch_count());
    }
    #[test]
    fn large_irregular_satin_path_uses_short_turning_rows() {
        let mut d = Document::from_svg(
            include_str!("../../examples/satin-path-wide.svg"),
            "wide",
            None,
        )
        .unwrap();
        d.shapes[0].params.underlay = Some(false);
        let mut g = d.shapes[0].satin_guides.clone().unwrap();
        assert_eq!(g.angle_lines.len(), 1);
        let points = g.line(&g.angle_lines[0]).unwrap();
        g.angle_lines[0].beads = points.map(crate::stitch::satin_guides::Bead::free);
        assert!(g.rails().is_ok(), "{:?}", g.rails());
        d.set_satin_guides(0, g).unwrap();
        let plan = d.plan();
        assert!(plan.stitch_count() > 0);
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
        let longest = plan
            .blocks
            .iter()
            .flat_map(|b| &b.runs)
            .flat_map(|r| r.pts.windows(2).map(|w| w[0].dist(w[1])))
            .fold(0.0, f64::max);
        assert!(
            longest < 100.0,
            "wide guided region has a {longest} unit stitch"
        );
        let options = design::PlanOptions::default();
        let checks = crate::checks::check(&d.shapes, &plan, &options, None, options.cloth);
        assert!(
            checks
                .iter()
                .any(|item| item.message.starts_with(crate::checks::SAID_ROWS))
        );
    }
    #[test]
    fn guided_r_stays_in_one_thread_without_exposed_travel() {
        let mut d = Document::from_svg(
            include_str!("../../examples/satin-path-letters.svg"),
            "letters",
            None,
        )
        .unwrap();
        for shape in &mut d.shapes[..4] {
            shape.params.kind = Some(Kind::Skip);
        }
        let plan = d.plan();
        assert!(plan.per_shape[4] > 0);
        assert_eq!(plan.trim_count(), 0);
        assert!(crate::checks::exposed_travel(&plan).is_empty());
    }
    #[test]
    fn satin_guides_transforms_copy_and_reverse() {
        let mut d = prepared();
        direction(&mut d, 0.0);
        for m in [
            translation(P::new(12.0, 7.0)),
            rotate_about(P::new(0.0, 0.0), 0.3),
            scale_about(P::new(0.0, 0.0), -1.2, 0.8),
        ] {
            let before = point(&d);
            d.transform(&[0], m).unwrap();
            assert!(point(&d).dist(affine_apply(m, before)) < 0.01);
            assert!(d.shapes[0].satin_guides.as_ref().unwrap().rails().is_ok());
        }
        let p = point(&d);
        let copied = d.duplicate(&[0], P::new(80.0, 0.0)).unwrap()[0];
        let g = d.shapes[copied].satin_guides.as_ref().unwrap();
        assert!(g.line(&g.angle_lines[0]).unwrap()[0].dist(p + P::new(80.0, 0.0)) < 0.01);
        let old = d.shapes[0].satin_guides.as_ref().unwrap().rails().unwrap();
        let path = d
            .edit_path(0)
            .unwrap()
            .iter()
            .map(crate::bezier::reversed)
            .collect();
        d.set_path(0, &path).unwrap();
        assert!(point(&d).dist(p) < 0.01);
        let g = d.shapes[0].satin_guides.as_ref().unwrap();
        assert!(g.reverse);
        let new = g.rails().unwrap();
        assert!(new[0].a[0].dist(*old[0].a.last().unwrap()) < 0.01);
    }
    #[test]
    fn satin_guides_survive_point_insertion_and_invalidate_the_plan_cache() {
        let mut d = prepared();
        direction(&mut d, -10.0);
        direction(&mut d, 10.0);
        let mut cache = PlanCache::default();
        let first = d.plan_cached(&mut cache);
        let mut g = d.shapes[0].satin_guides.clone().unwrap();
        g.angle_lines[1].beads[1] = crate::stitch::satin_guides::Bead::free(P::new(26.0, 30.0));
        d.set_satin_guides(0, g).unwrap();
        let second = d.plan_cached(&mut cache);
        assert_ne!(
            format!("{:?}", first.blocks),
            format!("{:?}", second.blocks)
        );
        assert_eq!(
            format!("{:?}", second.blocks),
            format!("{:?}", d.plan().blocks)
        );
        let mut path = d.edit_path(0).unwrap();
        let before = d.shapes[0]
            .satin_guides
            .as_ref()
            .unwrap()
            .angle_lines
            .clone();
        let midpoint = path[0].anchors[0].p.lerp(path[0].anchors[1].p, 0.5);
        path[0]
            .anchors
            .insert(1, crate::bezier::Anchor::corner(midpoint));
        d.set_path(0, &path).unwrap();
        let guides = d.shapes[0].satin_guides.as_ref().unwrap();
        assert_eq!(guides.angle_lines, before);
        assert!(guides.rails().is_ok(), "{:?}", guides.rails());
        assert!(d.plan().stitch_count() > 0);
    }
    #[test]
    fn satin_guides_bad_metadata_falls_back_and_reports_an_issue_after_reopen() {
        let svg = SVG.replace("id=\"band\"", "id=\"band_satin\" data-zigzag-satin=\"bad\"");
        let d = Document::from_svg(&svg, "bad", None).unwrap();
        assert_satin_fallback(&d);
        let r = Document::from_svg(&d.to_svg().unwrap(), "bad", None).unwrap();
        assert_satin_fallback(&r);
    }
    #[test]
    fn satin_guides_authored_example_generates_two_regions() {
        let d = Document::from_svg(include_str!("../../examples/satin-path.svg"), "elbow", None)
            .unwrap();
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(
            d.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .rails()
                .unwrap()
                .len(),
            2
        );
        assert!(d.plan().stitch_count() > 0);
    }
    #[test]
    fn satin_guides_letters_round_save_and_reopen() {
        let mut d = Document::from_svg(
            include_str!("../../examples/satin-path-letters.svg"),
            "letters",
            None,
        )
        .unwrap();
        assert_eq!(d.shapes.len(), 5);
        for i in 0..4 {
            let original = d.shapes[i].satin_guides.clone().unwrap();
            assert!(
                original.rails().is_ok(),
                "{}: {:?}",
                d.shapes[i].id,
                original.rails()
            );
            assert!(d.plan().per_shape[i] > 0);
            for radius in [3.0, 7.0, 0.0] {
                d.round_corners(&[i], radius, crate::bezier::CornerKind::Round, &[])
                    .unwrap();
                let g = d.shapes[i].satin_guides.as_ref().unwrap();
                assert!(!g.invalid);
                assert_eq!(g.angle_lines.len(), original.angle_lines.len());
                assert_eq!(g.slice_lines.len(), original.slice_lines.len());
                assert!(
                    g.rails().is_ok(),
                    "{} radius {radius}: {:?}",
                    d.shapes[i].id,
                    g.rails()
                );
                assert!(d.plan().per_shape[i] > 0);
            }
        }
        let saved = d.to_svg().unwrap();
        let reopened = Document::from_svg(&saved, "letters", None).unwrap();
        assert_eq!(reopened.plan().stitch_count(), d.plan().stitch_count());
    }

    #[test]
    fn satin_guides_round_corners_preserves_directions_and_generation() {
        let mut d = prepared();
        let mut guides = d.shapes[0].satin_guides.clone().unwrap();
        guides.add(
            false,
            [
                guides.nearest(P::new(-20.0, 0.0)).unwrap().0,
                guides.nearest(P::new(20.0, 0.0)).unwrap().0,
            ],
        );
        d.set_satin_guides(0, guides).unwrap();
        d.round_corners(&[0], 5.0, crate::bezier::CornerKind::Round, &[])
            .unwrap();
        let g = d.shapes[0].satin_guides.as_ref().unwrap();
        assert!(!g.invalid);
        assert_eq!(g.angle_lines.len(), 1);
        assert!(g.rails().is_ok(), "{:?}", g.rails());
        assert!(d.plan().stitch_count() > 0);
        d.round_corners(&[0], 0.0, crate::bezier::CornerKind::Round, &[])
            .unwrap();
        assert!(!d.shapes[0].satin_guides.as_ref().unwrap().invalid);
        assert!(d.plan().stitch_count() > 0);
    }
}
