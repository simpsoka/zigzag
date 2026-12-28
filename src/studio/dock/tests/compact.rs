use super::*;

#[test]
fn document_menus_align_in_both_layouts() {
    use egui::accesskit::Role;
    let mut h = compact_harness(PanelId::Document, three_squares());
    for compact in [false, true] {
        h.state_mut().prefs.compact = compact;
        h.run_steps(10);
        let field = |name| h.get_by_role_and_label(Role::ComboBox, name).rect().x_range();
        assert_eq!(field("Machine"), field("Fabric"), "compact={compact}");
        assert_eq!(field("Hoop"), field("Fabric"), "compact={compact}");
    }
}

/// In a narrow panel a setting is one line, its name beside it, its
/// menu's text short; and a number is text until it's clicked.
#[test]
fn a_narrow_panels_settings_are_one_line_each() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = compact_harness(PanelId::Document, three_squares());
    h.state_mut().prefs.set_fold("more-document", true);
    h.run_steps(5);
    for (name, value) in [("Fabric", "Standard"), ("Hoop", "100 × 100 mm")] {
        let label = h
            .query_all_by_role(egui::accesskit::Role::Label)
            .find(|n| n.accesskit_node().value().as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no {name}"))
            .rect();
        let menu = h
            .query_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some(value))
            .unwrap_or_else(|| panic!("no {value}"))
            .rect();
        assert!((label.center().y - menu.center().y).abs() < 3.0, "{name}: {label:?} {menu:?}");
        assert!(label.right() <= menu.left(), "{name}: {label:?} {menu:?}");
    }
    // The checkboxes are together under a heading, set in from it.
    let heading = h
        .query_all_by_role(egui::accesskit::Role::Label)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Sewing"))
        .unwrap()
        .rect();
    let boxes = ["Remove overlaps", "Cap order", "Sew over fill"].map(|n| h.get_by_label(n).rect());
    for b in boxes {
        assert!(b.top() >= heading.bottom() - 1.0, "{heading:?} {b:?}");
        assert_eq!(b.left(), boxes[0].left());
        assert!(b.left() > heading.left() + 4.0, "{heading:?} {b:?}");
    }
    // One on its own, there without More for being changed, is a row
    // like the others, by its own name.
    h.state_mut().prefs.set_fold("more-document", false);
    h.state_mut().ed.doc.settings.over_sewn = true;
    h.run_steps(5);
    let said = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_role(egui::accesskit::Role::Label)
            .find(|n| n.accesskit_node().value().as_deref() == Some(name))
            .map(|n| n.rect())
    };
    let b = h.get_by_label("Sew over fill").rect();
    assert!(said(&h, "Sewing").is_none());
    let travel = said(&h, "Travel").unwrap();
    assert!((travel.center().y - b.center().y).abs() < 3.0, "{travel:?} {b:?}");
    assert!(travel.right() <= b.left(), "{travel:?} {b:?}");
    // With another, they're under the heading again.
    h.state_mut().ed.doc.settings.hat_order = true;
    h.run_steps(5);
    assert!(said(&h, "Sewing").is_some() && said(&h, "Travel").is_none());

    assert_eq!(before_note("Standard (twill, denim, patches)"), "Standard");
    assert_eq!(before_note("70 × 70 mm · Skitch small frame"), "70 × 70 mm");
    assert_eq!(before_note("100 × 120 mm"), "100 × 120 mm");

    let mut h = compact_harness(PanelId::Transform, three_squares());
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    let rect = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::SpinButton)
            .map(|n| n.rect())
    };
    let (w, high) = (rect(&h, "W").unwrap(), rect(&h, "H").unwrap());
    assert!((w.center().y - high.center().y).abs() < 1.0, "{w:?} {high:?}");
    // Over one another, they start together.
    let (x, y) = (rect(&h, "X").unwrap(), rect(&h, "Y").unwrap());
    assert!((x.left() - w.left()).abs() < 1.0, "{x:?} {w:?}");
    assert!((y.left() - high.left()).abs() < 1.0, "{y:?} {high:?}");
    let at = w.center();
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
    // (Clicked, the whole of it's selected: typing replaces it.)
    h.event(egui::Event::Text("20".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    let b = crate::app::shape_bounds(&h.state().ed.doc.shapes[0]);
    assert!((b.width() - 200.0).abs() < 1.0, "typed: {}", b.width());
}

/// A stitch setting's "mm" is left off in a narrow panel only while
/// the status bar says mm too: they aren't in its inches.
#[test]
fn a_narrow_panel_leaves_off_the_status_bars_unit_and_no_other() {
    use crate::units::{Unit, current, set_current};
    let was = current();
    // (By the panel's width, in either layout.)
    for compact in [false, true] {
        for (w, bar, mm) in [
            (180.0, Unit::Mm, ""),
            (180.0, Unit::In, " mm"),
            (246.0, Unit::Mm, ""),
            (280.0, Unit::Mm, " mm"),
        ] {
            let mut h = Harness::builder().with_size(Vec2::new(400.0, 100.0)).build_ui(move |ui| {
                set_current(bar);
                theme::set_compact(ui.ctx(), compact);
                theme::fitted(ui, w, |ui| {
                    assert_eq!(theme::unit(ui, " mm"), mm, "{compact} {w} {bar:?}");
                    assert_eq!(theme::unit(ui, "°"), "°");
                });
                // (Nothing's cut down outside a panel.)
                assert!(!theme::snug(ui) && !theme::narrow(ui));
            });
            h.run_steps(1);
        }
    }
    set_current(was);
}

/// In the Compact layout a panel starts with what most designs need,
/// whatever Settings says. The rest is under More, but for what's
/// been changed, and it's kept open or shut. More isn't scrolled
/// away, and the Stitch panel has room for what it opens.
#[test]
fn compact_panels_keep_what_few_designs_need_under_show_more() {
    use egui_kittest::kittest::Queryable;
    // Text: its Lettering panel.
    let mut h = compact_harness(PanelId::Lettering, zigzag::document::Document::empty());
    let r = h
        .state_mut()
        .run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
    assert!(!r.is_error);
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    let label = |h: &Harness<'_, Studio>, name: &str| {
        use egui_kittest::kittest::NodeT;
        h.query_all_by_role(egui::accesskit::Role::Label)
            .filter(|n| n.accesskit_node().value().as_deref() == Some(name))
            .count()
    };
    let rare = ["Tracking", "Kern", "Align"];
    for name in ["Font", "Height"] {
        assert_eq!(label(&h, name), 1, "{name}");
    }
    // (Its stitch type is the Stitch panel's, as any object's is.)
    assert_eq!(label(&h, "Stitch") + label(&h, "Baseline") + label(&h, "Scale"), 0);
    assert!(rare.iter().all(|n| label(&h, n) == 0));
    h.get_by_label("More").click();
    h.run_steps(5);
    assert!(h.state().prefs.fold_open("more-lettering", false), "kept");
    for name in rare {
        assert_eq!(label(&h, name), 1, "{name}");
    }
    h.get_by_label("Less").click();
    h.run_steps(5);
    assert!(rare.iter().all(|n| label(&h, n) == 0));
    // One that's been changed shows all the same.
    let mut spec = h.state().ed.doc.lettering(0).expect("text");
    spec.spacing_mm = 1.5;
    h.state_mut().update_lettering(0, &spec).unwrap();
    h.run_steps(5);
    assert_eq!((label(&h, "Tracking"), label(&h, "Kern")), (1, 0));
    spec.arc_mm = 25.0;
    h.state_mut().update_lettering(0, &spec).unwrap();
    h.run_steps(5);
    assert_eq!((label(&h, "Baseline"), label(&h, "Radius")), (1, 1));

    // A satin, with more settings than the panel's height holds.
    let badge = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg");
    let svg = std::fs::read_to_string(badge).unwrap();
    let doc = zigzag::document::Document::from_svg(&svg, "t", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    let satin = (0..h.state().ed.doc.shapes.len())
        .find(|&i| h.state().ed.doc.shapes[i].params.kind == Some(Kind::Satin))
        .expect("a satin");
    let fill = (0..h.state().ed.doc.shapes.len())
        .find(|&i| h.state().ed.doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == Kind::Fill)
        .expect("a fill");
    h.state_mut().set_selection(&[fill]);
    h.run_steps(10);
    // Half of its stitch types, the one in use among them.
    let tile = |h: &Harness<'_, Studio>, name: &str| {
        use egui_kittest::kittest::NodeT;
        h.query_all_by_label(name)
            .any(|n| n.accesskit_node().role() == egui::accesskit::Role::Button && n.rect().height() > 50.0)
    };
    assert!(tile(&h, "Fill") && tile(&h, "Appliqué") && !tile(&h, "Tartan"));
    h.state_mut().set_kind_selected(Kind::Tartan);
    h.run_steps(5);
    assert!(tile(&h, "Fill") && tile(&h, "Tartan") && !tile(&h, "Appliqué"));
    h.state_mut().set_kind_selected(Kind::Fill);
    h.run_steps(10);
    let foot = |h: &Harness<'_, Studio>| h.get_by_label("Stitch panel height").rect().bottom();
    let shut = foot(&h);
    h.state_mut().set_selection(&[satin]);
    h.run_steps(10);
    assert!((foot(&h) - shut).abs() < 0.5, "one height: {} was {shut}", foot(&h));
    assert!(h.get_by_label("More").rect().bottom() <= shut);
    h.get_by_label("More").click();
    h.run_steps(10);
    let open = foot(&h);
    assert!(open > shut + 40.0, "room for more: {open}, {shut} before");
    let less = h.get_by_label("Less").rect();
    assert!(less.bottom() <= open && less.top() > open - 45.0, "{less:?} in {open}");
    h.get_by_label("Less").click();
    h.run_steps(10);
    assert!((foot(&h) - shut).abs() < 0.5, "as it was: {} not {shut}", foot(&h));

    // Two objects: what's done to their shapes, and flipping them.
    let mut h = compact_harness(PanelId::Transform, three_squares());
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    let more = ["Flip Horizontal", "Unite"];
    // (In the panel: the bar on the canvas has some of them too.)
    let there = |h: &Harness<'_, Studio>, name: &str| {
        let dock = h.state().ws.canvas_rect.max.x;
        h.query_all_by_label(name).filter(|n| n.rect().left() > dock).count()
    };
    assert_eq!(there(&h, "Center in Hoop"), 1);
    assert!(more.iter().all(|n| there(&h, n) == 0));
    h.get_by_label("More").click();
    h.run_steps(5);
    assert!(more.iter().all(|n| there(&h, n) == 1));
    assert_eq!(there(&h, "Center in Hoop"), 1);
}

/// Any panel's menu has the Compact layout, for them all.
#[test]
fn a_panels_menu_turns_the_compact_layout_on_and_off() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Document, three_squares());
    for on in [false, true] {
        h.get_by_label("Document menu").click();
        h.run_steps(5);
        h.get_by_label("Compact Layout").click();
        h.run_steps(5);
        assert_eq!(h.state().prefs.compact, on);
        assert!(h.query_by_label("Compact Layout").is_none(), "the menu's closed");
    }
}

/// In the Compact layout (a small window: an 11-inch iPad at 125%,
/// 968 × 667) the right dock keeps to its narrowest, two rows of stitch
/// types wide, whatever is selected: its panels stack and wrap to fit.
/// One harness throughout, since a dock that's widened stays wide.
#[test]
fn in_the_compact_layout_the_right_dock_stays_at_its_narrowest() {
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut s = Studio::with_file(Some(path), None);
    s.prefs.compact = true;
    s.set_selection(&[]);
    // Every setting showing: the most there can be to fit.
    s.prefs.advanced = true;
    for panel in ["stitch", "document", "lettering", "transform"] {
        s.prefs.set_fold(&format!("more-{panel}"), true);
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(968.0, 667.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.run_steps(4);
    // The dock starts 8 points past where the canvas ends, and nothing
    // in it runs past the window's edge (which would be cut off).
    let width = |h: &Harness<'_, Studio>| {
        use egui_kittest::kittest::{NodeT, Queryable};
        let dock = h.state().ws.canvas_rect.max.x + 8.0;
        for n in h.query_all(egui_kittest::kittest::By::new()) {
            let n = n.accesskit_node();
            let Some(b) = n.bounding_box() else { continue };
            // (What's past the edge makes the dock as wide as it would
            // need to be.)
            if b.x0 as f32 >= dock && b.x1 as f32 > 968.5 {
                return b.x1 as f32 - dock;
            }
        }
        968.0 - dock
    };
    let most = crate::app::RIGHT_DOCK_NARROWEST + 4.0;
    assert!(width(&h) <= most, "nothing selected: {:.0} wide", width(&h));
    // Lettering too.
    let r = h
        .state_mut()
        .run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
    assert!(!r.is_error);
    for i in 0..h.state().ed.doc.shapes.len() {
        h.state_mut().set_selection(&[i]);
        h.run_steps(3);
        let name = h.state().ed.names[i].clone();
        assert!(width(&h) <= most, "{name} selected: {:.0} wide", width(&h));
        // Each stitch type it can take, with its own settings.
        for k in crate::widgets::allowed_kinds(&h.state().ed.doc.shapes[i]) {
            h.state_mut().set_kind_selected(k);
            h.run_steps(3);
            assert!(width(&h) <= most, "{name} as {k:?}: {:.0} wide", width(&h));
        }
    }
    // Two at once.
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(3);
    assert!(width(&h) <= most, "two selected: {:.0} wide", width(&h));
    // And the bars are the compact ones.
    assert_eq!(crate::chrome::bars(&h.ctx), crate::chrome::Bars::COMPACT);
}

#[test]
fn a_forms_rows_are_one_line_each_in_a_flyout() {
    use egui_kittest::kittest::NodeT;
    // The Stitch panel in a flyout (narrower than the dock), a satin
    // selected: Underlay's checkboxes, too many for a line, are a menu.
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    let mut s = Studio::with_file(Some(badge), Some(2));
    s.prefs.advanced = true;
    s.dock.iconic = [false, true];
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 900.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.run_steps(3);
    panel_button(&h, "Stitch").click();
    h.run_steps(3);
    let menu = |value: &str| {
        h.query_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some(value))
            .map(|n| n.rect())
    };
    assert!(h.query_by_label("Center").is_none(), "in the menu");
    let underlay = menu("Automatic").expect("Underlay's menu");
    let pull = h.get_by_role_and_label(egui::accesskit::Role::Slider, "Pull comp.").rect();
    let gap = underlay.top() - pull.bottom();
    assert!((0.0..16.0).contains(&gap), "Underlay just under Pull: {pull:?} {underlay:?}");
    // The Sewing row's Start and End menus, side by side on its line.
    let sewing = |value: &str| {
        h.query_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some(value))
            .and_then(|n| n.accesskit_node().bounding_box())
            .unwrap_or_else(|| panic!("{value}"))
    };
    let (start, end) = (sewing("Start"), sewing("End"));
    let mid = |r: egui::accesskit::Rect| (r.y0 + r.y1) / 2.0;
    assert!(
        (mid(start) - mid(end)).abs() < 1.0 && end.x0 > start.x1,
        "Start, then End beside it: {start:?} {end:?}"
    );
}

/// In the Compact layout, a panel floating or opened from its icon is
/// as narrow as the dock's, its settings one line each and fitted.
#[test]
fn a_panel_out_of_the_docks_is_compact_too() {
    use egui_kittest::kittest::NodeT;
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    for (id, title) in [
        (PanelId::Stitch, "Stitch"),
        (PanelId::Objects, "Layers"),
        (PanelId::Transform, "Transform"),
        (PanelId::Document, "Document"),
        (PanelId::Threads, "Threads"),
    ] {
        for flyout in [false, true] {
            let mut widths = Vec::new();
            for compact in [false, true] {
                let mut s = Studio::with_file(Some(badge.clone()), Some(1));
                s.prefs.compact = compact;
                s.dock.tab_of = [None; N];
                if flyout {
                    s.dock.iconic = [false, true];
                    s.dock.place[id.index()] = Place::Right;
                } else {
                    s.dock.place[id.index()] = Place::Float;
                }
                let mut h = Harness::builder()
                    .with_size(Vec2::new(1180.0, 900.0))
                    .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
                h.run_steps(3);
                if flyout {
                    h.state_mut().dock_ui.flyout = Some(id);
                }
                h.run_steps(6);
                let b = h
                    .query_all_by_label(&format!("{title} panel"))
                    .next()
                    .unwrap_or_else(|| panic!("no {title}"))
                    .accesskit_node()
                    .bounding_box()
                    .unwrap();
                widths.push((b.x1 - b.x0) as f32);
            }
            let most = crate::app::RIGHT_DOCK_NARROWEST + 2.0;
            assert!(widths[0] > 250.0 && widths[1] <= most, "{title}, {flyout}: {widths:?}");
        }
    }
    // A float's settings are the narrow dock's: numbers as text, no mm.
    let mut s = Studio::with_file(Some(badge), Some(1));
    s.prefs.compact = true;
    s.dock.place[PanelId::Stitch.index()] = Place::Float;
    assert_eq!(s.window_w(PanelId::Agent), float_w(PanelId::Agent));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 900.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.run_steps(8);
    let with_unit = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .filter(|n| n.rect().left() < h.state().ws.canvas_rect.max.x)
        .filter_map(|n| n.accesskit_node().value())
        .filter(|v| v.ends_with(" mm"))
        .count();
    assert_eq!(with_unit, 0);
}
