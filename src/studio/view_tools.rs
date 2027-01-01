//! Measure and the start and end markers are the editor's
//! (`zigzag::editor::tools::view_tools`), and the grid and needle points
//! are drawn by `zigzag::editor::canvas`; what's here is the tools'
//! dispatch and the studio's calls into them.
//!
//! Canvas helpers: mm grid, needle points, measuring, the pen tool for drawing
//! shapes and manual stitches, sewing-order tools and the worksheet.

use crate::app::{SPM, Studio, Tool};
use crate::canvas::View;
use eframe::egui::{self, Rect};
use zigzag::design::Design;
#[allow(unused_imports)]
pub use zigzag::editor::tools::view_tools::*;
#[allow(unused_imports)]
pub use zigzag::editor::canvas::grid_steps;

/// Grid lines (see `zigzag::editor::canvas::draw_grid`).
pub fn draw_grid(painter: &egui::Painter, rect: Rect, view: &View) {
    let mut o = zigzag::editor::overlay::Overlay::default();
    zigzag::editor::canvas::draw_grid(&mut o, rect, view);
    crate::canvas::paint_overlay(painter, o);
}

/// The grid's labels (see `zigzag::editor::canvas::draw_grid_labels`).
pub fn draw_grid_labels(painter: &egui::Painter, rect: Rect, view: &View) {
    let mut o = zigzag::editor::overlay::Overlay::default();
    zigzag::editor::canvas::draw_grid_labels(&mut o, rect, view, &crate::canvas::look(painter.ctx()));
    crate::canvas::paint_overlay(painter, o);
}

/// Needle points (see `zigzag::editor::canvas::draw_points`).
pub fn draw_points(painter: &egui::Painter, rect: Rect, view: &View, d: &Design, limit: usize) {
    let mut o = zigzag::editor::overlay::Overlay::default();
    zigzag::editor::canvas::draw_points(&mut o, rect, view, d, limit);
    crate::canvas::paint_overlay(painter, o);
}

impl Studio {

    /// The drawing tools on the canvas this frame (`Workspace::drawing_tools`,
    /// in `zigzag::editor::tools::view_tools`), with the window told and
    /// answered, and the window's own parts: the tool's options bar, and
    /// typing.
    pub fn view_tools_canvas(
        &mut self,
        ui: &egui::Ui,
        input: &crate::canvas_input::CanvasInput,
        painter: &egui::Painter,
        rect: Rect,
    ) {
        self.tell_ws();
        let mut overlay = zigzag::editor::overlay::Overlay::default();
        let busy = self.ws.drawing_tools(&mut self.ed, input, &mut overlay, rect);
        crate::canvas::paint_overlay(painter, overlay);
        self.after_ws();
        self.keep_pen();
        self.apply_ws_cursor(ui.ctx());
        if !busy {
            return;
        }
        let bar = match self.ws.tool {
            Tool::Direct if self.stitch_edit_index().is_none() && self.ws.borrowed.is_none() => {
                Some("direct-options")
            }
            Tool::Eraser => Some("eraser-options"),
            Tool::Blob => Some("blob-options"),
            Tool::PaintBucket => Some("bucket-options"),
            Tool::Shape => Some("shape-options"),
            Tool::Brush => Some("brush-options"),
            Tool::Pencil => Some("pencil-options"),
            Tool::Smooth => Some("smooth-options"),
            Tool::Pen => Some("pen-options"),
            Tool::Curvature => Some("curvature-options"),
            Tool::Column => Some("column-options"),
            _ => None,
        };
        if let Some(id) = bar {
            self.show_tool_bar(ui.ctx(), ui.make_persistent_id(id), rect);
        }
        if matches!(self.ws.tool, Tool::Text | Tool::TypeOnPath) {
            self.type_canvas(ui, input, rect);
        }
    }

    /// `Workspace::group_colors` (in `zigzag::editor::tools::view_tools`), with the window told and answered.
    pub fn group_colors(&mut self) {
        self.tell_ws();
        self.ws.group_colors(&mut self.ed);
        self.after_ws();
    }

    pub fn move_selected_to(&mut self, first: bool) {
        let mut idx = self.sel_indices();
        if idx.is_empty() {
            return;
        }
        idx.sort_unstable();
        let uids: Vec<usize> = idx.iter().map(|&i| self.ed.doc.shapes[i].uid).collect();
        let _ = self.structural(|d| {
            let mut moving = Vec::new();
            for &i in idx.iter().rev() {
                moving.push(d.shapes.remove(i));
            }
            moving.reverse();
            if first {
                d.shapes.splice(0..0, moving);
            } else {
                d.shapes.extend(moving);
            }
            Ok(())
        });
        let new: Vec<usize> = uids
            .iter()
            .filter_map(|u| self.ed.doc.shapes.iter().position(|s| s.uid == *u))
            .collect();
        self.set_selection(&new);
    }

    pub fn worksheet_html(&self) -> anyhow::Result<String> {
        zigzag::formats::worksheet::html(&self.ed.design, &self.worksheet_info())
    }

    /// What the worksheet says besides the stitches: the title, fabric,
    /// hoop, thread chart and the unit (View › Units) sizes are given in.
    pub(crate) fn worksheet_info(&self) -> zigzag::formats::worksheet::WorksheetInfo {
        let (hw, hh) = self.hoop_dims();
        zigzag::formats::worksheet::WorksheetInfo {
            title: if self.ed.doc.name.is_empty() {
                "Design".into()
            } else {
                self.ed.doc.name.clone()
            },
            fabric: self.ed.doc.settings.fabric().name.to_string(),
            unit: self.dock.units.on_worksheet(),
            hoop: Some((self.hoop_label(), hw, hh)),
            background: self.ed.doc.settings.cloth,
            names: self.ed.names.clone(),
            spm: SPM,
            chart: self.brand.worksheet_chart(),
            file_threads: self.worksheet_threads(),
        }
    }

    /// The threads the worksheet names as given: the machine file's own,
    /// and, with My Charts set, every other thread as named here (so one
    /// that is exactly another maker's thread isn't named after it).
    fn worksheet_threads(&self) -> Vec<([u8; 3], zigzag::formats::read::FileThread)> {
        let mut v = self.ed.doc.file_threads();
        if self.prefs.my_charts.is_empty() {
            return v;
        }
        for (c, ..) in self.design_threads() {
            if v.iter().any(|(k, _)| *k == c) {
                continue;
            }
            let (b, name, number) = crate::threads::named(self.brand, c);
            v.push((
                c,
                zigzag::formats::read::FileThread {
                    brand: b.label().to_string(),
                    number: number.unwrap_or_default().to_string(),
                    name: name.to_string(),
                },
            ));
        }
        v
    }
}

impl Studio {

    /// `Workspace::draw_markers` (in `zigzag::editor::tools::view_tools`), with the window told and answered.
    pub fn draw_markers(&self, painter: &egui::Painter, rect: Rect) {
        self.tell_ws();
        let mut overlay = zigzag::editor::overlay::Overlay::default();
        let r = self.ws.draw_markers(&self.ed, &mut overlay, rect);
        crate::canvas::paint_overlay(painter, overlay);
        r
    }

}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use crate::app::{SPM, Studio, Tool};
    #[allow(unused_imports)]
    use crate::canvas::View;
    #[allow(unused_imports)]
    use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
    #[allow(unused_imports)]
    use zigzag::design::Design;
    #[allow(unused_imports)]
    use zigzag::geom::P;
    #[allow(unused_imports)]
    use zigzag::i18n::tr;
    #[allow(unused_imports)]
    use zigzag::tr;
    use super::*;
    use eframe::egui::Key;
    use egui_kittest::Harness;
    use std::path::PathBuf;
    use zigzag::params::Kind;

    fn studio(file: Option<&str>) -> Harness<'static, Studio> {
        let path =
            file.map(|f| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/")).join(f));
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 860.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(path, None),
            );
        h.run_steps(4);
        h
    }

    fn click_at(h: &mut Harness<'_, Studio>, at: Pos2) {
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
    }

    fn drag(h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2) {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(2);
    }

    #[test]
    fn a_floating_agent_panel_steps_away_for_the_canvas_and_the_tools_if_asked() {
        use crate::dock::{PanelId, Place};
        let mut h = studio(Some("badge.svg"));
        let agent = PanelId::Agent;
        h.state_mut().dock.move_panel(agent, Place::Float, None);
        h.state_mut().dock.reveal(agent);
        h.run_steps(2);
        assert_eq!(h.state().dock.place_of(agent), Place::Float);
        // (Top right of the canvas: clear of the panel in the lower left.)
        let r = h.state().ws.canvas_rect;
        let at = Pos2::new(r.right() - 60.0, r.top() + 60.0);

        // On as it comes; off, the panel stays.
        assert!(h.state().dock.agent_auto_hide);
        h.state_mut().dock.agent_auto_hide = false;
        click_at(&mut h, at);
        h.state_mut().set_tool(Tool::Pen);
        h.run_steps(2);
        assert!(h.state().dock.visible(agent));

        // On: a click on the canvas puts it away...
        h.state_mut().dock.agent_auto_hide = true;
        h.state_mut().set_tool(Tool::Select);
        h.state_mut().dock.reveal(agent);
        h.run_steps(2);
        click_at(&mut h, at);
        assert!(!h.state().dock.visible(agent));
        // ...and so does picking another tool, but not the one in hand.
        h.state_mut().dock.reveal(agent);
        h.run_steps(2);
        h.state_mut().set_tool(Tool::Select);
        assert!(h.state().dock.visible(agent));
        h.state_mut().set_tool(Tool::Hand);
        assert!(!h.state().dock.visible(agent));

        // Not while pinning notes for the agent: those clicks are for it.
        h.state_mut().set_tool(Tool::Select);
        h.state_mut().dock.reveal(agent);
        h.state_mut().review.annotating = true;
        h.run_steps(2);
        click_at(&mut h, at);
        assert!(h.state().dock.visible(agent));
    }

    #[test]
    fn measure_reads_distance_angle_and_size_in_the_unit() {
        let mut h = studio(None);
        h.state_mut().prefs.smart_guides = false;
        h.key_press(Key::I);
        h.run_steps(1);
        assert_eq!(h.state().ws.tool, Tool::Measure);
        let c = h.state().ws.canvas_rect.center();
        let s = h.state().ws.view.scale; // points per mm
        drag(&mut h, c, c + Vec2::new(30.0 * s, -40.0 * s));
        let (a, b) = h.state().ws.view_tools.measure.expect("measured");
        assert!(((b - a).len() - 500.0).abs() < 1.0, "{a:?} {b:?}");
        let text = measure_text(a, b);
        assert!(text.starts_with("D  50 mm"), "{text}");
        assert!(text.contains("Angle  53.1°"), "{text}");
        assert!(text.contains("W  30 mm    H  40 mm"), "{text}");
        // Shown in inches once they're chosen (and nothing in the document changed).
        h.state_mut()
            .run_action(crate::commands::Action::Units(crate::units::Unit::In));
        h.run_steps(1);
        assert!(measure_text(a, b).starts_with("D  1.969 in"));
        assert!(h.state().ed.doc.shapes.is_empty());
        assert!(!h.state().ed.modified);
        // It stays after the drag; Escape clears it.
        h.run_steps(2);
        assert!(h.state().ws.view_tools.measure.is_some());
        h.key_press(Key::Escape);
        h.run_steps(1);
        assert!(h.state().ws.view_tools.measure.is_none());
    }

    #[test]
    fn measure_snaps_to_the_grid_and_shift_keeps_it_level() {
        let mut h = studio(None);
        h.state_mut().prefs.smart_guides = false;
        h.state_mut().ws.view_tools.grid = true;
        h.state_mut()
            .run_action(crate::commands::Action::Units(crate::units::Unit::In));
        h.state_mut().set_tool(Tool::Measure);
        h.run_steps(1);
        let c = h.state().ws.canvas_rect.center();
        drag(&mut h, c + Vec2::new(3.0, 2.0), c + Vec2::new(97.0, 41.0));
        let (a, b) = h.state().ws.view_tools.measure.unwrap();
        let step = grid_steps(&h.state().ws.view).0;
        for v in [a.x, a.y, b.x, b.y] {
            let k = v / step;
            assert!((k - k.round()).abs() < 1e-6, "{v} on a {step} grid");
        }
        // With the grid still visible but Snap to Grid off, points don't snap to it.
        h.state_mut().prefs.snap_to_grid = false;
        drag(&mut h, c + Vec2::new(3.0, 2.0), c + Vec2::new(97.0, 41.0));
        let (a, b) = h.state().ws.view_tools.measure.unwrap();
        assert!(h.state().ws.view_tools.grid);
        assert!(
            [a.x, a.y, b.x, b.y]
                .iter()
                .any(|&v| ((v / step) - (v / step).round()).abs() > 1e-3),
            "expected off-grid points when snap_to_grid is false: {a:?} {b:?}"
        );
        h.state_mut().prefs.snap_to_grid = true;
        // Shift: level, however the pointer wanders.
        h.state_mut().ws.view_tools.grid = false;
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
        drag(&mut h, c, c + Vec2::new(120.0, 9.0));
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        let (a, b) = h.state().ws.view_tools.measure.unwrap();
        assert!((a.y - b.y).abs() < 1e-6 && b.x > a.x, "{a:?} {b:?}");
    }

    #[test]
    fn grid_lines_fall_on_the_units_steps() {
        let view = crate::canvas::View {
            center: P::default(),
            scale: 8.0,
        };
        crate::units::set_current(crate::units::Unit::Mm);
        assert_eq!(grid_steps(&view), (10.0, 100.0)); // 1 mm, labels each cm
        crate::units::set_current(crate::units::Unit::In);
        let (minor, major) = grid_steps(&view);
        assert!((minor - 254.0 / 16.0).abs() < 1e-9 && (major - 127.0).abs() < 1e-9);
        crate::units::set_current(crate::units::Unit::Mm);
    }

    /// Size and Hoop are both in the unit chosen, whatever kind of hoop
    /// it is; points and pixels are millimetres there.
    #[test]
    fn the_worksheets_size_and_hoop_follow_the_unit() {
        use crate::units::Unit;
        use zigzag::hoop::{Hoop, HoopShape};
        let mut h = studio(Some("mosaic.svg"));
        h.run_steps(3);
        let s = h.state_mut();
        s.choose_machine(None);
        let b = s.ed.design.bounds();
        let (w, t) = (b.width() / 10.0, b.height() / 10.0);
        let mm = format!("{w:.1} × {t:.1} mm");
        let mighty = zigzag::machine::accessory::find("mighty-115x115").unwrap().1.on(None);
        assert_eq!(mighty.size(), (115.0, 115.0));
        let hoops = [
            (Hoop::rect(100.0, 100.0), None, "4×4 in (100 × 100 mm)", "4×4 in (10 × 10 cm)", "4×4 in (3.937 × 3.937 in)"),
            (Hoop::rect(70.0, 70.0), None, "70 × 70 mm", "7 × 7 cm", "2.756 × 2.756 in"),
            (Hoop::rect(160.0, 155.5), None, "Custom · 160 × 155.5 mm", "Custom · 16 × 15.55 cm", "Custom · 6.299 × 6.122 in"),
            (Hoop::new(100.0, 100.0, HoopShape::Round), None, "100 × 100 mm · round", "10 × 10 cm · round", "3.937 × 3.937 in · round"),
            (mighty, Some("mighty-115x115"), "115 × 115 mm · Mighty Hoop 5.5″", "11.5 × 11.5 cm · Mighty Hoop 5.5″", "4.528 × 4.528 in · Mighty Hoop 5.5″"),
        ];
        for (hoop, preset, in_mm, in_cm, in_inches) in hoops {
            s.ed.doc.settings.set_hoop(hoop, preset);
            for (unit, size, hoop) in [
                (Unit::Mm, mm.clone(), in_mm),
                (Unit::Cm, Unit::Cm.fmt(b.width()).replace(" cm", "") + " × " + &Unit::Cm.fmt(b.height()), in_cm),
                (Unit::In, Unit::In.fmt(b.width()).replace(" in", "") + " × " + &Unit::In.fmt(b.height()), in_inches),
                (Unit::Pt, mm.clone(), in_mm),
                (Unit::Px, mm.clone(), in_mm),
            ] {
                s.set_units(unit);
                let html = s.worksheet_html().unwrap();
                assert_eq!(html.matches(&format!("<dt>Size</dt><dd>{size}</dd>")).count(), 2, "{unit:?}: {size}");
                assert!(html.contains(&format!("<dt>Hoop</dt><dd>{hoop}</dd>")), "{unit:?}: {hoop}, not {}", s.hoop_label());
            }
        }
        s.set_units(Unit::Mm);
    }

    #[test]
    fn pen_tool_draws_a_filled_shape_and_a_line() {
        let mut h = studio(None);
        h.state_mut().ws.tool = Tool::Pen;
        h.run_steps(1);
        let rect = h.state().ws.canvas_rect;
        let c = rect.center();
        for p in [c, c + Vec2::new(80.0, 0.0), c + Vec2::new(40.0, 70.0), c] {
            h.hover_at(p);
            h.run_steps(1);
            h.drag_at(p);
            h.run_steps(1);
            h.drop_at(p);
            h.run_steps(2);
        }
        assert_eq!(
            h.state().ed.doc.shapes.len(),
            1,
            "clicking the first point closes the shape"
        );
        assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Fill));
        assert!(h.state().ed.design.stitch_count() > 50);

        for p in [c + Vec2::new(0.0, -100.0), c + Vec2::new(120.0, -100.0)] {
            h.hover_at(p);
            h.run_steps(1);
            h.drag_at(p);
            h.run_steps(1);
            h.drop_at(p);
            h.run_steps(2);
        }
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().ed.doc.shapes.len(), 2);
        assert_eq!(h.state().ed.doc.shapes[1].params.kind, Some(Kind::Run));
        assert_eq!(h.state().ed.undo.len(), 2);
    }

    #[test]
    fn command_y_switches_to_stitch_lines() {
        let mut h = studio(Some("badge.svg"));
        assert_eq!(
            h.state().ws.view_tools.stitch_view,
            crate::canvas::StitchView::Thread
        );
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Y);
        h.run_steps(2);
        assert_eq!(
            h.state().ws.view_tools.stitch_view,
            crate::canvas::StitchView::Lines
        );
    }

    #[test]
    fn hand_tool_pans_without_selecting() {
        let mut h = studio(Some("badge.svg"));
        h.state_mut().ws.tool = Tool::Hand;
        h.run_steps(1);
        let before = h.state().ws.view.center;
        let c = h.state().ws.canvas_rect.center();
        h.hover_at(c);
        h.run_steps(1);
        h.drag_at(c);
        h.run_steps(1);
        for k in 1..=3 {
            h.hover_at(c + Vec2::new(30.0 * k as f32, 0.0));
            h.run_steps(1);
        }
        h.drop_at(c + Vec2::new(90.0, 0.0));
        h.run_steps(2);
        assert!(h.state().ws.view.center.x < before.x - 1.0, "view moved");
        assert!(h.state().ed.undo.is_empty(), "nothing was edited");
    }

    #[test]
    fn a_stamps_crosshair_is_dragged_catches_the_middle_and_goes_back_to_it() {
        use zigzag::params::Kind;
        for tool in [Tool::Select, Tool::Direct] {
            let badge = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
            // (Frames as quick as a screen's, for a double-click to be one.)
            let mut h = Harness::builder()
                .with_size(Vec2::new(1400.0, 860.0))
                .with_step_dt(1.0 / 60.0)
                .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(Some(badge), None));
            h.run_steps(24);
            h.set_size(Vec2::new(1400.0, 1000.0));
            let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
            h.state_mut().set_selection(&[sun]);
            {
                let s = h.state_mut();
                let p = &mut s.ed.doc.shapes[sun].params;
                (p.kind, p.motif) = (Some(Kind::Fill), Some(vec![vec![(0.0, 0.0), (4.0, 4.0), (0.0, 8.0)]]));
                s.set_tool(tool);
            }
            h.run_steps(3);
            let rect = h.state().ws.canvas_rect;
            let stamp = |h: &egui_kittest::Harness<'_, Studio>| {
                let s = h.state();
                s.ws.marker_positions(&s.ed, rect).iter().find(|(m, _)| *m == Marker::Stamp).map(|(_, at)| *at)
            };
            let offset = |h: &egui_kittest::Harness<'_, Studio>| h.state().ed.doc.shapes[sun].params.offset;
            assert_eq!(stamp(&h), None, "{tool:?}: it's all over the shape");
            h.state_mut().ed.doc.shapes[sun].params.layout = Some(zigzag::stitch::motif::Layout::Single);
            h.run_steps(3);
            let home = stamp(&h).expect("the crosshair");
            let outline = |h: &egui_kittest::Harness<'_, Studio>| crate::app::shape_bounds(&h.state().ed.doc.shapes[sun]).min;
            let was = outline(&h);
            let to = home + Vec2::new(40.0, -30.0);
            drag(&mut h, home, to);
            let now = stamp(&h).unwrap();
            assert!(now.distance(to) < 4.0, "{tool:?}: {now:?}, not {to:?}");
            let (x, y) = offset(&h).unwrap();
            assert!(x > 0.0 && y < 0.0, "{tool:?}: {x} {y}");
            assert_eq!(outline(&h), was, "{tool:?}: the shape stays");
            // Let go near the middle, it's in the middle.
            drag(&mut h, now, home + Vec2::new(3.0, 3.0));
            assert_eq!(offset(&h), None, "{tool:?}");
            // A double-click puts it back there, whatever lies under it.
            drag(&mut h, home, to);
            assert!(offset(&h).is_some());
            let now = stamp(&h).unwrap();
            crate::app::tests::double_click(&mut h, now);
            h.run_steps(3);
            assert_eq!(offset(&h), None, "{tool:?}");
            assert_eq!(h.state().ws.tool, tool);
            // An end of its arrow turns it, and only it.
            let end = |h: &egui_kittest::Harness<'_, Studio>, which: Marker| {
                let s = h.state();
                s.ws.marker_positions(&s.ed, rect).iter().find(|(m, _)| *m == which).map(|(_, at)| *at).unwrap()
            };
            let turn = |h: &egui_kittest::Harness<'_, Studio>| h.state().ed.doc.shapes[sun].params.turn;
            let rows = h.state().ed.doc.shapes[sun].params.angle;
            let ahead = end(&h, Marker::StampAhead);
            drag(&mut h, ahead, home + Vec2::new(0.0, 60.0));
            assert_eq!(turn(&h), Some(90.0), "{tool:?}: down is a quarter turn clockwise");
            let behind = end(&h, Marker::StampBehind);
            drag(&mut h, behind, home - Vec2::new(60.0, 0.0));
            assert_eq!((turn(&h), offset(&h)), (None, None), "{tool:?}");
            assert_eq!(h.state().ed.doc.shapes[sun].params.angle, rows);
        }
    }

    #[test]
    fn a_contours_center_and_joins_are_placed_and_dragged() {
        use zigzag::params::Kind;
        use zigzag::stitch::contour::{Follow, RingJoin};
        for tool in [Tool::Select, Tool::Direct] {
            let mut h = studio(Some("badge.svg"));
            h.set_size(Vec2::new(1400.0, 1000.0));
            let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
            h.state_mut().set_selection(&[sun]);
            {
                let s = h.state_mut();
                let p = &mut s.ed.doc.shapes[sun].params;
                (p.kind, p.follow, p.rings, p.spacing) = (Some(Kind::Contour), Some(Follow::Circle), Some(RingJoin::Sewn), Some(3.0));
                s.set_tool(tool);
            }
            h.run_steps(3);
            let rect = h.state().ws.canvas_rect;
            let shape = |h: &egui_kittest::Harness<'_, Studio>| h.state().ed.doc.shapes[sun].clone();
            let on_screen = |h: &egui_kittest::Harness<'_, Studio>, p: P| h.state().ws.view.to_screen(rect, p);
            let was = zigzag::design::contour_middle(&shape(&h)).unwrap();
            let to = was + P::new(40.0, -25.0);
            let (a, b) = (on_screen(&h, was), on_screen(&h, to));
            // Not set, there's no marker to catch a drag of the object.
            let shown = |h: &egui_kittest::Harness<'_, Studio>| {
                let s = h.state();
                s.ws.marker_positions(&s.ed, rect).iter().any(|(m, _)| *m == Marker::Middle)
            };
            assert!(!shown(&h), "{tool:?}");
            let set = zigzag::design::contour_middle_from(&shape(&h), was);
            h.state_mut().ed.doc.shapes[sun].params.middle = Some(set);
            h.run_steps(2);
            assert!(shown(&h), "{tool:?}");
            drag(&mut h, a, b);
            let now = zigzag::design::contour_middle(&shape(&h)).unwrap();
            assert!(shape(&h).params.middle.is_some() && now.dist(to) < 6.0, "{tool:?}: {now:?}, not {to:?}");
            // It goes where the object goes.
            h.state_mut().ed.doc.transform(&[sun], [1.0, 0.0, 0.0, 1.0, 30.0, 0.0]).unwrap();
            let moved = zigzag::design::contour_middle(&shape(&h)).unwrap();
            assert!(moved.dist(now + P::new(30.0, 0.0)) < 1.0, "{moved:?}");
            // The joins: At a point, a click on the outline, and a drag along it.
            h.run_steps(3);
            h.state_mut().ws.view_tools.marker_pick = Some(Marker::Join);
            let bounds = crate::app::shape_bounds(&shape(&h));
            let (left, right) = (P::new(bounds.min.x, bounds.center().y), P::new(bounds.max.x, bounds.center().y));
            let (l, r) = (on_screen(&h, left), on_screen(&h, right));
            click_at(&mut h, l);
            h.run_steps(2);
            let at = |h: &egui_kittest::Harness<'_, Studio>| {
                let s = shape(h);
                zigzag::design::outline_at(&s.geometry, s.params.join_at.expect("placed")).unwrap()
            };
            assert!(at(&h).dist(left) < 6.0, "{tool:?}: {:?}", at(&h));
            drag(&mut h, l, r);
            assert!(at(&h).dist(right) < 6.0, "{tool:?}: {:?}", at(&h));
        }
    }

    #[test]
    fn start_and_end_markers_are_placed_and_dragged() {
        let mut h = studio(Some("badge.svg"));
        // (Tall enough for the advanced Stitch panel's last rows, with its Inset row, to show Start.)
        h.set_size(Vec2::new(1400.0, 1000.0));
        h.state_mut().prefs.advanced = true;
        let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
        h.state_mut().set_selection(&[sun]);
        h.run_steps(2);
        // The Stitch panel's Start menu's Set Start Point, then a click on
        // the sun's left edge.
        crate::dock::choose_in_sewing_menu(&mut h, "Start", "Set Start Point");
        assert_eq!(h.state().ws.view_tools.marker_pick, Some(Marker::Start));
        let rect = h.state().ws.canvas_rect;
        let b = crate::app::shape_bounds(&h.state().ed.doc.shapes[sun]);
        let left = h
            .state()
            .ws.view
            .to_screen(rect, P::new(b.min.x, b.center().y));
        click_at(&mut h, left);
        h.run_steps(2);
        let t = h.state().ed.doc.shapes[sun].params.start.expect("placed");
        let at = zigzag::design::outline_at(&h.state().ed.doc.shapes[sun].geometry, t).unwrap();
        assert!(at.dist(P::new(b.min.x, b.center().y)) < 5.0, "{at:?}");
        assert_eq!(h.state().ws.view_tools.marker_pick, None);
        // Drag the marker round to the right edge.
        let right = h
            .state()
            .ws.view
            .to_screen(rect, P::new(b.max.x, b.center().y));
        drag(&mut h, left, right);
        let t2 = h.state().ed.doc.shapes[sun].params.start.unwrap();
        let at2 = zigzag::design::outline_at(&h.state().ed.doc.shapes[sun].geometry, t2).unwrap();
        assert!(at2.dist(P::new(b.max.x, b.center().y)) < 5.0, "{at2:?}");
        assert!(h.state().ed.modified);
        // Clear each point separately from its menu; the token round-trips
        // through the SVG.
        crate::dock::choose_in_sewing_menu(&mut h, "End", "Set End Point");
        click_at(&mut h, left);
        h.run_steps(2);
        assert!(h.state().ed.doc.shapes[sun].params.end.is_some());
        let svg = h.state().ed.doc.to_svg().unwrap();
        assert!(svg.contains("st=") && svg.contains("en="), "{svg}");
        crate::dock::choose_in_sewing_menu(&mut h, "Start", "Clear Start Point");
        let p = &h.state().ed.doc.shapes[sun].params;
        assert!(p.start.is_none() && p.end.is_some());
        crate::dock::choose_in_sewing_menu(&mut h, "End", "Clear End Point");
        let p = &h.state().ed.doc.shapes[sun].params;
        assert!(p.start.is_none() && p.end.is_none());
    }

    #[test]
    fn redwork_is_a_style_and_starts_on_any_of_its_lines() {
        use egui_kittest::kittest::Queryable;
        let mut h = studio(None);
        h.set_size(Vec2::new(1400.0, 1000.0));
        h.state_mut().prefs.advanced = true;
        // A drawing that's one object already: a stem and two branches, one
        // of them 0.6 mm short of it.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="50mm" viewBox="0 0 60 50">
            <path id="stem" d="M30 45 L30 10 M30 25 L15 15 M30.6 25 L45 15" fill="none" stroke="#cc0000" stroke-width="0.3"/>
        </svg>"##;
        h.state_mut().set_document(zigzag::document::Document::from_svg(svg, "stem", None).unwrap());
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        let runs = |h: &Harness<'_, Studio>| h.state().ed.doc.plan().blocks[0].runs.len();
        assert!(h.query_by_label("Join gaps").is_none(), "only redwork's");
        assert!(runs(&h) > 1);
        crate::bean::tests::choose(&mut h, "Redwork");
        assert!(h.state().ed.doc.shapes[0].params.is_redwork());
        assert_eq!(runs(&h), 1);
        assert!(h.query_by_label("Join gaps").is_some());
        // Its start, on the third of its lines; then dragged to the second.
        crate::dock::choose_in_sewing_menu(&mut h, "Start", "Set Start Point");
        let rect = h.state().ws.canvas_rect;
        let line = |h: &Harness<'_, Studio>, k: usize| {
            let zigzag::svg::Geometry::Stroke { lines, .. } = &h.state().ed.doc.shapes[0].geometry else { panic!("lines") };
            *lines[k].0.last().unwrap()
        };
        let on = |h: &Harness<'_, Studio>, p: P| h.state().ws.view.to_screen(rect, p);
        let (third, second) = (line(&h, 2), line(&h, 1));
        let at = on(&h, third);
        click_at(&mut h, at);
        h.run_steps(2);
        let start = |h: &Harness<'_, Studio>| h.state().ed.doc.shapes[0].params.start.expect("placed");
        assert!((2.0..3.0).contains(&start(&h)), "{}", start(&h));
        let (from, to) = (on(&h, third), on(&h, second));
        drag(&mut h, from, to);
        assert!((1.0..2.0).contains(&start(&h)), "{}", start(&h));
        let first = h.state().ed.doc.plan().blocks[0].runs[0].pts[0];
        assert!(first.dist(second) < 12.0, "{first:?}, not {second:?}");
        // And back to a single run, its gap kept out of the way.
        crate::bean::tests::choose(&mut h, "Single");
        let p = &h.state().ed.doc.shapes[0].params;
        assert!(!p.is_redwork() && p.run_repeats() == 1);
        assert!(h.query_by_label("Join gaps").is_none());
    }

    #[test]
    fn trim_stop_and_connect_are_in_the_panels() {
        let mut h = studio(Some("badge.svg"));
        // (Tall enough for the panel's last rows, which these are.)
        h.set_size(Vec2::new(1400.0, 940.0));
        h.state_mut().prefs.advanced = true;
        let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
        h.state_mut().set_selection(&[sun]);
        h.run_steps(2);
        let undos = h.state().ed.undo.len();
        // (Set by hand, it's kept where it was seen in the sewing order,
        // which can move it in the document: found by name each time, and
        // still the one selected.)
        let choose = |h: &mut Harness<'_, Studio>, menu: &str, item: &str| {
            crate::dock::choose_in_sewing_menu(h, menu, item);
            let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
            assert_eq!(h.state().sel_indices(), vec![sun], "{item}");
        };
        let sun = |h: &Harness<'_, Studio>| h.state().ed.names.iter().position(|n| n == "sun").unwrap();
        choose(&mut h, "Start", "Trim Before");
        assert_eq!(h.state().ed.doc.shapes[sun(&h)].params.trim_before, Some(true));
        assert!(h.state().ed.undo.len() > undos);
        choose(&mut h, "Start", "Trim Before");
        assert_eq!(h.state().ed.doc.shapes[sun(&h)].params.trim_before, None);
        choose(&mut h, "Start", "Trim Before");
        choose(&mut h, "End", "Trim After");
        choose(&mut h, "End", "Stop");
        let p = &h.state().ed.doc.shapes[sun(&h)].params;
        assert_eq!(p.trim_before, Some(true));
        assert_eq!((p.trim, p.stop), (Some(true), Some(true)));
        // A run on to the next takes the cut after it off, and the other
        // way round.
        choose(&mut h, "End", "Run to Next");
        let p = &h.state().ed.doc.shapes[sun(&h)].params;
        assert_eq!((p.trim, p.join), (None, Some(zigzag::params::Join::Run)));
        // Reselecting a radio keeps the choice. Automatic only resets the
        // connection, leaving the independent stop and incoming trim alone.
        choose(&mut h, "End", "Run to Next");
        assert!(crate::dock::sewing_menu_has(&mut h, "End", "Run to Next"));
        assert!(crate::dock::sewing_menu_has(&mut h, "End", "Stop"));
        choose(&mut h, "End", "Automatic");
        let p = &h.state().ed.doc.shapes[sun(&h)].params;
        assert_eq!((p.trim, p.join, p.stop, p.trim_before), (None, None, Some(true), Some(true)));
        assert!(crate::dock::sewing_menu_has(&mut h, "End", "Automatic"));
        choose(&mut h, "End", "Trim After");
        let p = &h.state().ed.doc.shapes[sun(&h)].params;
        assert_eq!((p.trim, p.join), (Some(true), None));
        let blocks = h.state().ed.design.blocks.len();
        choose(&mut h, "End", "Stop");
        assert_eq!(h.state().ed.doc.shapes[sun(&h)].params.stop, None);
        assert!(h.state().ed.design.blocks.len() <= blocks);
        // Connect gaps: kept in the document, and used by the plan.
        h.state_mut().ed.doc.settings.connect_mm = 20.0;
        h.state_mut().replan();
        let svg = h.state().ed.doc.to_svg().unwrap();
        assert!(svg.contains("connect=20"), "{svg}");
        assert_eq!(
            zigzag::document::Document::from_svg(&svg, "x", None)
                .unwrap()
                .settings
                .connect_mm,
            20.0
        );
    }

    #[test]
    fn the_hoop_menu_has_the_standard_hoops_and_custom_takes_any_size() {
        use egui_kittest::kittest::Queryable;
        let mut h = studio(None);
        // A 150 mm square: too big for the 4×4 hoop a new design starts in.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="150mm" height="150mm" viewBox="0 0 150 150"><rect id="sq" width="150" height="150" fill="#203040"/></svg>"##;
        let mut doc = zigzag::document::Document::from_svg(svg, "sq", None).unwrap();
        doc.settings.hoop = (200.0, 200.0);
        h.state_mut().set_document(doc);
        h.run_steps(3);
        assert_eq!(h.state().hoop_label(), "8×8 in (200 × 200 mm)");
        assert!(!h.state().design_over_hoop());
        assert!(h.query_by_label("Hoop height").is_none(), "no size fields");
        // Choose the 4×4 from the menu: the design no longer fits.
        h.get_by_label("Hoop").click();
        h.run_steps(3);
        h.get_by_label("100 × 100 mm")
            .click();
        h.run_steps(4);
        assert_eq!(h.state().hoop_dims(), (100.0, 100.0));
        assert!(h.state().design_over_hoop());
        // Custom shows the width and height; the size stays until typed.
        h.get_by_label("Hoop").click();
        h.run_steps(3);
        h.get_by_label("Custom").click();
        h.run_steps(3);
        assert!(h.state().hoop_custom);
        assert_eq!(h.state().hoop_dims(), (100.0, 100.0));
        assert!(h.query_by_label("Hoop height").is_some());
        // A frame no list has: named by its size, saved, and read back.
        h.state_mut().ed.doc.settings.hoop = (160.0, 155.5);
        h.state_mut().replan();
        h.run_steps(3);
        assert_eq!(h.state().hoop_label(), "Custom · 160 × 155.5 mm");
        assert!(!h.state().design_over_hoop());
        let out = h.state().ed.doc.to_svg().unwrap();
        assert!(out.contains("hoop=160x155.5"), "{out}");
        let back = zigzag::document::Document::from_svg(&out, "sq", None).unwrap();
        h.state_mut().set_document(back);
        h.run_steps(3);
        assert!(!h.state().hoop_custom);
        assert!(
            h.query_by_label("Hoop height").is_some(),
            "a hoop that isn't a standard one shows its size"
        );
    }

    #[test]
    fn the_sewing_area_shows_when_asked_for_and_is_remembered() {
        let mut h = studio(Some("badge.svg"));
        let lines = |h: &Harness<'static, Studio>| h.output().shapes.len();
        h.run_steps(2);
        let without = lines(&h);
        assert!(!h.state().prefs.show_sewing_area);
        h.state_mut().run_action(crate::commands::Action::ToggleSewingArea);
        h.run_steps(2);
        assert!(h.state().prefs.show_sewing_area);
        assert_eq!(h.state().action_checked(crate::commands::Action::ToggleSewingArea), Some(true));
        assert!(lines(&h) > without + 10, "the edge, and the dashes inside it");
        h.state_mut().run_action(crate::commands::Action::ToggleSewingArea);
        h.run_steps(2);
        assert_eq!(lines(&h), without);
    }

    #[test]
    fn a_hidden_hoop_leaves_the_fabric_to_the_canvass_edges() {
        use crate::commands::Action;
        let mut h = studio(Some("mosaic.svg"));
        h.state_mut().ed.doc.settings.set_hoop(zigzag::hoop::Hoop::rect(20.0, 20.0), None);
        h.state_mut().replan();
        h.run_steps(3);
        assert!(h.state().design_over_hoop());
        let label = h.state().hoop_label_shown();
        let says = |h: &Harness<'static, Studio>| {
            h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
        };
        // (The fabric's own color, over the whole canvas.)
        let covered = |h: &Harness<'static, Studio>| {
            let canvas = h.state().ws.canvas_rect;
            let [r, g, b] = h.state().ed.doc.settings.cloth;
            h.output().shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(x) if x.rect == canvas && x.fill == egui::Color32::from_rgb(r, g, b))
            })
        };
        assert!(says(&h) && !covered(&h));
        assert_eq!(h.state().action_checked(Action::ToggleHoop), Some(true));
        h.state_mut().run_action(Action::ToggleSewingArea);
        h.state_mut().run_action(Action::ToggleHoop);
        h.run_steps(2);
        assert!(!says(&h) && covered(&h));
        assert_eq!(h.state().action_checked(Action::ToggleHoop), Some(false));
        // Its sewing area goes with it, and there's no hoop to zoom to. The
        // design's still checked against the hoop it has.
        assert_eq!(h.state().action_checked(Action::ToggleSewingArea), Some(false));
        assert!(!h.state().action_enabled(Action::ToggleSewingArea) && !h.state().action_enabled(Action::ZoomHoop));
        assert!(h.state().design_over_hoop());
        // Back, with the sewing area as it was left.
        h.state_mut().run_action(Action::ToggleHoop);
        h.run_steps(2);
        assert!(says(&h) && !covered(&h));
        assert_eq!(h.state().action_checked(Action::ToggleSewingArea), Some(true));
    }

    #[test]
    fn a_round_hoop_shows_its_edge_in_red_when_a_design_passes_it() {
        use zigzag::hoop::{Hoop, HoopShape};
        let mut h = studio(Some("mosaic.svg"));
        let size = h.state().design_bounds();
        let across = size.width().max(size.height()) / 10.0;
        // (The round edge: a line of many points, in the error color.)
        let red = |h: &Harness<'static, Studio>| {
            let error = crate::theme::pal(&h.ctx).error;
            h.output().shapes.iter().any(|s| match &s.shape {
                egui::Shape::Path(p) => p.points.len() > 40 && p.stroke.color == egui::epaint::ColorMode::Solid(error),
                _ => false,
            })
        };
        for (d, over) in [(across * 2.0, false), (across * 0.7, true)] {
            h.state_mut().ed.doc.settings.set_hoop(Hoop::new(d, d, HoopShape::Round), None);
            h.state_mut().replan();
            h.run_steps(3);
            assert!(!h.state().prefs.show_sewing_area);
            assert_eq!((h.state().design_over_hoop(), red(&h)), (over, over), "{d}");
        }
    }

    #[test]
    fn density_map_and_sewing_order_toggle_from_the_view_menu() {
        let mut h = studio(Some("badge.svg"));
        assert!(!h.state().ws.view_tools.density && !h.state().ws.view_tools.order_labels);
        h.state_mut()
            .run_action(crate::commands::Action::ToggleDensity);
        h.state_mut()
            .run_action(crate::commands::Action::ToggleOrder);
        h.run_steps(2);
        assert!(h.state().ws.view_tools.density && h.state().ws.view_tools.order_labels);
        assert!(h.state().ws.status.contains("a square millimetre"), "{}", h.state().ws.status);
        // The map is worked out once per plan.
        let a = std::rc::Rc::as_ptr(&h.state().density_map());
        h.run_steps(2);
        assert_eq!(a, std::rc::Rc::as_ptr(&h.state().density_map()));
        h.state_mut().replan();
        assert_ne!(a, std::rc::Rc::as_ptr(&h.state().density_map()));
        assert_eq!(
            h.state()
                .action_checked(crate::commands::Action::ToggleDensity),
            Some(true)
        );
    }

    #[test]
    fn decorative_fills_and_satin_styles_from_the_panel() {
        use egui_kittest::kittest::Queryable;
        let mut h = studio(Some("badge.svg"));
        let disc = h.state().ed.names.iter().position(|n| n == "disc").unwrap();
        let swoosh = h.state().ed.names.iter().position(|n| n == "swoosh").unwrap();
        h.state_mut().set_selection(&[disc]);
        h.run_steps(2);
        h.state_mut().plan_now();
        let tatami = h.state().ed.design.per_shape[disc];
        for (label, kind) in [
            ("Meander", Kind::Meander),
            ("Contour", Kind::Contour),
            ("Cross-stitch", Kind::Cross),
            ("Tartan", Kind::Tartan),
        ] {
            h.get_by_label(label).click();
            h.run_steps(3);
            // Slow plans may still be on the worker after these UI frames.
            h.state_mut().plan_now();
            assert_eq!(h.state().ed.doc.shapes[disc].params.kind, Some(kind));
            let n = h.state().ed.design.per_shape[disc];
            assert!(n > 0 && n != tatami, "{label}: {n}");
        }
        // Tartan: two threads from one object, shown in the Threads panel.
        let blocks = h.state().ed.design.blocks.len();
        assert!(
            h.state()
                .ed.design
                .block_shapes
                .iter()
                .filter(|b| b.contains(&disc))
                .count()
                >= 2,
            "{blocks}"
        );
        h.get_by_label("+ Stripe").click();
        h.run_steps(3);
        assert_eq!(
            h.state().ed.doc.shapes[disc]
                .params
                .sett
                .as_ref()
                .map(|s| s.len()),
            Some(3)
        );
        // The satin's stitch styles and a second thread.
        h.state_mut().set_selection(&[swoosh]);
        h.run_steps(2);
        h.state_mut().replan();
        let plain = h.state().ed.design.per_shape[swoosh];
        let open_styles = |h: &mut egui_kittest::Harness<'_, Studio>| {
            h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Stitch").click();
            h.run_steps(4);
        };
        open_styles(&mut h);
        assert!(h.query_by_label("Short stitches").is_none());
        h.get_by_label("Zig-zag").click();
        h.run_steps(2);
        h.state_mut().replan();
        assert!(h.state().ed.design.per_shape[swoosh] < plain);
        open_styles(&mut h);
        h.get_by_label("S-stitch").click();
        h.run_steps(2);
        h.state_mut().replan();
        assert!(h.state().ed.design.per_shape[swoosh] > plain);
        let before = h.state().ed.design.blocks.len();
        h.state_mut().ed.doc.shapes[swoosh].params.colors = Some(vec![[200, 0, 0], [0, 0, 200]]);
        h.state_mut().replan();
        assert_eq!(h.state().ed.design.blocks.len(), before + 1, "a second thread");
        // Everything round-trips through the SVG.
        let svg = h.state().ed.doc.to_svg().unwrap();
        let back = zigzag::document::Document::from_svg(&svg, "x", None).unwrap();
        assert_eq!(back.shapes[disc].params.kind, Some(Kind::Tartan));
        assert_eq!(
            back.shapes[disc].params.sett.as_ref().map(|s| s.len()),
            Some(3)
        );
        assert_eq!(
            back.shapes[swoosh].params.colors.as_ref().map(|c| c.len()),
            Some(2)
        );
        assert_eq!(
            back.shapes[swoosh].params.style,
            Some(zigzag::stitch::satin::SatinStyle::SStitch)
        );
    }

    #[test]
    fn grouping_colors_and_worksheet() {
        let mut h = studio(Some("badge.svg"));
        h.state_mut().group_colors();
        h.run_steps(3);
        assert!(h.state().ed.design.blocks.len() <= 4);
        let html = h.state().worksheet_html().unwrap();
        assert!(html.contains("<table>") && html.contains("disc"));
        h.state_mut().set_selection(&[0]);
        h.state_mut().move_selected_to(false);
        h.run_steps(3);
        assert_eq!(h.state().sel_index(), Some(h.state().ed.doc.shapes.len() - 1));
    }
}
