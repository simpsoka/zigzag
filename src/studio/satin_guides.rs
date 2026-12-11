//! Satin Path's panel and keyboard; pointer gestures live in Workspace.
use crate::app::{Studio, Tool};
use crate::icons::Icon;
use eframe::egui::{self, Key};
use zigzag::editor::tools::satin_guides::GuideAction;
use zigzag::i18n::tr;

/// Full-width guide control for the Stitch inspector. Its shape and colors
/// follow the existing stitch tiles; the whole row is a pointer target.
pub(crate) fn guide_control(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    count: usize,
    active: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let p = crate::theme::pal_ui(ui);
    let painter = ui.painter();
    let (background, border) = if active {
        (
            p.accent.gamma_multiply(if p.dark { 0.28 } else { 0.14 }),
            egui::Stroke::new(1.2, p.accent),
        )
    } else if response.hovered() {
        (p.hover, egui::Stroke::new(1.0, p.control_border))
    } else {
        (
            egui::Color32::TRANSPARENT,
            egui::Stroke::new(1.0, p.separator),
        )
    };
    painter.rect_filled(rect, 6.0, background);
    painter.rect_stroke(rect, 6.0, border, egui::StrokeKind::Inside);
    let ink = if active { p.accent } else { p.text };
    crate::icons::paint(
        painter,
        egui::Rect::from_center_size(
            rect.left_center() + egui::vec2(17.0, 0.0),
            egui::vec2(17.0, 17.0),
        ),
        icon,
        ink,
    );
    let text_rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(33.0, 0.0),
        rect.max - egui::vec2(30.0, 0.0),
    );
    if text_rect.is_positive() {
        painter.with_clip_rect(text_rect).text(
            text_rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            ink,
        );
    }
    painter.text(
        rect.right_center() - egui::vec2(10.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        egui::FontId::proportional(11.0),
        if active { p.accent } else { p.secondary },
    );
    response
}

pub(crate) fn satin_path_warning_message(
    doc: &zigzag::document::Document,
    design: &zigzag::design::Design,
    sel_index: Option<usize>,
    typing_uid: Option<usize>,
) -> Option<&'static str> {
    let i = sel_index?;
    let s = doc.shapes.get(i)?;
    if typing_uid == Some(s.uid) {
        return None;
    }
    if s.params.kind.unwrap_or(zigzag::params::Kind::Fill) != zigzag::params::Kind::Satin {
        return None;
    }
    let g = s.satin_guides.as_ref()?;
    let has_stitches = s.stitches.as_ref().is_some_and(|st| st.count() > 0)
        || design.per_shape.get(i).copied().unwrap_or(0) > 0;
    if has_stitches {
        return None;
    }
    if g.invalid {
        return Some(tr("Fix or reset satin guides to generate stitches."));
    }
    match g.rails() {
        // A valid column can still contribute no points when it is covered
        // by later objects or filtered by the plan settings. Do not blame
        // the authored directions for that result.
        Ok(_) => None,
        Err(err) => {
            if err.starts_with("Division ")
                || err.starts_with("Divisions ")
                || err.contains("virtual division across the hole")
                || err.contains("virtual division")
            {
                Some(tr("Reposition divisions so regions stay valid."))
            } else if g.angle_lines.is_empty() || err.contains("add a stitch direction") {
                Some(tr("Add a direction to generate stitches."))
            } else if err.starts_with("Direction ") || err.starts_with("Region ") {
                Some(tr("Adjust directions across each region."))
            } else {
                Some(tr("Fix directions or divisions to generate stitches."))
            }
        }
    }
}

impl Studio {
    pub(crate) fn activate_satin_editor(&mut self, slice: bool) {
        if self.ws.satin_guides.slice != slice {
            self.ws.satin_guides.selected = None;
        }
        self.ws.satin_guides.slice = slice;
        self.ws.satin_guides.drag = None;
        self.set_tool(Tool::Angle);
    }

    pub(crate) fn satin_guide_bar(&self) -> Option<crate::tool_options::Bar> {
        use crate::tool_options::{Bar, Item};
        let i = self.ws.selected_satin_guides(&self.ed)?;
        if self.ws.tool != Tool::Angle {
            return None;
        }
        let mut items = vec![Item::Words {
            id: "satin-editor",
            options: vec![
                tr("Stitch Direction").into(),
                tr("Virtual Divisions").into(),
            ],
            chosen: usize::from(self.ws.satin_guides.slice),
        }];
        if self
            .ws
            .satin_guides
            .selected
            .is_some_and(|(uid, slice, id)| {
                let shape = &self.ed.doc.shapes[i];
                uid == shape.uid
                    && slice == self.ws.satin_guides.slice
                    && shape.satin_guides.as_ref().is_some_and(|g| {
                        let lines = if slice {
                            &g.slice_lines
                        } else {
                            &g.angle_lines
                        };
                        lines.iter().any(|l| l.id == id)
                    })
            })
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
        if let (Some(i), Some((uid, slice, id))) = (
            self.ws.selected_satin_guides(&self.ed),
            self.ws.satin_guides.selected,
        ) {
            if self.ed.doc.shapes[i].uid == uid {
                self.ws
                    .change_satin_guide(&mut self.ed, i, slice, id, action);
            }
        }
        true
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
        if ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, Key::Delete)
                || i.consume_key(egui::Modifiers::NONE, Key::Backspace)
        }) {
            if let Some(i) = self.ws.selected_satin_guides(&self.ed) {
                let target = self
                    .ws
                    .satin_guides
                    .selected
                    .filter(|(uid, _, _)| self.ed.doc.shapes[i].uid == *uid)
                    .map(|(_, slice, id)| (slice, id))
                    .or_else(|| {
                        self.ws
                            .satin_guides
                            .hover
                            .map(|h| (self.ws.satin_guides.slice, h.id()))
                    });
                if let Some((slice, id)) = target {
                    self.ws
                        .change_satin_guide(&mut self.ed, i, slice, id, GuideAction::Delete);
                }
            }
            return true;
        }
        false
    }

    pub(crate) fn satin_guide_context_menu(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::flyout::{RowIcon, menu_row};
        if self.ws.tool != Tool::Angle {
            return false;
        }
        let Some(i) = self.ws.selected_satin_guides(&self.ed) else {
            return false;
        };
        let target = self
            .ws
            .satin_guides
            .selected
            .filter(|(uid, _, _)| self.ed.doc.shapes[i].uid == *uid)
            .map(|(_, slice, id)| (slice, id))
            .or_else(|| {
                self.ws
                    .satin_guides
                    .hover
                    .map(|h| (self.ws.satin_guides.slice, h.id()))
            });
        let Some((slice, id)) = target else {
            return false;
        };
        let del = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::NONE,
            Key::Delete,
        ));
        for (action, icon, label, shortcut) in [
            (GuideAction::Swap, Icon::FlipH, tr("Reverse Direction"), ""),
            (GuideAction::Duplicate, Icon::Duplicate, tr("Duplicate"), ""),
            (GuideAction::Delete, Icon::Trash, tr("Delete"), del.as_str()),
        ] {
            if menu_row(ui, RowIcon::Icon(icon), label, shortcut, false, true).clicked() {
                self.ws
                    .change_satin_guide(&mut self.ed, i, slice, id, action);
                ui.close();
            }
        }
        true
    }
    pub(crate) fn draw_satin_path_warning(
        &self,
        painter: &egui::Painter,
        canvas: egui::Rect,
        typing_uid: Option<usize>,
    ) {
        let Some(i) = self.ed.sel_index() else { return };
        let Some(shape) = self.ed.doc.shapes.get(i) else {
            return;
        };
        let waiting = self.ed.planner.pending || self.ed.planner.is_held();
        let key = (
            self.ed.doc.rev(),
            self.ed.doc.plan_rev(),
            if waiting {
                0
            } else {
                self.ed.design.per_shape.get(i).copied().unwrap_or(0)
            },
            shape.stitches.as_ref().map_or(0, |s| s.count()),
            typing_uid,
            waiting,
        );
        let id = egui::Id::unique("satin-path-warning")
            .with(self.active_tab())
            .with(shape.uid);
        let msg = match painter.ctx().data(|data| {
            data.get_temp::<(
                (u64, u64, usize, usize, Option<usize>, bool),
                Option<&'static str>,
            )>(id)
        }) {
            Some((old, msg)) if old == key => msg,
            _ => {
                let empty_design = zigzag::design::Design::default();
                let design = if waiting {
                    &empty_design
                } else {
                    &self.ed.design
                };
                let msg = satin_path_warning_message(&self.ed.doc, design, Some(i), typing_uid);
                painter
                    .ctx()
                    .data_mut(|data| data.insert_temp(id, (key, msg)));
                msg
            }
        };
        let Some(msg) = msg else {
            return;
        };
        let extra_lift = if self.ws.tool == Tool::Angle && self.ws.borrowed.is_none() {
            34.0
        } else {
            0.0
        };
        self.warning_hud_lifted(painter, canvas, msg, self.hud_lift + extra_lift);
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
            "Virtual Divisions"
        } else {
            "Stitch Direction"
        };
        // The inspector's explicit button also works when this mode was
        // already chosen before leaving the tool. The canvas bar and strip
        // may expose the same accessible name.
        h.get_all_by_label(wanted)
            .max_by(|a, b| a.rect().center().x.total_cmp(&b.rect().center().x))
            .unwrap()
            .click();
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
        assert_eq!(h.state().ed.design.stitch_count(), 0);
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
        assert!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .line(
                    &h.state().ed.doc.shapes[0]
                        .satin_guides
                        .as_ref()
                        .unwrap()
                        .angle_lines[0]
                )
                .unwrap()[0]
                .y
                < -19.0
        );
        h.key_press(Key::Delete);
        h.run_steps(3);
        assert_eq!(
            h.state().ed.doc.shapes.len(),
            1,
            "Delete edits the selected guide, not the object"
        );
        assert_eq!(h.state().ed.design.stitch_count(), 0);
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
        assert_eq!(
            h.state().ed.design.stitch_count(),
            0,
            "every virtual region needs a direction"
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
        assert_eq!(h.state().ed.design.stitch_count(), 0);
    }

    #[test]
    fn satin_guides_pen_creates_unstitched_segment() {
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
        assert!(s.ed.doc.shapes[i].satin_guides.is_some());
        assert_eq!(s.ws.tool, Tool::Angle);
        s.plan_now();
        assert_eq!(s.ed.design.stitch_count(), 0);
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
            assert!((a.x + 20.0).abs() < 0.01 && (b.x - 20.0).abs() < 0.01);
            assert_eq!(h.state().ed.design.stitch_count() > 0, !slice);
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
    fn satin_guides_visibility_follows_the_active_editor_and_preparation() {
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
            assert!(!h.state().ws.satin_guides_visible(&h.state().ed, 0, slice));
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
        for slice in [false, true] {
            assert!(s.ws.satin_guides_visible(&s.ed, 0, slice));
        }
    }

    #[test]
    fn satin_guides_normal_satin_is_an_independent_mode() {
        let mut h = studio();
        h.state_mut().set_kind_selected(Kind::Satin);
        h.run_steps(3);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
        h.get_by_label("Satin Path").click();
        h.run_steps(3);
        assert_eq!(h.state().ed.design.stitch_count(), 0);
        assert!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .is_empty()
        );
        h.state_mut().apply_history(crate::app::History::Undo);
        h.run_steps(3);
        assert!(h.state().ed.doc.shapes[0].satin_guides.is_none());
        assert!(h.state().ed.design.stitch_count() > 0);
    }
    #[test]
    fn satin_guides_letter_inspector_controls_fill_the_panel_at_window_sizes() {
        let mut h = studio();
        h.state_mut().set_document(
            zigzag::document::Document::from_svg(
                include_str!("../../examples/satin-path-letters.svg"),
                "letters",
                None,
            )
            .unwrap(),
        );
        h.state_mut().select_index(Some(1));
        h.state_mut().set_tool(Tool::Select);
        for width in [980.0, 1400.0] {
            h.set_size(egui::vec2(width, 1000.0));
            h.run_steps(4);
            let panel_rect = |label: &str| {
                h.get_all_by_label(label)
                    .map(|n| n.rect())
                    .max_by(|a, b| a.center().x.total_cmp(&b.center().x))
                    .unwrap()
            };
            let a = panel_rect("Stitch Direction");
            let b = panel_rect("Virtual Divisions");
            assert!((a.left() - b.left()).abs() < 1.0);
            assert!((a.height() - b.height()).abs() < 1.0);
            assert!((a.width() - b.width()).abs() < 1.0);
            assert!(b.top() >= a.bottom());
            assert!(b.right() <= width);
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
        h.get_all_by_label("Virtual Divisions")
            .next()
            .unwrap()
            .click();
        h.run_steps(2);
        assert_eq!(h.state().ws.tool, Tool::Angle);
        assert!(h.state().ws.satin_guides.slice);
        assert_eq!(h.state().tool_bar().unwrap().id, "satin-guides");
        h.state_mut()
            .set_tool_option(&Change::Choose("satin-editor", 0));
        h.run_steps(2);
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
        h.state_mut()
            .set_tool_option(&Change::Press("satin-delete"));
        h.run_steps(2);
        assert!(
            h.state().ed.doc.shapes[0]
                .satin_guides
                .as_ref()
                .unwrap()
                .angle_lines
                .is_empty()
        );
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

    #[test]
    fn satin_path_warning_hides_when_shape_has_stitches_and_differentiates_divisions() {
        let mut h = studio();
        let idx = h.state().ed.sel_index().unwrap();
        let uid = h.state().ed.doc.shapes[idx].uid;
        let mut with_stitches = h.state().ed.design.clone();
        if with_stitches.per_shape.len() <= idx {
            with_stitches.per_shape.resize(idx + 1, 0);
        }
        with_stitches.per_shape[idx] = 24;
        assert_eq!(
            satin_path_warning_message(&h.state().ed.doc, &with_stitches, Some(idx), None),
            None
        );
        let empty_design = zigzag::design::Design::default();
        assert_eq!(
            satin_path_warning_message(&h.state().ed.doc, &empty_design, Some(idx), None),
            Some(tr("Add a direction to generate stitches."))
        );
        let mut g = h.state().ed.doc.shapes[idx].satin_guides.clone().unwrap();
        let a = g.nearest(P::new(-20.0, 0.0)).unwrap().0;
        let b = g.nearest(P::new(500.0, 500.0)).unwrap().0;
        g.add(true, [a, b]);
        h.state_mut()
            .structural(|d| d.set_satin_guides(idx, g))
            .unwrap();
        assert_eq!(
            satin_path_warning_message(&h.state().ed.doc, &empty_design, Some(idx), None),
            Some(tr("Add a direction to generate stitches."))
        );
        let mut g = h.state().ed.doc.shapes[idx].satin_guides.clone().unwrap();
        g.add(true, [a, a]);
        h.state_mut()
            .structural(|d| d.set_satin_guides(idx, g))
            .unwrap();
        assert_eq!(
            satin_path_warning_message(&h.state().ed.doc, &empty_design, Some(idx), None),
            Some(tr("Reposition divisions so regions stay valid."))
        );
        assert_eq!(
            satin_path_warning_message(&h.state().ed.doc, &empty_design, Some(idx), Some(uid)),
            None
        );
    }
}
