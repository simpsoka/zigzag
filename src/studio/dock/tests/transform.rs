use super::*;

/// Transform's reference point is always on X and Y's line, and the
/// lock on W and H's, whatever the dock's width, the unit and the
/// numbers: none over another or past the panel's edge, and lined up
/// above each other. As one's typed in, too.
#[test]
fn the_hoop_and_flip_actions_have_distinct_rows() {
    let mut h = compact_harness(PanelId::Transform, three_squares());
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(8);
    let dock = h.state().ws.canvas_rect.right();
    let row = |label: &str| h.query_all_by_label(label)
        .find(|n| n.rect().left() > dock).map(|n| n.rect().center().y);
    assert_eq!(row("Duplicate"), None);
    assert_eq!(row("Flip Horizontal"), row("Flip Vertical"));
    assert_eq!(row("Center in Hoop"), row("Fit to Hoop"));
    assert!((row("Flip Horizontal").unwrap() - row("Fit to Hoop").unwrap()).abs() > 10.);
}

#[test]
fn transform_s_icons_are_never_on_a_line_of_their_own() {
    use crate::units::Unit;
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let doc = |x: i32, y: i32, w: i32, h: i32| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
                <rect id="one" x="{x}" y="{y}" width="{w}" height="{h}" fill="#c00000"/></svg>"##
        );
        zigzag::document::Document::from_svg(&svg, "t", None).unwrap()
    };
    // (The first as reported; the others as long as they come.)
    let was = crate::units::current();
    for (unit, at) in [
        (Unit::Mm, (8, 8, 84, 84)),
        (Unit::Mm, (-425, -425, 123, 234)),
        (Unit::In, (-425, -425, 123, 234)),
    ] {
        for compact in [false, true] {
            let mut h = compact_harness(PanelId::Transform, doc(at.0, at.1, at.2, at.3));
            h.state_mut().prefs.compact = compact;
            h.state_mut().dock.units = unit;
            crate::units::set_current(unit);
            h.state_mut().set_selection(&[0]);
            h.run_steps(10);
            let check = |h: &Harness<'_, Studio>, typing: bool| {
                let dock = h.state().ws.canvas_rect.max.x;
                let what = format!("{unit:?} {at:?}, {} wide, typing {typing}", 968.0 - dock);
                let place = |name: &str, role: Option<Role>| {
                    h.query_all_by_label(name)
                        .filter(|n| role.is_none_or(|r| n.accesskit_node().role() == r))
                        .map(|n| n.rect())
                        .find(|r| r.left() > dock)
                        .unwrap_or_else(|| panic!("{what}: no {name}"))
                };
                let spin = Some(Role::SpinButton);
                let lines =
                    [("X", "Y", "Reference point"), ("W", "H", "Keep proportions")];
                let mut columns = Vec::new();
                for (first, second, icon) in lines {
                    let (b, icon) = (place(second, spin), place(icon, None));
                    assert!((b.center().y - icon.center().y).abs() < 2.5, "{what}: {b:?} {icon:?}");
                    assert!(b.right() <= icon.left() + 0.5, "{what}: {b:?} {icon:?}");
                    assert!(icon.right() <= 956.5, "{what}: {icon:?}");
                    let a = place(first, spin);
                    assert!((a.center().y - b.center().y).abs() < 2.5, "{what}");
                    assert!(a.right() <= b.left() + 0.5, "{what}: {a:?} {b:?}");
                    columns.push((b.left(), icon.left()));
                    // (The row's label, where it has one.)
                    let label = if first == "X" { "Position" } else { "Size" };
                    let label = h
                        .query_all_by_role(Role::Label)
                        .filter(|n| n.accesskit_node().value().as_deref() == Some(label))
                        .map(|n| n.rect())
                        .find(|r| r.left() > dock);
                    if let Some(l) = label {
                        assert!((l.center().y - b.center().y).abs() < 1.5, "{what}: {l:?} {b:?}");
                    }
                }
                // (Rotate's angle is level with its arrows as well.)
                let angle = place("Rotation angle", spin).center().y;
                let arrow = place("Rotate Left 90°", None).center().y;
                assert!((angle - arrow).abs() < 1.5, "{what}: {angle} {arrow}");
                assert!((columns[0].0 - columns[1].0).abs() < 1.0, "{what}: {columns:?}");
                assert!((columns[0].1 - columns[1].1).abs() < 1.0, "{what}: {columns:?}");
            };
            // (As the dock starts, there's room for the unit.)
            if !compact && unit == Unit::Mm && at.0 == 8 {
                let w = h
                    .query_all_by_label("W")
                    .filter_map(|n| n.accesskit_node().value())
                    .next()
                    .unwrap();
                assert_eq!(w, "W 84.0 mm");
            }
            // From as wide as the dock goes to as narrow.
            let edge = |h: &Harness<'_, Studio>| Pos2::new(h.state().ws.canvas_rect.max.x + 1.0, 400.0);
            let at_edge = edge(&h);
            drag(&mut h, at_edge, at_edge - Vec2::new(400.0, 0.0));
            h.run_steps(4);
            let widest = 968.0 - h.state().ws.canvas_rect.max.x;
            assert!(widest > 400.0, "{widest}");
            // (One drag, 3 points at a time, each as it's drawn.)
            let mut widths = std::collections::BTreeSet::new();
            let mut to = edge(&h);
            h.hover_at(to);
            h.run_steps(2);
            h.drag_at(to);
            h.run_steps(2);
            for _ in 0..110 {
                to.x += 3.0;
                h.hover_at(to);
                h.run_steps(3);
                check(&h, false);
                widths.insert((968.0 - h.state().ws.canvas_rect.max.x) as i32);
            }
            h.drop_at(to);
            h.run_steps(4);
            check(&h, false);
            let narrowest = *widths.first().unwrap();
            assert!(narrowest < 205 && widths.len() > 60, "{widths:?}");
            // X being typed in, with more than fits, at a few widths.
            for out in [0.0, 60.0, 50.0, 60.0] {
                if out > 0.0 {
                    let at_edge = edge(&h);
                    drag(&mut h, at_edge, at_edge - Vec2::new(out, 0.0));
                }
                h.run_steps(3);
                let dock = h.state().ws.canvas_rect.max.x;
                let x = h
                    .query_all_by_label("X")
                    .filter(|n| n.accesskit_node().role() == Role::SpinButton)
                    .map(|n| n.rect().center())
                    .find(|c| c.x > dock)
                    .unwrap();
                drag(&mut h, x, x);
                h.event(egui::Event::Text("-123.456789".into()));
                h.run_steps(3);
                check(&h, true);
                // (Which lets go of the object too.)
                h.key_press(egui::Key::Escape);
                h.run_steps(4);
                h.state_mut().set_selection(&[0]);
                h.run_steps(6);
                check(&h, false);
            }
        }
    }
    crate::units::set_current(was);
}

#[test]
fn transform_s_rows_stay_on_one_line_in_a_window() {
    use egui_kittest::kittest::NodeT;
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    for flyout in [false, true] {
        let mut s = Studio::with_file(Some(badge.clone()), Some(0));
        if flyout {
            s.dock.iconic = [false, true];
        } else {
            s.dock.place[PanelId::Transform.index()] = Place::Float;
        }
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        if flyout {
            h.get_by_label("Transform").click();
        }
        h.run_steps(4);
        let mid = |label: &str| {
            let b = h
                .get_by_label(label)
                .accesskit_node()
                .bounding_box()
                .unwrap();
            (b.y0 + b.y1) / 2.0
        };
        for (field, beside) in [("Y", "Reference point"), ("H", "Keep proportions")] {
            assert!(
                (mid(field) - mid(beside)).abs() < 4.0,
                "{beside} beside {field} (flyout {flyout})"
            );
        }
    }
}
