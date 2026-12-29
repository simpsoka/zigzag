use super::*;
use crate::app::Studio;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use zigzag::document::Document;

/// The window with ovals selected, 6 mm wide and 9 mm tall, their ids saying
/// how they're sewn.
fn window(ids: &[&str], compact: bool) -> Harness<'static, Studio> {
    let ovals: String = ids
        .iter()
        .enumerate()
        .map(|(k, id)| format!(r##"<ellipse id="{id}" fill="#222" cx="{}" cy="12" rx="3" ry="4.5"/>"##, 8 + 10 * k))
        .collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">{ovals}</svg>"#
    );
    use crate::dock::{ALL, PanelId};
    let mut s = Studio::with_file(None, None);
    s.prefs.compact = compact;
    for p in ALL {
        s.dock.hidden[p.index()] = p != PanelId::Stitch;
        s.dock.tab_of[p.index()] = None;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(968.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.state_mut().set_document(Document::from_svg(&svg, "eyes", None).unwrap());
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.0);
    let all: Vec<usize> = (0..ids.len()).collect();
    h.state_mut().set_selection(&all);
    h.run_steps(20);
    h
}

fn pads(h: &Harness<'_, Studio>, i: usize) -> u8 {
    h.state().ed.doc.shapes[i].params.satin_pads()
}

fn stitches(h: &Harness<'_, Studio>) -> usize {
    h.state().ed.design.blocks.iter().flat_map(|b| &b.runs).map(|r| r.pts.len()).sum()
}

/// Off, there's nothing of it in the panel: the Stitch menu turns it on,
/// with two layers, and the row takes it from there.
#[test]
fn the_menu_puts_padding_under_every_satin_selected() {
    use crate::commands::Action;
    for compact in [false, true] {
        let mut h = window(&["a_satin", "b_satin"], compact);
        let flat = stitches(&h);
        assert!(h.query_by_label("3D layers").is_none(), "most satins don't use it");
        assert!(h.state().action_enabled(Action::Layers3d));
        assert_eq!(h.state().action_checked(Action::Layers3d), Some(false));
        h.state_mut().run_action(Action::Layers3d);
        h.run_steps(20);
        assert_eq!([pads(&h, 0), pads(&h, 1)], [2, 2]);
        assert_eq!(h.state().action_checked(Action::Layers3d), Some(true));
        assert!(stitches(&h) > flat);
        for (label, now) in [("3", 3), ("1", 1)] {
            h.get_by_role_and_label(Role::Tab, label).click();
            h.run_steps(20);
            assert_eq!([pads(&h, 0), pads(&h, 1)], [now, now], "{label}");
            h.get_by_label("Show layer outlines");
        }
        h.get_by_role_and_label(Role::Tab, "Off").click();
        h.run_steps(20);
        assert_eq!([pads(&h, 0), pads(&h, 1)], [0, 0]);
        assert_eq!(stitches(&h), flat);
        assert!(h.query_by_label("Show layer outlines").is_none(), "no picture while it's off");
        assert!(!h.state().ed.doc.to_svg().unwrap().contains("pads="));
    }
}

/// With some that have it and some that don't, the menu item gives it to the
/// rest and leaves how many the others have; again, and none has any.
#[test]
fn the_menu_evens_out_a_mixed_selection() {
    use crate::commands::Action;
    let mut h = window(&["a_satin", "b_satin_pads=1"], false);
    assert!(h.query_all_by_label("3D layers").count() > 0, "one has it");
    assert!(h.query_by_label("Show layer outlines").is_none(), "different: nothing of one's own");
    h.state_mut().run_action(Action::Layers3d);
    h.run_steps(20);
    assert_eq!([pads(&h, 0), pads(&h, 1)], [2, 1]);
    h.state_mut().run_action(Action::Layers3d);
    h.run_steps(20);
    assert_eq!([pads(&h, 0), pads(&h, 1)], [0, 0]);
}

/// A satin so wide it's sewn as a fill gets no layers: none are shown, and
/// the menu item can't be chosen. Nor for what isn't a satin.
#[test]
fn a_satin_sewn_as_a_fill_shows_no_layers() {
    use crate::commands::Action;
    let nose = r##"<path id="nose_satin_pads=2" fill="#222" d="M12 13H28C31 14 30 19 28 21L23 26C21 27.5 19 27.5 17 26L12 21C10 19 9 14 12 13Z"/>"##;
    for id in ["nose_satin_pads=2", "nose_fill"] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">{}</svg>"#,
            nose.replace("nose_satin_pads=2", id)
        );
        let mut h = window(&["a_satin"], false);
        h.state_mut().set_document(Document::from_svg(&svg, "nose", None).unwrap());
        h.state_mut().set_selection(&[0]);
        h.run_steps(20);
        assert!(h.query_by_label("3D layers").is_none(), "{id}");
        assert!(!h.state().action_enabled(Action::Layers3d), "{id}");
    }
}

#[test]
fn it_says_when_one_does_not_fit() {
    let h = window(&["a_satin_pads=2"], false);
    assert!(h.query_by_label_contains("layers fit").is_none());
    // 6 mm × 0.5³ is under a millimeter.
    let h = window(&["a_satin_pads=3_padstep=50"], false);
    h.get_by_label_contains("2 of 3 layers fit");
}

/// The angle is theirs alone: at 0 they lie as the satin does, and a file
/// keeps what's set.
#[test]
fn the_angle_of_the_layers_can_be_set() {
    let h = window(&["a_satin_pads=2"], false);
    assert_eq!(h.state().ed.doc.shapes[0].params.pad_angle_deg(), 45.0);
    assert!(h.query_all_by_label("Angle").count() > 0);
    let points = |id: &str| -> Vec<zigzag::geom::P> {
        window(&[id], false).state().ed.design.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| r.pts.clone()).collect()
    };
    let (crossed, straight) = (points("a_satin_pads=2"), points("a_satin_pads=2_padangle=0"));
    assert_ne!(crossed, straight);
    // The satin itself, sewn last, is the same.
    assert_eq!(crossed[crossed.len() - 40..], straight[straight.len() - 40..]);
    let h = window(&["a_satin_pads=2_padangle=30"], false);
    assert_eq!(h.state().ed.doc.shapes[0].params.pad_angle_deg(), 30.0);
    assert!(h.state().ed.doc.to_svg().unwrap().contains("padangle=30"));
}

#[test]
fn the_outlines_on_the_canvas_are_the_layers_sewn() {
    let mut h = window(&["a_satin_pads=2"], false);
    let info = h.state().ws.satin_info(&h.state().ed, 0);
    assert_eq!((info.pads.len(), info.pads_fit), (2, 3));
    assert!(h.state().ws.view_tools.pad_outlines);
    h.get_by_label("Show layer outlines").click();
    h.run_steps(4);
    assert!(!h.state().ws.view_tools.pad_outlines);
}
