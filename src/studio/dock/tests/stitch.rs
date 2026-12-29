use super::*;

#[test]
fn overlapping_strokes_are_offered_only_to_be_put_back() {
    let svg = |id: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="{id}" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##
        )
    };
    let open = |id: &str| {
        let doc = zigzag::document::Document::from_svg(&svg(id), "t", None).unwrap();
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().set_document(doc);
        h.run_steps(3);
        h.state_mut().set_selection(&[0]);
        h.run_steps(3);
        h
    };
    let h = open("H_satin");
    assert!(h.query_by_label("Overlapping").is_none(), "not offered");
    // A file's text that has them: Strokes puts it back, and the row
    // goes.
    let mut h = open("H_satin_overlap");
    assert_eq!(h.state().ed.doc.shapes[0].params.overlap, Some(true));
    h.get_by_label("Strokes").click();
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes[0].params.overlap, None);
    assert!(h.query_by_label("Overlapping").is_none());
}

#[test]
fn stitch_lengths_read_bare_numbers_in_the_selected_unit_and_accept_overrides() {
    use crate::units::{Unit, current, set_current};
    let old = current();
    for unit in Unit::ALL {
        let mut h = Harness::builder()
            .with_size(Vec2::new(300., 90.))
            .build_ui_state(move |ui, v: &mut f64| {
                set_current(unit);
                theme::length_of(ui, v, false, 0.01..=100., 0.01);
            }, 2.54);
        h.run_steps(4);
        assert_eq!(*h.state(), 2.54);
        for (text, want) in [("1", unit.mm()), ("1/4 in", 6.35), ("0.35 mm", 0.35)] {
            h.get_by_role(egui::Role::SpinButton).click();
            h.run_steps(3);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.event(egui::Event::Text(text.into()));
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(4);
            assert!((*h.state() - want).abs() < 1e-7, "{unit:?} {text} became {}", h.state());
        }
    }
    set_current(old);
}

#[test]
fn the_stitch_menu_names_its_choice_beside_the_icon_unless_mixed() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    use zigzag::stitch::satin::SatinStyle;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40">
          <path id="a_satin_w=5" fill="none" stroke="#008888" stroke-width="5" d="M5 10H65"/>
          <path id="b_satin_w=5" fill="none" stroke="#008888" stroke-width="5" d="M5 30H65"/>
        </svg>"##;
    for compact in [false, true] {
        let doc = zigzag::document::Document::from_svg(svg, "lines", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
        h.state_mut().prefs.set_fold("more-stitch", true);
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(10);
        let now = |h: &Harness<'_, Studio>| {
            h.get_by_role_and_label(Role::ComboBox, "Stitch").accesskit_node().value()
        };
        assert_eq!(now(&h).as_deref(), Some("Satin"), "compact={compact}");
        h.state_mut().ed.doc.shapes[1].params.style = Some(SatinStyle::Zigzag);
        h.run_steps(10);
        assert_eq!(now(&h).as_deref(), Some(theme::MIXED), "compact={compact}");
        // One picked for both.
        h.get_by_role_and_label(Role::ComboBox, "Stitch").click();
        h.run_steps(6);
        h.get_by_label("S-stitch").click();
        h.run_steps(6);
        assert_eq!(now(&h).as_deref(), Some("S-stitch"), "compact={compact}");
        for i in [0, 1] {
            assert_eq!(h.state().ed.doc.shapes[i].params.style, Some(SatinStyle::SStitch));
        }
    }
}

#[test]
fn a_borders_brush_is_in_its_shape_details_and_a_lines_is_always_there() {
    use egui::accesskit::Role;
    use zigzag::stitch::satin::SatinBrush;
    for compact in [false, true] {
        let mut doc = three_red_squares();
        doc.shapes[0].params.kind = Some(Kind::Satin);
        doc.shapes[0].params.border = Some(true);
        doc.shapes[0].params.satin_brush = Some(SatinBrush::Flat);
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        let brush = |h: &Harness<'_, Studio>| h.query_by_role_and_label(Role::ComboBox, "Brush").is_some();
        let angle = |h: &Harness<'_, Studio>| h.query_by_role_and_label(Role::Slider, "Angle").is_some();
        assert!(!brush(&h) && !angle(&h), "compact={compact}");
        toggle_satin_details(&mut h, "Shape");
        assert!(brush(&h) && angle(&h), "compact={compact}");
        // Another brush, picked there.
        h.get_by_role_and_label(Role::ComboBox, "Brush").click();
        h.run_steps(6);
        h.get_by_label("Tapered").click();
        h.run_steps(6);
        assert_eq!(h.state().ed.doc.shapes[0].params.satin_brush, Some(SatinBrush::Tapered));
        assert!(brush(&h) && !angle(&h), "compact={compact}");

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40">
              <path id="line_satin_w=5" fill="none" stroke="#008888" stroke-width="5" d="M5 20 Q35 5 65 20"/>
            </svg>"##;
        let doc = zigzag::document::Document::from_svg(svg, "line", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        assert!(brush(&h), "compact={compact}");
    }
}

/// PE-Design's settings of an E or a V stitch are rows of their own;
/// only an E stitch's prongs have a count.
#[test]
fn a_blankets_side_passes_and_strokes_are_set_in_the_panel() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use zigzag::params::ProngSide;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect id="a_blanket" x="5" y="5" width="20" height="20" fill="#198874"/>
            <path id="b_blanket" fill="none" stroke="#198874" d="M35 5H55"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "blankets", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
    // With the advanced settings put away, one that's been changed shows.
    h.state_mut().prefs.advanced = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    assert!(h.query_by_label("Prong side").is_some());
    assert!(h.query_by_label("Run passes").is_none() && h.query_by_label("Stroke passes").is_none());
    h.state_mut().ed.doc.shapes[0].params.blanket_passes = Some(3);
    h.run_steps(4);
    assert!(h.query_by_label("Run passes").is_some() && h.query_by_label("Stroke passes").is_none());
    h.state_mut().ed.doc.shapes[0].params.blanket_passes = None;
    h.state_mut().prefs.advanced = true;
    for (i, sides) in [(0, ["Inside", "Outside"]), (1, ["Normal", "Flipped"])] {
        h.state_mut().set_selection(&[i]);
        h.run_steps(10);
        // (Run passes' 1× and 3×, then Stroke passes'.)
        let mut click = |label: &str, nth: usize| {
            h.get_all_by_label(label).nth(nth).unwrap().click();
            h.run_steps(6);
            let p = &h.state().ed.doc.shapes[i].params;
            (p.prong_side, p.blanket_passes, p.prong_strokes)
        };
        assert_eq!(click(sides[1], 0), (Some(ProngSide::Outside), None, None));
        assert_eq!(click("3×", 0), (Some(ProngSide::Outside), Some(3), None));
        assert_eq!(click("3×", 1), (Some(ProngSide::Outside), Some(3), Some(3)));
        assert_eq!(click("1×", 0), (Some(ProngSide::Outside), None, Some(3)));
        assert_eq!(click(sides[0], 0), (Some(ProngSide::Inside), None, Some(3)));
        click("V stitch", 0);
        assert!(h.query_by_role_and_label(Role::Tab, "2×").is_none());
    }
}

/// E stitch or V stitch, for every blanket stitch selected: what's set
/// of its spacing stays, what isn't is that stitch's own.
#[test]
fn a_blankets_stitch_row_makes_it_a_v_stitch_and_back() {
    use egui::accesskit::Role;
    use zigzag::params::BlanketStitch;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect id="a_blanket" x="5" y="5" width="20" height="20" fill="#198874"/>
            <rect id="b_blanket_s=3" x="35" y="5" width="20" height="20" fill="#198874"/>
        </svg>"##;
    for compact in [false, true] {
        let doc = zigzag::document::Document::from_svg(svg, "blankets", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(10);
        let set = |h: &Harness<'_, Studio>| [0, 1].map(|i| {
            let p = &h.state().ed.doc.shapes[i].params;
            (p.blanket_stitch, p.spacing)
        });
        let before = set(&h);
        assert_eq!(before, [(None, None), (None, Some(3.0))]);
        for (label, stitch) in [("V stitch", Some(BlanketStitch::V)), ("E stitch", None)] {
            h.get_by_role_and_label(Role::Tab, label).click();
            h.run_steps(6);
            assert_eq!(set(&h), [(stitch, None), (stitch, Some(3.0))], "compact={compact}");
        }
        for _ in 0..2 {
            h.state_mut().run_action(crate::commands::Action::Undo);
            h.run_steps(4);
        }
        assert_eq!(set(&h), before);
    }
}

#[test]
fn a_line_shows_every_stitch_type_with_the_ones_for_areas_dimmed() {
    use crate::widgets::{ALL_KINDS, allowed_kinds, kind_name};
    use egui_kittest::kittest::NodeT;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <path id="edge" d="M5 25 L55 25" fill="none" stroke="#203040" stroke-width="2"/>
            <rect id="patch" x="5" y="5" width="20" height="12" fill="#c00000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.state_mut().set_document(doc);
    h.run_steps(4);
    let line = (0..2)
        .find(|&i| allowed_kinds(&h.state().ed.doc.shapes[i]).len() < ALL_KINDS.len())
        .unwrap();
    let tiles = |h: &Harness<'_, Studio>| -> Vec<(&'static str, bool)> {
        ALL_KINDS
            .iter()
            .map(|&k| {
                let name = kind_name(k);
                let on = h
                    .query_all_by_label(name)
                    .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
                    .any(|n| !n.accesskit_node().is_disabled());
                (name, on)
            })
            .collect()
    };
    // The line: all of them are there, and those that cover an area
    // can't be chosen.
    h.state_mut().select_index(Some(line));
    h.run_steps(4);
    let on: Vec<&str> = tiles(&h).iter().filter(|t| t.1).map(|t| t.0).collect();
    assert_eq!(on, ["Satin", "Run", "Blanket", "Couching", "Manual"]);
    // (Off has no tile: see the next test.)
    for k in ALL_KINDS.into_iter().filter(|&k| k != Kind::Skip) {
        assert!(
            h.query_all_by_label(kind_name(k))
                .any(|n| n.accesskit_node().role() == egui::accesskit::Role::Button),
            "{} has a tile",
            kind_name(k)
        );
    }
    let was = h.state().ed.doc.shapes[line].params.kind;
    let fill = h
        .query_all_by_label("Fill")
        .find(|n| n.accesskit_node().is_disabled())
        .unwrap()
        .rect()
        .center();
    h.hover_at(fill);
    h.run_steps(1);
    h.drag_at(fill);
    h.run_steps(1);
    h.drop_at(fill);
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes[line].params.kind, was);
    // The filled shape: every one can be.
    h.state_mut().select_index(Some(1 - line));
    h.run_steps(4);
    assert!(tiles(&h).iter().filter(|t| t.0 != "Off").all(|t| t.1));
}

/// The stitch type in use, clicked again, turns its stitching off (there's
/// no Off tile); another turns it on again.
#[test]
fn clicking_the_stitch_type_in_use_turns_it_off() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="patch" x="5" y="5" width="20" height="12" fill="#c00000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.state_mut().set_document(doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(4);
    let kind = |h: &Harness<'_, Studio>| h.state().ed.doc.shapes[0].params.kind.unwrap_or(Kind::Fill);
    assert_eq!(kind(&h), Kind::Fill);
    let click = |h: &Harness<'_, Studio>, l: &str| {
        use egui_kittest::kittest::NodeT;
        h.query_all_by_label(l)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .unwrap()
            .click();
    };
    click(&h, "Fill");
    h.run_steps(3);
    assert_eq!(kind(&h), Kind::Skip, "off");
    assert!(h.query_by_label_contains("Off: not stitched").is_some());
    click(&h, "Satin");
    h.run_steps(3);
    assert_eq!(kind(&h), Kind::Satin, "on again");
}

#[test]
fn stitch_types_show_as_icons() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1500.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.run_steps(2);
    let blurb = kind_blurb(Kind::Satin);
    assert!(h.query_by_label(&blurb).is_none(), "icons only");
    h.get_by_label("Satin"); // the icon, named for screen readers
    assert!(h.query_by_label_contains("Tip: name layers").is_none());
    assert!(h.query_by_label_contains("Select an object").is_none());
    // Panel menus no longer offer descriptions.
    h.get_by_label("Transform menu").click();
    h.run_steps(2);
    assert!(h.query_by_label("Show Descriptions").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // The menu also hides the panel.
    h.get_by_label("Threads menu").click();
    h.run_steps(2);
    h.get_by_label("Hide Panel").click();
    h.run_steps(2);
    assert!(!h.state().dock.visible(PanelId::Threads));
}

/// Column or Border chosen: the row they're in stays under the pointer,
/// though a border has no directions and isn't too wide to be satin.
#[test]
fn choosing_column_or_border_doesnt_move_them() {
    use egui_kittest::kittest::Queryable;
    use zigzag::checks::{SAID_FILLED, SAID_ROWS};
    let mut square = three_red_squares();
    square.shapes[0].params.kind = Some(Kind::Satin);
    for (doc, note) in [(square, SAID_FILLED), (wide_satin_stroke(), SAID_ROWS)] {
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = false;
        h.state_mut().set_selection(&[0]);
        let settle = |h: &mut Harness<'_, Studio>| {
            h.run_steps(5);
            for _ in 0..400 {
                if !h.state().ed.dirty && !h.state().ed.planner.pending {
                    break;
                }
                h.run_steps(1);
            }
            h.run_steps(5);
        };
        settle(&mut h);
        let noted = |h: &Harness<'_, Studio>| h.state().ed.issues.iter().any(|x| x.shape == Some(0) && x.message.starts_with(note));
        let at = |h: &Harness<'_, Studio>| h.get_by_label("Border").rect();
        let was = at(&h);
        assert!(noted(&h), "{note}: {:?}", h.state().ed.issues);
        assert!(h.get_by_label("Add Line").rect().top() > was.bottom(), "{note}");
        h.get_by_label("Border").click();
        settle(&mut h);
        assert!(h.state().ed.doc.shapes[0].params.is_border(), "{note}");
        assert!(!noted(&h) && h.query_by_label("Add Line").is_none(), "{note}");
        assert_eq!(at(&h), was, "{note}: a border");
        h.get_by_label("Column").click();
        settle(&mut h);
        assert!(noted(&h) && h.query_by_label("Add Line").is_some(), "{note}");
        assert_eq!(at(&h), was, "{note}: a column again");
    }
}

#[test]
fn stitch_tools_outline_color_creates_one_edge_and_leaves_the_fill_alone() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40"><rect id="badge_contour" x="5" y="5" width="25" height="25" fill="#00d66c"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "badge", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(4);
    h.get_by_label("Outline thread: None").click();
    h.run_steps(5);
    let (c, name, number) = crate::threads::chart(h.state().brand)[10];
    h.get_by_label(&crate::threads::label(name, number)).click();
    h.run_steps(6);
    assert_eq!(h.state().picker_targets(), [1]);
    assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Contour));
    assert_eq!(h.state().ed.doc.shapes[0].color, [0, 214, 108]);
    assert_eq!(h.state().ed.doc.shapes[1].color, c);
    assert_eq!(h.state().ed.undo.len(), 1);
    h.get_by_label("None").click();
    h.run_steps(5);
    assert!(!h.state().outline_on(0));
    h.get_by_label("Restore").click();
    h.run_steps(5);
    assert!(h.state().outline_on(0));
    assert_eq!(h.state().ed.doc.shapes.len(), 2);
}

#[test]
fn stitch_tools_detach_and_turn_a_fill_back_on_without_losing_its_style() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40"><rect id="badge_contour_stroke.satin" x="5" y="5" width="25" height="25" fill="#00d66c" stroke="#008080" stroke-width="2"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "badge", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(4);
    assert!(h.query_by_label("Turn Fill Off").is_none());
    assert!(h.query_by_label("Detach Outline").is_none());
    h.get_by_label("Thread Color").click();
    h.run_steps(6);
    h.get_by_label("None").click();
    h.run_steps(5);
    let saved = h.state().ed.doc.to_svg().unwrap();
    let doc = zigzag::document::Document::from_svg(&saved, "badge", None).unwrap();
    assert_eq!(doc.shapes.len(), 2);
    assert_eq!(doc.shapes[0].params.kind, Some(Kind::Skip));
    assert_eq!(doc.shapes[1].params.kind, Some(Kind::Satin));
    h.state_mut().close_picker();
    h.state_mut().set_document(doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(5);
    h.get_by_label("Thread Color").click();
    h.run_steps(6);
    h.get_by_label("Restore").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Contour));
    let name = h.state().thread_title(h.state().ed.doc.shapes[1].color);
    h.get_by_label(&format!("Outline thread: {name}")).click();
    h.run_steps(5);
    assert_eq!(h.state().picker_targets(), [1]);
    h.get_by_label("None").click();
    h.run_steps(5);
    assert!(!h.state().outline_on(0));
    assert_eq!(h.state().ed.doc.shapes[1].params.kind, Some(Kind::Satin));
    let (c, name, number) = crate::threads::chart(h.state().brand)[10];
    let uid = h.state().ed.doc.shapes[1].uid;
    let old = h.state().ed.doc.shapes[1].color;
    let undo = h.state().ed.undo.len();
    h.get_by_label(&crate::threads::label(name, number)).click();
    h.run_steps(5);
    assert!(h.state().outline_on(0));
    assert_eq!(h.state().ed.doc.shapes[1].uid, uid);
    assert_eq!(h.state().ed.doc.shapes[1].color, c);
    assert_eq!(h.state().ed.doc.shapes[0].color, [0, 214, 108]);
    assert_eq!(h.state().ed.undo.len(), undo + 1);
    h.state_mut().close_picker();
    h.state_mut().run_action(crate::commands::Action::Undo);
    h.run_steps(4);
    assert!(!h.state().outline_on(0));
    assert_eq!(h.state().ed.doc.shapes[1].color, old);
    h.state_mut().run_action(crate::commands::Action::Redo);
    h.run_steps(4);
    assert!(h.state().outline_on(0));
    assert_eq!(h.state().ed.doc.shapes[1].color, c);
    h.state_mut().run_action(crate::commands::Action::DetachOutline);
    h.run_steps(5);
    let i = h.state().sel_index().unwrap();
    assert!(!h.state().ed.doc.shapes[i].outline);
    assert_eq!(h.state().ed.doc.shapes[i].params.kind, Some(Kind::Satin));
}

#[test]
fn stitch_tools_make_a_ripple_from_two_lines_and_reverse_it() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40"><path stroke="#00d66c" d="M5 5 H60" fill="none"/><path stroke="#00d66c" d="M5 27 H60" fill="none"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "rails", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(4);
    assert!(h.query_by_label("Ripple").is_none());
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    assert!(h.query_by_label("Ripple Between Lines").is_none());
    let tile = h.get_by_label("Ripple").rect();
    h.get_by_label("Ripple").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes.len(), 1);
    assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Ripple));
    assert!(h.query_by_label("Ripple Between Lines").is_none());
    assert_eq!(h.get_by_label("Ripple").rect().left(), tile.left());
    assert_eq!(h.get_by_label("Forward").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    h.get_by_label("Reverse").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params.ripple_reverse, Some(true));
    h.get_by_label("Ripple").click();
    h.run_steps(4);
    assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Skip));
    h.get_by_label("Ripple").click();
    h.run_steps(4);
    assert_eq!(h.state().ed.doc.shapes[0].params.kind, Some(Kind::Ripple));
    assert_eq!(h.state().ed.doc.shapes[0].params.ripple_reverse, Some(true));
    for _ in 0..4 {
        h.state_mut().run_action(crate::commands::Action::Undo);
        h.run_steps(4);
    }
    assert_eq!(h.state().ed.doc.shapes.len(), 2, "both original lines return");
}

#[test]
fn couching_choices_override_the_group_after_saving() {
    use zigzag::{document::Document, stitch::couching::Sequence};
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm" viewBox="0 0 40 40">
            <g id="group_couching_border=0_seq=zigzag_ends=start">
                <rect id="a" width="18" height="40" fill="red"/>
                <rect id="b" x="22" width="18" height="40" fill="blue"/>
            </g></svg>"#;
    let read = |xml: &str| Document::from_svg(xml, "group", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, read(svg));
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    for (row, choice) in [("Sequence", "Spiral"), ("End", "Opposite")] {
        if let Some(menu) = h.query_by_role_and_label(egui::accesskit::Role::ComboBox, row) {
            menu.click();
            h.run_steps(3);
        }
        h.get_by_label(choice).click();
        h.run_steps(6);
    }
    let d = read(&h.state().ed.doc.to_svg().unwrap());
    let first = d.shapes[0].params.couching_order();
    let other = d.shapes[1].params.couching_order();
    assert_eq!((first.sequence, first.back), (Sequence::Spiral, false));
    assert_eq!((other.sequence, other.back), (Sequence::Zigzag, true));
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Outline").click();
    h.run_steps(6);
    let d = read(&h.state().ed.doc.to_svg().unwrap());
    assert!(!d.shapes[0].params.couching_fills());
    assert!(d.shapes[1].params.couching_fills());
}

#[test]
fn couching_shows_the_spacing_and_width_its_sewn_at() {
    use egui_kittest::kittest::NodeT;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40"><path id="a_couching_s=0.4_w=6" fill="none" stroke="#00d66c" d="M5 5H50"/><path id="b_couching_s=1.5_w=4" fill="none" stroke="#00d66c" d="M5 20H50"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "yarn", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    let values: Vec<f64> = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .filter_map(|n| n.accesskit_node().numeric_value())
        .collect();
    assert!(values.contains(&1.5) && values.contains(&4.0), "{values:?}");
    assert!(!values.contains(&0.4) && !values.contains(&6.0), "{values:?}");
    // Only shown so: what's set isn't changed by being looked at.
    let s = h.state();
    assert_eq!((s.ed.doc.shapes[0].params.spacing, s.ed.doc.shapes[0].params.width), (Some(0.4), Some(6.0)));
    assert!(!s.ed.modified);
    let (a, b) = (&s.ed.doc.shapes[0], &s.ed.doc.shapes[1]);
    let f = s.ed.doc.settings.fabric();
    for k in [crate::app::Setting::Spacing, crate::app::Setting::Width] {
        assert!(!k.differs(a, b, &f), "sewn alike");
    }
}

#[test]
fn reset_ink_stitch_runs_stay_reset_when_reopened() {
    use zigzag::document::Document;
    for fill in ["none", "red"] {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:i="http://inkstitch.org/namespace" width="60mm" height="20mm" viewBox="0 0 60 20">
                <path id="line1" fill="{fill}" stroke="#00d66c" i:stroke_method="running_stitch" i:running_stitch_length_mm="4" i:repeats="3" d="M5 5 L13 5 L13 13 L21 13 L21 5 L29 5"/>
                </svg>"##
        );
        let read = |xml: &str| Document::from_svg(xml, "run", None).unwrap();
        let mut d = read(&svg);
        let i = d.shapes.len() - 1;
        assert_eq!(d.shapes[i].params.repeats, Some(3));
        assert!(!d.to_svg().unwrap().contains("data-zigzag-run-defaults"));
        crate::app::reset_settings(&mut d.shapes[i]);
        let points = |d: &Document| {
            d.plan()
                .blocks
                .into_iter()
                .flat_map(|b| b.runs.into_iter().map(|r| r.pts))
                .collect::<Vec<_>>()
        };
        let expected = points(&d);
        let saved = d.to_svg().unwrap();
        assert!(saved.contains(r#"i:repeats="3""#));
        let d = read(&saved);
        assert_eq!(d.shapes[i].params.len, None);
        assert_eq!(d.shapes[i].params.repeats, None);
        assert_eq!(points(&d), expected);
        assert_eq!(
            d.to_svg()
                .unwrap()
                .matches("data-zigzag-run-defaults")
                .count(),
            1
        );
    }
}

/// Underlay that's Automatic isn't a changed setting, though a file
/// or an agent says it's on; off, or its parts picked, it is.
#[test]
fn automatic_underlay_isnt_a_changed_setting() {
    use egui_kittest::kittest::{NodeT, Queryable};
    for kind in [Kind::Fill, Kind::Satin, Kind::Applique] {
        let mut h = compact_harness(PanelId::Stitch, three_squares());
        h.state_mut().ed.doc.shapes[0].params.kind = Some(kind);
        h.state_mut().set_selection(&[0]);
        for (underlay, changed) in
            [(None, false), (Some(true), false), (Some(false), true)]
        {
            h.state_mut().ed.doc.shapes[0].params.underlay = underlay;
            h.run_steps(8);
            let there = h
                .query_all_by_role(egui::accesskit::Role::Label)
                .any(|n| n.accesskit_node().value().as_deref() == Some("Underlay"));
            assert_eq!(there, changed, "{kind:?} {underlay:?}");
        }
        h.state_mut().ed.doc.shapes[0].params.underlay = None;
        h.state_mut().ed.doc.shapes[0].params.fill_underlay = Some(fill_underlay::WALK);
        h.run_steps(8);
        let there = h.query_by_role_and_label(egui::accesskit::Role::Button, "Underlay").is_some();
        assert_eq!(there, kind == Kind::Fill, "{kind:?}");
    }
}

#[test]
fn two_underlay_passes_distinguish_an_explicit_three_from_automatic() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(320., 100.))
        .with_step_dt(1. / 60.)
        .build_ui_state(|ui, length: &mut Option<f64>| {
            theme::form(ui, "underlay", |fm| {
                combined_underlay_length(fm, &Mixed::default(), length);
            });
        }, None);
    h.run_steps(4);
    assert_eq!(*h.state(), None);
    h.get_by_role(egui::Role::SpinButton).click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("3 mm".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(30); // Separate the field click from the slider double-click.
    assert_eq!(*h.state(), Some(3.));
    let at = on_bar(&h, "Length", 0.8);
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        });
    }
    h.run_steps(3);
    assert_eq!(*h.state(), None);
}

#[test]
fn underlay_details_fold_without_editing_the_selection() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    for (kind, gap) in [(Kind::Fill, "Row gap"), (Kind::Satin, "Zigzag gap")] {
        let mut h = compact_harness(PanelId::Stitch, three_red_squares());
        let p = &mut h.state_mut().ed.doc.shapes[0].params;
        p.kind = Some(kind);
        if kind == Kind::Satin {
            p.satin_underlay = Some(underlay::ZIGZAG);
        }
        // A custom inset alone should surface even Automatic above More.
        p.underlay_inset = Some(0.65);
        let before = p.clone();
        h.state_mut().ed.stable = h.state().ed.doc.clone();
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        let undo = h.state().ed.undo.len();
        for expanded in [false, true, false, true] {
            for label in ["Inset", gap] {
                let visible = h.query_all_by_role(Role::Label)
                    .any(|n| n.accesskit_node().value().as_deref() == Some(label));
                assert_eq!(visible, expanded, "{kind:?}: {label}");
            }
            assert_eq!(h.state().ed.doc.shapes[0].params, before);
            assert_eq!(h.state().ed.undo.len(), undo);
            h.get_by_role_and_label(Role::Button, "Underlay").click();
            h.run_steps(6);
        }
    }
}

/// A fill's underlay is the fabric's, or the parts picked, in its rows
/// or (a narrow panel) under one menu; for several, all of theirs.
#[test]
fn a_fills_underlay_is_automatic_or_picked() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use fill_underlay::{ROWS, WALK};
    for compact in [false, true] {
        let mut h = compact_harness(PanelId::Stitch, three_red_squares());
        h.state_mut().prefs.compact = compact;
        h.state_mut().prefs.set_fold("more-stitch", true);
        h.state_mut().set_selection(&[0]);
        h.run_steps(20);
        let asked = |h: &Harness<'_, Studio>, i: usize| {
            let p = &h.state().ed.doc.shapes[i].params;
            (p.underlay, p.fill_underlay)
        };
        let menu = |h: &mut Harness<'_, Studio>, says: &str| {
            if h.query_by_role_and_label(Role::CheckBox, "Automatic").is_some() {
                return;
            }
            let find = |h: &Harness<'_, Studio>| {
                h.query_all_by_role(Role::ComboBox)
                    .find(|n| n.accesskit_node().value().as_deref() == Some(says))
                    .map(|n| n.rect())
            };
            h.query_all_by_role(Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some(says))
                .unwrap_or_else(|| panic!("no menu says {says}"))
                .scroll_to_me();
            h.run_steps(10);
            let c = find(h).unwrap().center();
            h.hover_at(c);
            h.run_steps(2);
            h.drag_at(c);
            h.run_steps(1);
            h.drop_at(c);
            h.run_steps(8);
        };
        let click = |h: &mut Harness<'_, Studio>, name: &str| {
            h.get_by_role_and_label(Role::CheckBox, name).scroll_to_me();
            h.run_steps(10);
            h.get_by_role_and_label(Role::CheckBox, name).click();
            h.run_steps(6);
        };
        let on = |h: &Harness<'_, Studio>, name: &str| {
            let n = h.get_by_role_and_label(Role::CheckBox, name);
            n.accesskit_node().toggled() == Some(Toggled::True)
        };
        let toggle = |h: &mut Harness<'_, Studio>| {
            h.get_by_role_and_label(Role::Button, "Underlay").scroll_to_me();
            h.run_steps(8);
            h.get_by_role_and_label(Role::Button, "Underlay").click();
            h.run_steps(6);
        };
        let undo = h.state().ed.undo.len();
        assert!(h.query_by_label("Row gap").is_none());
        toggle(&mut h);
        assert_eq!(h.state().ed.undo.len(), undo);
        menu(&mut h, "Automatic");
        assert!(on(&h, "Automatic") && on(&h, "Rows") && !on(&h, "Edge walk"));
        let gap = |h: &Harness<'_, Studio>| h.query_all_by_role(Role::Label)
            .any(|n| n.accesskit_node().value().as_deref() == Some("Row gap"));
        assert!(gap(&h));
        let undo = h.state().ed.undo.len();
        click(&mut h, "Edge walk");
        assert_eq!(asked(&h, 0), (None, Some(WALK | ROWS)), "compact {compact}");
        assert_eq!(h.state().ed.undo.len(), undo + 1);
        assert!(!on(&h, "Automatic"));
        click(&mut h, "Rows");
        assert!(!gap(&h), "edge walk alone has no row gap");
        click(&mut h, "Edge walk");
        assert_eq!(asked(&h, 0), (None, Some(0)), "none");
        click(&mut h, "Automatic");
        assert_eq!(asked(&h, 0), (None, None));
        // Off, as a file can say it: no part's on, and one turns it on.
        h.state_mut().ed.doc.shapes[0].params.underlay = Some(false);
        h.run_steps(6);
        assert!(!on(&h, "Automatic") && !on(&h, "Rows"));
        click(&mut h, "Rows");
        assert_eq!(asked(&h, 0), (None, Some(ROWS)));
        h.key_press(egui::Key::Escape);
        h.run_steps(6);
        // Two, with different ones: Automatic is for both.
        h.state_mut().ed.doc.shapes[1].params.fill_underlay = Some(WALK);
        let doc = h.state().ed.doc.clone();
        h.state_mut().ed.stable = doc;
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(10);
        menu(&mut h, theme::MIXED);
        click(&mut h, "Automatic");
        assert_eq!((asked(&h, 0).1, asked(&h, 1).1), (None, None), "compact {compact}");
    }
}

#[test]
fn the_stitch_types_fit_in_one_row_at_the_default_width() {
    use egui_kittest::kittest::NodeT;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 820.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.run_steps(3);
    let top = |h: &Harness<'_, Studio>, label: &str| {
        h.get_by_label(label)
            .accesskit_node()
            .bounding_box()
            .unwrap()
            .y0
    };
    // (The last ones under "…", which is in the row too.)
    assert_eq!(top(&h, "Fill"), top(&h, "More Stitch Types"), "one row");
    assert!(h.query_by_label("Pattern Fill").is_none());
}

#[test]
fn stitch_types_that_dont_fit_are_behind_more() {
    use egui_kittest::kittest::NodeT;
    let mut h = Harness::builder()
        .with_size(Vec2::new(240.0, 200.0))
        .build_ui(|ui| { crate::widgets::stitch_type_guide(ui, true, &mut Vec::new()); });
    h.run_steps(2);
    // One row: the first ones, then "…"; the last ones behind it.
    assert!(h.query_by_label("Pattern Fill").is_none());
    let row = |h: &Harness<'_>, l: &str| h.get_by_label(l).accesskit_node().bounding_box().unwrap().y0;
    assert_eq!(row(&h, "Fill"), row(&h, "More Stitch Types"));
    h.get_by_label("More Stitch Types").click();
    h.run_steps(2);
    assert!(h.query_by_label("Pattern Fill").is_some(), "all of them");
    h.get_by_label("Fewer Stitch Types").click();
    h.run_steps(2);
    assert!(h.query_by_label("Pattern Fill").is_none());
}

/// With them all showing, a stitch type dragged along the row moves
/// there (and the order is every stitch type, kept for the whole app).
#[test]
fn a_stitch_type_dragged_along_the_row_moves() {
    let mut order: Vec<Kind> = Vec::new();
    let mut h = Harness::builder()
        .with_size(Vec2::new(600.0, 200.0))
        .build_ui_state(
            |ui, order: &mut Vec<Kind>| {
                crate::widgets::stitch_type_guide(ui, true, order);
            },
            std::mem::take(&mut order),
        );
    h.run_steps(2);
    let at = |h: &Harness<'_, Vec<Kind>>, l: &str| h.get_by_label(l).rect().center();
    let (from, to) = (at(&h, "Pattern Fill"), at(&h, "Fill") - Vec2::new(10.0, 0.0));
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(1);
    for k in 1..=8 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(2);
    let order = h.state();
    assert_eq!(order.first(), Some(&Kind::Motif), "{order:?}");
    assert_eq!(order.len(), crate::widgets::ALL_KINDS.len(), "every stitch type");
    assert!(at(&h, "Pattern Fill").x < at(&h, "Fill").x);
}

#[test]
fn with_auto_adjust_off_every_stitch_type_shows() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(240.0, 200.0))
        .build_ui(|ui| { crate::widgets::stitch_type_guide(ui, false, &mut Vec::new()); });
    h.run_steps(2);
    assert!(h.query_by_label("Pattern Fill").is_some(), "on another row");
    assert!(h.query_by_label("More Stitch Types").is_none());
}
