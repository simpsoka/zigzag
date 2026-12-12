//! Satin guides' toolbar and keyboard; pointer gestures live in Workspace.
use crate::app::{Studio, Tool};
use crate::commands::Action;
use crate::icons::Icon;
use crate::shortcuts::{Target, bindings, key_text};
use eframe::egui::{self, Key};
use zigzag::editor::tools::satin_guides::GuideAction;
use zigzag::i18n::tr;

impl Studio {
    pub(crate) fn activate_satin_editor(&mut self, slice: bool) {
        if self.ws.satin_guides.slice != slice {
            self.ws.satin_guides.selected.clear();
            self.ws.satin_guides.hover = None;
        }
        self.ws.satin_guides.slice = slice;
        self.ws.satin_guides.drag = None;
        self.set_tool(Tool::Angle);
    }

    pub(crate) fn satin_guide_bar(&self) -> Option<crate::tool_options::Bar> {
        use crate::tool_options::{Bar, Item};
        let i = self.ws.selected_satin_guides(&self.ed)?;
        let slice = self.ws.active_satin_guide_tool(&self.ed, i)?;
        let [directions, divisions] = self.ed.doc.shapes[i]
            .satin_guides
            .as_ref()
            .map_or([0, 0], |g| [g.angle_lines.len(), g.slice_lines.len()]);
        let mut items = vec![Item::Words {
            id: "satin-editor",
            options: vec![
                format!("{} ({directions})", tr("Stitch Direction")),
                format!("{} ({divisions})", tr("Virtual Divisions")),
            ],
            chosen: usize::from(slice),
        }];
        if !self
            .ws
            .satin_guides
            .selected_for(&self.ed.doc.shapes[i])
            .is_empty()
        {
            items.push(Item::Separator);
            for (id, icon, name) in [
                ("satin-swap", Icon::FlipH, tr("Reverse Direction")),
                ("satin-duplicate", Icon::Duplicate, tr("Duplicate")),
                ("satin-delete", Icon::Trash, tr("Delete")),
            ] {
                items.push(Item::Action {
                    id,
                    icon,
                    name: name.into(),
                    tip: None,
                });
            }
        }
        Some(Bar {
            id: "satin-guides",
            items,
        })
    }

    pub(crate) fn set_satin_guide_option(&mut self, change: &crate::tool_options::Change) -> bool {
        use crate::tool_options::Change;
        if self.ws.selected_satin_guides(&self.ed).is_none() || self.ws.tool != Tool::Angle {
            return false;
        }
        if let Change::Choose("satin-editor", kind) = change {
            self.activate_satin_editor(*kind == 1);
            return true;
        }
        let action = match change {
            Change::Press("satin-swap") => GuideAction::Swap,
            Change::Press("satin-duplicate") => GuideAction::Duplicate,
            Change::Press("satin-delete") => GuideAction::Delete,
            _ => return false,
        };
        if let Some(i) = self.ws.selected_satin_guides(&self.ed) {
            let targets = self.ws.satin_guides.selected_for(&self.ed.doc.shapes[i]);
            self.ws
                .change_satin_guides(&mut self.ed, i, &targets, action);
        }
        true
    }

    fn satin_guide_targets(&self, i: usize) -> Vec<(bool, u64)> {
        let editor = &self.ws.satin_guides;
        let mut targets = editor.selected_for(&self.ed.doc.shapes[i]);
        if targets.is_empty()
            && let Some(hit) = editor.hover
        {
            targets.push((editor.slice, hit.id()));
        }
        targets
    }

    pub fn satin_guide_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.ws.tool != Tool::Angle
            || self.ws.selected_satin_guides(&self.ed).is_none()
            || ctx.egui_wants_keyboard_input()
        {
            return false;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if self.ws.satin_guides.drag.take().is_none() {
                self.set_tool(Tool::Select);
            }
            return true;
        }
        false
    }

    /// The regular command dispatcher resolves the user's assigned keys,
    /// including disabled bindings and aliases for unchanged defaults.
    pub(crate) fn run_satin_guide_action(&mut self, action: Action) -> bool {
        let guide_action = match action {
            Action::ReversePath => GuideAction::Swap,
            Action::Duplicate => GuideAction::Duplicate,
            Action::Delete => GuideAction::Delete,
            _ => return false,
        };
        let Some(i) = self.ws.selected_satin_guides(&self.ed) else {
            return false;
        };
        if self.ws.active_satin_guide_tool(&self.ed, i).is_none() {
            return false;
        }
        let targets = self.satin_guide_targets(i);
        if targets.is_empty() {
            // Delete in the guide editor must never delete the satin shape.
            return action == Action::Delete;
        }
        self.ws
            .change_satin_guides(&mut self.ed, i, &targets, guide_action);
        true
    }

    pub(crate) fn satin_guide_context_menu(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::flyout::{RowIcon, menu_row};
        if self.ws.tool != Tool::Angle {
            return false;
        }
        let Some(i) = self.ws.selected_satin_guides(&self.ed) else {
            return false;
        };
        let targets = self.satin_guide_targets(i);
        if targets.is_empty() {
            return false;
        }
        let shortcuts = bindings();
        for (action, command, icon, label) in [
            (
                GuideAction::Swap,
                Action::ReversePath,
                Icon::FlipH,
                tr("Reverse Direction"),
            ),
            (
                GuideAction::Duplicate,
                Action::Duplicate,
                Icon::Duplicate,
                tr("Duplicate"),
            ),
            (
                GuideAction::Delete,
                Action::Delete,
                Icon::Trash,
                tr("Delete"),
            ),
        ] {
            let shortcut = shortcuts
                .iter()
                .find(|binding| binding.target == Target::Action(command))
                .and_then(|binding| binding.effective(&self.prefs.shortcuts))
                .map(|sc| key_text(ui.ctx(), sc))
                .unwrap_or_default();
            if menu_row(ui, RowIcon::Icon(icon), label, &shortcut, false, true).clicked() {
                self.ws
                    .change_satin_guides(&mut self.ed, i, &targets, action);
                ui.close();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    use zigzag::geom::P;
    use zigzag::params::Kind;

    fn studio() -> Harness<'static, Studio> {
        studio_at(0.25)
    }

    fn studio_at(dt: f32) -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_step_dt(dt)
            .with_size(egui::vec2(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        let s = h.state_mut();
        let result=s.run_tool("add_svg",&json!({"svg":r##"<svg xmlns="http://www.w3.org/2000/svg" width="4mm" height="10mm" viewBox="0 0 40 100"><path id="band" fill="#123456" d="M0 0H40V100H0Z"/></svg>"##,"replace":true}));
        assert!(!result.is_error, "{result:?}");
        s.select_index(Some(0));
        s.structural(|d| d.prepare_satin_path(0)).unwrap();
        s.ws.tool = Tool::Angle;
        s.ed.undo.clear();
        h.run_steps(3);
        h
    }
    fn choose_editor(h: &mut Harness<'_, Studio>, slice: bool) {
        let wanted = if slice {
            "Virtual Divisions ("
        } else {
            "Stitch Direction ("
        };
        h.get_by_label_contains(wanted).click();
        h.run_steps(2);
    }

    fn drag(h: &mut Harness<'_, Studio>, a: P, b: P) {
        let rect = h.state().ws.canvas_rect;
        let a = h.state().ws.view.to_screen(rect, a);
        let b = h.state().ws.view.to_screen(rect, b);
        h.hover_at(a);
        h.run_steps(1);
        h.drag_at(a);
        h.run_steps(1);
        h.hover_at(a.lerp(b, 0.5));
        h.run_steps(1);
        h.hover_at(b);
        h.run_steps(1);
        h.drop_at(b);
        h.run_steps(3);
    }
    #[test]
    fn satin_guides_canvas_direction_edits_and_history() {
        let mut h = studio();
        assert!(h.state().ed.design.stitch_count() > 0);
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        assert_eq!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .len(),
            1
        );
        assert!(h.state().ed.design.stitch_count() > 0);
        assert_eq!(h.state().ed.undo.len(), 1);
        drag(&mut h, P::new(-20.0, 0.0), P::new(-20.0, -20.0));
        assert_eq!(h.state().ed.undo.len(), 2);
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert!((g.line(&g.angle_lines[0]).unwrap()[0].y + 20.0).abs() < 0.01);
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert!(g.line(&g.angle_lines[0]).unwrap()[0].y.abs() < 0.01);
        h.state_mut().apply_history(crate::app::History::Redo);
        h.run_steps(3);
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert!(g.line(&g.angle_lines[0]).unwrap()[0].y < -19.0);
        h.key_press(Key::Delete);
        h.run_steps(3);
        assert_eq!(h.state().ed.doc.shapes.len(), 1);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
    }
    #[test]
    fn satin_guides_canvas_virtual_regions_preserve_authorial_outline() {
        let mut h = studio();
        let path = h.state().ed.doc.edit_path(0).unwrap();
        choose_editor(&mut h, true);
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        assert_eq!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .slice_lines
                .len(),
            1
        );
        choose_editor(&mut h, false);
        drag(&mut h, P::new(-20.0, -25.0), P::new(20.0, -25.0));
        assert!(h.state().ed.design.stitch_count() > 0);
        assert!(
            h.state()
                .ed
                .design
                .notes
                .iter()
                .any(|(_, note)| { note.starts_with(zigzag::checks::SAID_SATIN_GUIDES) })
        );
        drag(&mut h, P::new(-20.0, 25.0), P::new(20.0, 25.0));
        assert!(h.state().ed.design.stitch_count() > 0);
        assert_eq!(h.state().ed.doc.shapes.len(), 1);
        assert_eq!(path, h.state().ed.doc.edit_path(0).unwrap());
        choose_editor(&mut h, true);
        drag(&mut h, P::new(-20.0, 0.0), P::new(-20.0, 10.0));
        assert_eq!(path, h.state().ed.doc.edit_path(0).unwrap());
        assert!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .rails()
                .is_ok()
        );
    }
    #[test]
    fn satin_guides_escape_discards_the_drag() {
        let mut h = studio();
        let rect = h.state().ws.canvas_rect;
        let a = h.state().ws.view.to_screen(rect, P::new(-20.0, 0.0));
        let b = h.state().ws.view.to_screen(rect, P::new(20.0, 0.0));
        h.hover_at(a);
        h.run_steps(1);
        h.drag_at(a);
        h.run_steps(1);
        h.hover_at(b);
        h.run_steps(1);
        assert!(h.state().ws.satin_guides.drag.is_some());
        h.key_press(Key::Escape);
        h.run_steps(1);
        h.drop_at(b);
        h.run_steps(2);
        assert!(h.state().ws.satin_guides.drag.is_none());
        assert!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .is_empty()
        );
        assert!(h.state().ed.undo.is_empty());
        assert!(h.state().ed.design.stitch_count() > 0);
    }

    #[test]
    fn satin_guides_pen_creates_satin_ready_for_directions() {
        let mut h = studio();
        let s = h.state_mut();
        s.ws.view_tools.pen_mode = crate::view_tools::PenMode::Satin;
        s.ws.view_tools.pen = [
            P::new(60.0, 0.0),
            P::new(100.0, 0.0),
            P::new(100.0, 80.0),
            P::new(60.0, 80.0),
        ]
        .into_iter()
        .map(zigzag::bezier::Anchor::corner)
        .collect();
        s.ws.tool = Tool::Pen;
        s.finish_pen(false);
        let i = s.sel_index().unwrap();
        assert!(s.ed.doc.shapes[i].satin_guides.is_none());
        assert_eq!(s.ed.doc.shapes[i].params.kind, Some(Kind::Satin));
        assert_eq!(s.ws.tool, Tool::Angle);
        s.plan_now();
        assert!(s.ed.design.per_shape[i] > 0);
    }
    #[test]
    fn satin_guides_capture_near_both_sides_of_the_outline() {
        for (scale, inset, slice) in [
            (8.0, -18.0, false),
            (16.0, 8.0, false),
            (32.0, -18.0, false),
            (8.0, -18.0, true),
            (16.0, 8.0, true),
        ] {
            let mut h = studio();
            choose_editor(&mut h, slice);
            h.state_mut().ws.view.scale = scale;
            h.run_steps(2);
            let rect = h.state().ws.canvas_rect;
            let a = h.state().ws.view.to_screen(rect, P::new(-20.0, 0.0)) + egui::vec2(inset, 0.0);
            let b = h.state().ws.view.to_screen(rect, P::new(20.0, 0.0)) + egui::vec2(-inset, 0.0);
            h.hover_at(a);
            h.run_steps(1);
            h.drag_at(a);
            h.run_steps(1);
            h.hover_at(b);
            h.run_steps(1);
            h.drop_at(b);
            h.run_steps(3);
            let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
            let own = if slice {
                &g.slice_lines
            } else {
                &g.angle_lines
            };
            assert_eq!(own.len(), 1, "scale {scale}, inset {inset}");
            let [a, b] = g.line(&own[0]).unwrap();
            let expected = if slice {
                0.0
            } else {
                f64::from(inset) * 10.0 / f64::from(scale)
            };
            assert!((a.x + 20.0 - expected).abs() < 0.01 && (b.x - 20.0 + expected).abs() < 0.01);
            assert!(h.state().ed.design.stitch_count() > 0);
            assert_eq!(h.state().ed.undo.len(), 1);
        }
    }

    #[test]
    fn satin_guides_reverse_drawing_gesture_keeps_direction_correspondence() {
        let mut h = studio();
        h.state_mut().ws.view.scale = 20.0;
        h.run_steps(1);
        drag(&mut h, P::new(-20.0, -25.0), P::new(20.0, -25.0));
        drag(&mut h, P::new(20.0, 25.0), P::new(-20.0, 25.0));
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert_eq!(g.angle_lines.len(), 2);
        assert!(g.rails().is_ok());
        assert!(g.angle_lines.iter().all(|l| g.line(l).unwrap()[0].x < 0.0));
        assert!(h.state().ed.design.stitch_count() > 0);
    }

    #[test]
    fn satin_guides_drag_near_the_line_moves_it_without_adding_another() {
        for scale in [5.0, 20.0, 100.0] {
            let mut h = studio();
            h.state_mut().ws.view.scale = scale;
            h.run_steps(1);
            drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
            // Five screen points off the body, not on the mathematical line.
            let x = if scale == 100.0 { 14.0 } else { 0.0 };
            drag(
                &mut h,
                P::new(x, 50.0 / scale as f64),
                P::new(x, 50.0 / scale as f64 + 10.0),
            );
            let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
            assert_eq!(g.angle_lines.len(), 1);
            let [a, b] = g.line(&g.angle_lines[0]).unwrap();
            assert!((a.y - 10.0).abs() < 0.01 && (b.y - 10.0).abs() < 0.01);
            assert_eq!(h.state().ed.undo.len(), 2);
            assert!(h.state().ed.design.stitch_count() > 0);
        }
    }

    #[test]
    fn satin_guides_visibility_follows_the_active_editor() {
        let mut h = studio();
        {
            let s = h.state_mut();
            let mut g = s.ed.doc.shapes[0].satin_guides.clone().unwrap();
            for (slice, y) in [(true, 0.0), (false, -25.0), (false, 25.0)] {
                g.add(
                    slice,
                    [
                        g.nearest(P::new(-20.0, y)).unwrap().0,
                        g.nearest(P::new(20.0, y)).unwrap().0,
                    ],
                );
            }
            s.structural(|d| d.set_satin_guides(0, g)).unwrap();
            s.plan_now();
            s.set_tool(Tool::Select);
        }
        h.run_steps(3);
        for slice in [false, true] {
            assert_eq!(
                h.state().ws.satin_guides_visible(&h.state().ed, 0, slice),
                !slice
            );
        }
        for slice in [false, true] {
            h.state_mut().ws.satin_guides.slice = slice;
            h.state_mut().set_tool(Tool::Angle);
            h.run_steps(2);
            assert!(h.state().ws.satin_guides_visible(&h.state().ed, 0, slice));
            assert!(!h.state().ws.satin_guides_visible(&h.state().ed, 0, !slice));
        }
        let s = h.state_mut();
        let mut g = s.ed.doc.shapes[0].satin_guides.clone().unwrap();
        g.angle_lines.clear();
        s.structural(|d| d.set_satin_guides(0, g)).unwrap();
        s.set_tool(Tool::Select);
        s.plan_now();
        assert!(!s.ws.satin_guides_visible(&s.ed, 0, true));
    }

    #[test]
    fn satin_guides_arrows_stay_visible_during_density_replanning_outside_angle() {
        let mut h = studio();
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        let s = h.state_mut();
        s.set_tool(Tool::Select);
        let draw = |s: &Studio| {
            let mut overlay = zigzag::editor::overlay::Overlay::default();
            s.ws.draw_satin_guides(&s.ed, &mut overlay, s.ws.canvas_rect, egui::Color32::WHITE);
            assert!(s.ws.satin_guides_visible(&s.ed, 0, false));
            assert!(!s.ws.satin_guides_visible(&s.ed, 0, true));
            overlay
        };
        let before = draw(s);
        assert!(before.marks.iter().any(|mark| matches!(
            mark,
            zigzag::editor::overlay::Mark::Shape(egui::Shape::Path(arrow)) if arrow.closed
        )));
        s.ed.doc.shapes[0].params.spacing = Some(0.65);
        s.ed.dirty = true;
        assert_eq!(draw(s), before);
        s.ed.dirty = false;
        s.ed.planner.pending = true;
        assert_eq!(draw(s), before);
        s.ed.planner.pending = false;
        s.ed.design.per_shape.clear();
        assert_eq!(draw(s), before);
        s.plan_now();
        assert_eq!(draw(s), before);
        s.select_index(None);
        assert!(!s.ws.satin_guides_visible(&s.ed, 0, false));
    }

    #[test]
    fn satin_guides_direction_tool_enables_guiding_on_ordinary_satin() {
        let mut h = studio();
        h.state_mut()
            .structural(|d| d.set_satin_guides(0, d.satin_guide_outline(0)?))
            .unwrap();
        h.state_mut().set_tool(Tool::Select);
        h.run_steps(3);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
        assert!(h.query_by_label("Satin Path").is_none());
        h.key_press(Key::G);
        h.run_steps(3);
        assert_eq!(h.state().ws.tool, Tool::Angle);
        h.get_by_label("Stitch Direction (0)");
        h.get_by_label("Virtual Divisions (0)");
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        drag(&mut h, P::new(-28.0, 0.0), P::new(29.0, 0.0));
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert!(g.rails().is_ok(), "{:?}", g.rails());
        assert!((g.line(&g.angle_lines[0]).unwrap()[0].x + 28.0).abs() < 0.01);
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
    }

    #[test]
    fn satin_guides_mode_controls_are_only_in_angle_at_both_window_sizes() {
        let mut h = studio();
        h.state_mut().set_document(
            zigzag::document::Document::from_svg(
                include_str!("../../examples/satin-path-letters.svg"),
                "letters",
                None,
            )
            .unwrap(),
        );
        h.state_mut().select_index(Some(2));
        for width in [980.0, 1400.0] {
            h.set_size(egui::vec2(width, 1000.0));
            h.state_mut().set_tool(Tool::Select);
            h.run_steps(4);
            // The tool strip may show the Angle tool's name. Mode buttons
            // and counts appear only once that tool is open.
            assert!(h.query_by_label("Virtual Divisions").is_none());
            assert!(h.query_by_label_contains("Stitch Direction (").is_none());
            assert!(h.query_by_label_contains("Virtual Divisions (").is_none());
            h.key_press(Key::G);
            h.run_steps(4);
            let canvas = h.state().ws.canvas_rect;
            for label in ["Stitch Direction (", "Virtual Divisions (1)"] {
                let control = h.get_by_label_contains(label).rect();
                assert!(
                    canvas.contains_rect(control),
                    "{control:?} outside {canvas:?}"
                );
            }
        }
    }

    #[test]
    fn satin_guides_double_click_opens_canvas_direction_editing() {
        let mut h = studio_at(1.0 / 60.0);
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        h.state_mut().set_tool(Tool::Select);
        h.run_steps(2);
        let at = h
            .state()
            .ws
            .view
            .to_screen(h.state().ws.canvas_rect, P::new(0.0, 0.0));
        h.hover_at(at);
        for _ in 0..2 {
            h.drag_at(at);
            h.run_steps(1);
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(1);
        }
        assert_eq!(h.state().ws.tool, Tool::Angle);
        assert!(!h.state().ws.satin_guides.slice);
        assert!(h.state().ws.view_tools.stitch_edit.is_none());
        drag(&mut h, P::new(-20.0, 0.0), P::new(-20.0, -15.0));
        let g = h.state().ed.doc.shapes[0].satin_guides.as_ref().unwrap();
        assert_eq!(g.angle_lines.len(), 1);
        assert!((g.line(&g.angle_lines[0]).unwrap()[0].y + 15.0).abs() < 0.01);
        assert!(h.state().ed.design.stitch_count() > 0);
    }

    #[test]
    fn satin_guides_tools_are_accessible_from_the_canvas_bars() {
        use crate::tool_options::Change;
        let mut h = studio();
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        h.state_mut().set_tool(Tool::Select);
        h.run_steps(2);
        h.key_press(Key::G);
        h.run_steps(3);
        assert_eq!(h.state().ws.tool, Tool::Angle);
        h.get_by_label("Stitch Direction (1)");
        h.get_by_label("Virtual Divisions (0)");
        choose_editor(&mut h, true);
        assert!(h.state().ws.satin_guides.slice);
        assert_eq!(h.state().tool_bar().unwrap().id, "satin-guides");
        choose_editor(&mut h, false);
        assert!(!h.state().ws.satin_guides.slice);
        // A body click selects the existing direction, without creating one.
        let at = h
            .state()
            .ws
            .view
            .to_screen(h.state().ws.canvas_rect, P::new(0.0, 0.0));
        h.hover_at(at);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
        let direction = |s: &Studio| {
            s.ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines[0]
                .beads
        };
        let before = direction(h.state());
        h.state_mut().set_tool_option(&Change::Press("satin-swap"));
        h.run_steps(2);
        assert_eq!(direction(h.state()), [before[1], before[0]]);
        h.state_mut()
            .set_tool_option(&Change::Press("satin-duplicate"));
        h.run_steps(2);
        h.get_by_label("Stitch Direction (2)");
        h.key_press(Key::Backspace);
        h.run_steps(2);
        h.get_by_label("Stitch Direction (1)");
        h.hover_at(at);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
        h.state_mut()
            .set_tool_option(&Change::Press("satin-delete"));
        h.run_steps(2);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
        h.get_by_label("Stitch Direction (0)");
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state().ws.tool, Tool::Select);
        assert!(h.query_by_label_contains("Stitch Direction (").is_none());
    }

    #[test]
    fn satin_guides_shift_click_and_shortcuts_apply_only_to_the_active_mode() {
        let mut h = studio();
        let ids = {
            let s = h.state_mut();
            let mut g = s.ed.doc.shapes[0].satin_guides.clone().unwrap();
            let ids =
                [(false, -34.0), (true, -12.0), (true, 12.0), (false, 34.0)].map(|(slice, y)| {
                    let a = g.nearest(P::new(-20.0, y)).unwrap().0;
                    let b = g.nearest(P::new(20.0, y)).unwrap().0;
                    (slice, g.add(slice, [a, b]))
                });
            s.structural(|d| d.set_satin_guides(0, g)).unwrap();
            ids
        };
        h.run_steps(3);
        let click = |h: &mut Harness<'_, Studio>, y, modifiers| {
            let s = h.state();
            let at = s.ws.view.to_screen(s.ws.canvas_rect, P::new(0.0, y));
            h.hover_at(at);
            h.event(egui::Event::ModifiersChanged(modifiers));
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                });
                h.run_steps(1);
            }
            h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            h.run_steps(2);
        };
        let selection = |s: &Studio| s.ws.satin_guides.selected_for(&s.ed.doc.shapes[0]);
        click(&mut h, -34.0, egui::Modifiers::NONE);
        click(&mut h, -12.0, egui::Modifiers::SHIFT);
        assert_eq!(selection(h.state()), [ids[0]]);
        click(&mut h, 34.0, egui::Modifiers::SHIFT);
        assert_eq!(selection(h.state()), [ids[0], ids[3]]);
        click(&mut h, -34.0, egui::Modifiers::SHIFT);
        assert_eq!(selection(h.state()), [ids[3]]);

        choose_editor(&mut h, true);
        assert!(selection(h.state()).is_empty());
        click(&mut h, -34.0, egui::Modifiers::SHIFT);
        assert!(selection(h.state()).is_empty());
        click(&mut h, -12.0, egui::Modifiers::NONE);
        click(&mut h, 12.0, egui::Modifiers::SHIFT);
        assert_eq!(selection(h.state()), ids[1..3]);

        let shortcuts = &mut h.state_mut().prefs.shortcuts;
        shortcuts.insert(Target::Action(Action::Delete).id(), "Alt+Shift+K".into());
        shortcuts.insert(Target::Action(Action::Duplicate).id(), "Alt+Shift+J".into());
        shortcuts.insert(
            Target::Action(Action::ReversePath).id(),
            "Alt+Shift+U".into(),
        );
        let mods = egui::Modifiers::ALT | egui::Modifiers::SHIFT;
        let first_division = |s: &Studio| {
            s.ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .slice_lines[0]
                .beads
        };
        let before = first_division(h.state());
        let undo = h.state().ed.undo.len();
        h.key_press_modifiers(mods, Key::U);
        h.run_steps(3);
        assert_eq!(first_division(h.state()), [before[1], before[0]]);
        assert_eq!(h.state().ed.undo.len(), undo + 1);

        h.key_press_modifiers(mods, Key::J);
        h.run_steps(3);
        h.get_by_label("Stitch Direction (2)");
        h.get_by_label("Virtual Divisions (4)");
        let duplicates = selection(h.state());
        assert_eq!(duplicates.len(), 2);
        assert!(duplicates.iter().all(|id| id.0 && !ids.contains(id)));
        assert_eq!(h.state().ed.undo.len(), undo + 2);

        for key in [Key::Backspace, Key::Delete] {
            h.key_press(key);
            h.run_steps(2);
        }
        assert_eq!(selection(h.state()), duplicates);
        assert_eq!(h.state().ed.undo.len(), undo + 2);
        h.key_press_modifiers(mods, Key::K);
        h.run_steps(3);
        h.get_by_label("Stitch Direction (2)");
        h.get_by_label("Virtual Divisions (2)");
        assert_eq!(h.state().ed.doc.shapes.len(), 1);
        assert!(selection(h.state()).is_empty());
        assert_eq!(h.state().ed.undo.len(), undo + 3);
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        h.get_by_label("Virtual Divisions (4)");
    }

    #[test]
    fn satin_guides_live_corner_preview_cancel_and_undo_keep_bindings() {
        let mut h = studio();
        h.state_mut().set_document(
            zigzag::document::Document::from_svg(
                include_str!("../../examples/satin-path-letters.svg"),
                "letters",
                None,
            )
            .unwrap(),
        );
        h.state_mut().select_index(Some(2));
        h.run_steps(3);
        h.state_mut().set_tool(Tool::Select);
        let original = h.state().ed.doc.shapes[2].satin_guides.clone().unwrap();
        let path = h.state_mut().editable_path().unwrap();
        let corner = zigzag::bezier::path_corners(&path)[0].clone();
        let s = h.state_mut();
        s.begin_corner_drag(path.clone(), corner.at_ref, corner.at);
        s.update_point_drag(
            corner.at + (corner.u + corner.v).norm() * 5.0,
            zigzag::editor::tools::layout::DragMods {
                shift: false,
                alt: false,
                snap: false,
                tol: 0.0,
            },
        );
        assert!(!s.ed.doc.shapes[2].satin_guides.as_ref().unwrap().invalid);
        s.ws.cancel_point_drag(&mut s.ed);
        assert_eq!(s.ed.doc.shapes[2].satin_guides.as_ref().unwrap(), &original);
        s.begin_corner_drag(path, corner.at_ref, corner.at);
        s.update_point_drag(
            corner.at + (corner.u + corner.v).norm() * 5.0,
            zigzag::editor::tools::layout::DragMods {
                shift: false,
                alt: false,
                snap: false,
                tol: 0.0,
            },
        );
        s.end_point_drag();
        assert!(s.ed.design.stitch_count() > 0);
        s.apply_history(crate::app::History::Undo);
        assert_eq!(s.ed.doc.shapes[2].satin_guides.as_ref().unwrap(), &original);
    }

    #[test]
    fn satin_guides_switching_stitches_off_preserves_the_path() {
        let mut h = studio();
        drag(&mut h, P::new(-20.0, 0.0), P::new(20.0, 0.0));
        h.state_mut().set_kind_selected(Kind::Skip);
        h.run_steps(3);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_some());
        assert_eq!(h.state().ed.design.stitch_count(), 0);
        h.state_mut().set_kind_selected(Kind::Satin);
        h.run_steps(3);
        assert_eq!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .len(),
            1
        );
        assert!(h.state().ed.design.stitch_count() > 0);
    }

    #[test]
    fn satin_guides_letter_r_and_canvas_delete_from_hover_and_menu() {
        let mut h = studio();
        h.state_mut().set_document(
            zigzag::document::Document::from_svg(
                include_str!("../../examples/satin-path-letters.svg"),
                "letters",
                None,
            )
            .unwrap(),
        );
        h.run_steps(3);
        h.state_mut().hurry_plan();
        assert_eq!(h.state().ed.doc.shapes.len(), 5);
        for i in 0..5 {
            assert!(
                h.state().ed.doc.shapes[i]
                    .satin_guides
                    .as_ref()
                    .unwrap()
                    .rails()
                    .is_ok(),
                "letter {i} rails should be valid"
            );
        }
        // Select letter R (index 4), enter Angle tool, hover a direction and delete with Delete key.
        h.state_mut().select_index(Some(4));
        h.state_mut().activate_satin_editor(false);
        h.run_steps(2);
        let before = h.state().ed.doc.shapes[4]
            .satin_guides
            .as_ref()
            .unwrap()
            .angle_lines
            .len();
        let line_mid = {
            let g = h.state().ed.doc.shapes[4].satin_guides.as_ref().unwrap();
            let [a, b] = g.line(&g.angle_lines[1]).unwrap();
            a.lerp(b, 0.5)
        };
        let rect = h.state().ws.canvas_rect;
        let screen_mid = h.state().ws.view.to_screen(rect, line_mid);
        h.hover_at(screen_mid);
        h.run_steps(2);
        let mut overlay = zigzag::editor::overlay::Overlay::default();
        h.state()
            .ws
            .draw_satin_guides(&h.state().ed, &mut overlay, rect, egui::Color32::WHITE);
        let labels: Vec<_> = overlay
            .marks
            .iter()
            .filter_map(|mark| match mark {
                zigzag::editor::overlay::Mark::Label { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Start") && labels.contains(&"End"));
        h.key_press(Key::Delete);
        h.run_steps(2);
        assert_eq!(
            h.state().ed.doc.shapes[4]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .len(),
            before - 1
        );
    }
}
