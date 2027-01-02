use super::*;

/// A fill's Row Shape menu is past its Angle's value, on its line and
/// in the panel: as narrow as it goes, at its widest value, and with
/// the panel no wider for it. The bar starts where the others do.
#[test]
fn the_row_shape_menu_fits_beside_the_angle() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    for narrower in [0.0, 25.0, 35.0, 60.0, 90.0, 150.0] {
        let mut h = compact_harness(PanelId::Stitch, three_squares());
        h.state_mut().prefs.compact = false;
        h.state_mut().ed.doc.shapes[0].params.angle = Some(-90.0);
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        if narrower > 0.0 {
            let edge = Pos2::new(h.state().ws.canvas_rect.max.x + 1.0, 400.0);
            drag(&mut h, edge, edge + Vec2::new(narrower, 0.0));
            h.run_steps(10);
        }
        let dock = h.state().ws.canvas_rect.max.x;
        let bar = |h: &Harness<'_, Studio>, name: &str| {
            h.query_all_by_label(name)
                .filter(|n| n.accesskit_node().role() == Role::Slider)
                .map(|n| n.rect())
                .find(|r| r.left() > dock)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        let (angle, spacing) = (bar(&h, "Angle"), bar(&h, "Spacing"));
        // (Shorter where there's no room for the menu.)
        assert!(angle.width() >= 24.0 && angle.width() <= spacing.width() + 1.0, "{angle:?} {spacing:?}");
        assert!((angle.left() - spacing.left()).abs() < 1.0);
        let value = h
            .query_all_by_role(Role::SpinButton)
            .map(|n| n.rect())
            .find(|r| (r.center().y - angle.center().y).abs() < 3.0 && r.left() > angle.right())
            .expect("its value");
        let menu = h.get_by_role_and_label(Role::ComboBox, "Row Shape").rect();
        // (As far from it as it is from the bar, however short the
        // value is; in a narrow panel, where it has no box, at its
        // widest. The menu stays where it is.)
        let gap = value.left() - angle.right();
        assert!((menu.left() - value.right() - gap).abs() < 1.0, "{narrower}: {angle:?} {value:?} {menu:?}");
        let boxed = value.width() > 35.0;
        for now in [0.0, 45.0] {
            h.state_mut().ed.doc.shapes[0].params.angle = Some(now);
            h.run_steps(4);
            assert_eq!(h.get_by_role_and_label(Role::ComboBox, "Row Shape").rect(), menu, "{narrower}: {now}");
            let shorter = h
                .query_all_by_role(Role::SpinButton)
                .map(|n| n.rect())
                .find(|r| (r.center().y - angle.center().y).abs() < 3.0 && r.left() > angle.right())
                .expect("its value");
            assert!(!boxed || (shorter.width() - value.width()).abs() < 0.5, "{narrower}: {now}: {shorter:?} {value:?}");
        }
        assert!(boxed || narrower >= 60.0, "{narrower}: {value:?}");
        // (No more than a little into the panel's margin, 12 wide.)
        assert!(menu.right() <= 960.0, "{narrower}: {menu:?}");
        assert!((menu.center().y - angle.center().y).abs() < 2.0, "on the same line");
        assert_eq!(h.state().ws.canvas_rect.max.x, dock);
    }
}

#[test]
fn follow_shape_lays_a_fills_line_down_its_middle_and_straight_takes_it_away() {
    use zigzag::geom::P;
    // A bow 14 mm wide, round 140° of a circle 30 mm in radius.
    let mut doc = wide_satin_stroke();
    doc.shapes[0].params.kind = Some(Kind::Fill);
    // (No underlay: its rows run across the top ones.)
    doc.shapes[0].params.underlay = Some(false);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    assert_eq!(rows_now(&mut h), "Straight", "no line yet");
    choose_rows(&mut h, "Follow Shape");
    assert_eq!(rows_now(&mut h), "Follow Shape");
    let s = h.state();
    assert_eq!(s.ed.undo.len(), 1, "one step to undo");
    let line = zigzag::design::fill_line(&s.ed.doc.shapes[0]).expect("a line down its middle");
    // Down the middle: 30 mm from the bow's centre, all the way.
    // (Design units are laid out from the artwork's middle: the bow's
    // centre is under the top of it by its outer radius.)
    let b = crate::app::shape_bounds(&s.ed.doc.shapes[0]);
    let centre = P::new(b.center().x, b.min.y + 370.0);
    for q in &line {
        let r = q.dist(centre);
        assert!((r - 300.0).abs() < 12.0, "{q:?} is {r:.0} out");
    }
    let reach = line[0].dist(line[line.len() - 1]);
    assert!(reach > 450.0, "from one end to the other: {reach:.0}");
    let kept = s.ed.doc.shapes[0].params.guide.as_ref().unwrap().len();
    assert!(kept <= 6, "a path of few points: {kept}");
    assert!(s.ws.status.contains("follow"), "{}", s.ws.status);
    // Its rows go round with it: a stitch in the middle of the bow
    // runs across the way out from the centre.
    for _ in 0..400 {
        h.run_steps(1);
        if !h.state().ed.dirty && !h.state().ed.planner.pending {
            break;
        }
    }
    h.run_steps(5);
    let stitches: Vec<P> =
        h.state().ed.design.blocks.iter().flat_map(|b| b.runs.iter()).flat_map(|r| r.pts.iter().copied()).collect();
    let (mut round, mut all) = (0, 0);
    for w in stitches.windows(2) {
        let (d, mid) = (w[1] - w[0], w[0].lerp(w[1], 0.5) - centre);
        if d.len() > 20.0 && (mid.len() - 300.0).abs() < 40.0 {
            all += 1;
            round += usize::from(d.norm().dot(mid.norm()).abs() < 0.3);
        }
    }
    assert!(all > 200 && round * 10 > all * 9, "{round} of {all} stitches go round");

    choose_rows(&mut h, "Straight");
    assert_eq!(h.state().ed.doc.shapes[0].params.guide, None);
    assert_eq!(rows_now(&mut h), "Straight");
}

#[test]
fn fill_texture_preset_changes_all_selected_shapes_and_keeps_their_angles() {
    use egui_kittest::kittest::Queryable;
    use zigzag::stitch::fill::Texture;
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="30mm" viewBox="0 0 70 30">
            <rect id="one" x="5" y="3" width="25" height="22"/>
            <rect id="two" x="40" y="3" width="25" height="22"/></svg>"#;
    let mut doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    doc.shapes[0].params.set_fill_texture(Texture::FUR);
    doc.shapes[1].params.angle = Some(25.0);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    use egui::accesskit::Role;
    assert!(h.query_by_label("Stagger").is_none());
    h.get_by_role_and_label(Role::ComboBox, "Fill Style").click();
    h.run_steps(5);
    for style in ["Tatami", "Natural", "Fur", "Thread Painting"] {
        h.get_by_label(style);
    }
    h.get_by_label("Fur").click();
    h.run_steps(5);
    let shapes = &h.state().ed.doc.shapes;
    assert!(shapes.iter().all(|s| s.params.fill_texture() == Texture::FUR));
    assert_eq!(shapes[1].params.angle, Some(25.0));
    assert!(h.query_by_label("Stagger").is_none());
    h.get_by_label("Show fill settings").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Slider, "Stagger");
    h.get_by_role_and_label(Role::ComboBox, "Edges");
    h.get_by_label("Outside").scroll_to_me();
    h.run_steps(5);
    h.get_by_label("Outside").click();
    h.run_steps(4);
    h.get_by_label("Hide fill settings").click();
    h.run_steps(4);
    assert!(h.query_by_label("Edges").is_none());
    let outside = Texture { position: zigzag::stitch::fill::FeatherPosition::Outside, ..Texture::FUR };
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.fill_texture() == outside));
    h.get_by_label("Show fill settings").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::ComboBox, "Fill Style").click();
    h.run_steps(4);
    h.get_by_label("Tatami").click();
    h.run_steps(4);
    assert!(h.query_by_label("Stagger").is_none());
    h.get_by_label("Show fill settings").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Slider, "Stagger");
    assert!(h.query_by_label("Edges").is_none());
    assert!(h.query_by_label("Outside").is_none());
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.fill_texture() == Texture::STANDARD));
}

#[test]
fn fill_style_frame_leaves_space_above_and_below_the_settings() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use zigzag::stitch::fill::Texture;

    for (compact, texture) in [
        (false, Texture::FUR),
        (false, Texture::STANDARD),
        (true, Texture::FUR),
    ] {
        let mut doc = three_squares();
        doc.shapes[0].params.set_fill_texture(texture);
        // (Set, so its row is always there under the style's.)
        doc.shapes[0].params.len = Some(2.5);
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0]);
        h.run_steps(5);
        h.get_by_label("Show fill settings").click();
        h.run_steps(4);

        let menu = h.get_by_role_and_label(Role::ComboBox, "Fill Style").rect();
        let spacing = h.get_by_role_and_label(Role::Slider, "Spacing").rect();
        assert_eq!(menu.x_range(), spacing.x_range(), "compact={compact}");
        let options = h.get_by_label("Hide fill settings").rect();
        assert!(options.width() > options.height() && options.left() > menu.right());
        let first = h.get_by_role_and_label(Role::Slider, "Stagger").rect();
        let last = if texture == Texture::FUR {
            h.get_by_label("Position").rect()
        } else {
            h.get_by_role_and_label(Role::Slider, "Feather").rect()
        };
        let next = h.get_by_role_and_label(Role::Slider, "Length").rect();
        let gap = if compact { theme::space::XS } else { theme::space::S };
        let is_frame = |s: &egui::Shape| matches!(s, egui::Shape::Rect(r)
            if r.stroke.width > 0.0 && r.fill == Color32::TRANSPARENT
                && r.rect.top() >= menu.bottom() + gap - 0.5
                && r.rect.shrink(7.0).contains_rect(first.union(last))
                && r.rect.bottom() + gap <= next.top() + 0.5);
        assert!(first.left() > menu.left(), "{compact} {texture:?} {first:?} {menu:?}");
        assert!(h.output().shapes.iter().any(|s| is_frame(&s.shape)), "{compact} {texture:?}");
        assert!(h.output().shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "Randomness" && !t.galley.elided
        )), "full label in compact={compact}");
        h.get_by_label("Hide fill settings").click();
        h.run_steps(4);
        assert!(!h.output().shapes.iter().any(|s| is_frame(&s.shape)));
    }
}

#[test]
fn compact_has_the_row_shape_menu_among_the_basic_settings() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <rect id="banner" x="20" y="40" width="60" height="20" fill="#c00000"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    assert!(h.query_by_label("More").is_some(), "the advanced ones folded away");
    choose_rows(&mut h, "Arc");
    assert_eq!(h.state().ed.doc.row_shape(0).map(|r| r.0), Some(zigzag::document::RowShape::Arc));
    assert_eq!(rows_now(&mut h), "Arc");
}

#[test]
fn setting_the_angle_in_the_panel_turns_the_line_and_keeps_it() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <rect id="banner" x="20" y="40" width="60" height="20" fill="#c00000"/></svg>"##;
    let mut doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    doc.shapes[0].params.angle = Some(0.0);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    choose_rows(&mut h, "Peak");
    // The angle slider dragged.
    let bar = h.get_by_role_and_label(egui::accesskit::Role::Slider, "Angle").rect();
    let c = bar.center();
    h.hover_at(c);
    h.run_steps(1);
    h.drag_at(c);
    h.run_steps(1);
    for k in 1..=6 {
        h.hover_at(c + Vec2::new(5.0 * k as f32, 0.0));
        h.run_steps(1);
    }
    h.drop_at(c + Vec2::new(30.0, 0.0));
    h.run_steps(5);
    let s = h.state();
    let angle = s.ed.doc.shapes[0].params.angle.unwrap();
    assert!(angle > 10.0, "{angle}");
    assert_eq!(s.ed.doc.row_shape(0), Some((zigzag::document::RowShape::Peak, false)), "laid again at {angle}°");
    assert_eq!(rows_now(&mut h), "Peak");
}

/// What the Stitch panel's Row Shape menu says it's set to, once
/// that's worked out.
fn rows_now(h: &mut Harness<'_, Studio>) -> String {
    use egui_kittest::kittest::{NodeT, Queryable};
    h.run_steps(1);
    for _ in 0..2000 {
        if h.state().dock_ui.laid_rows.finding.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.run_steps(1);
    }
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Row Shape")
        .accesskit_node()
        .value()
        .expect("what it's set to")
}

/// Choose `name` in the Stitch panel's Row Shape menu.
fn choose_rows(h: &mut Harness<'_, Studio>, name: &str) {
    use egui_kittest::kittest::Queryable;
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Row Shape").click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::MenuItem, name).click();
    h.run_steps(5);
}

#[test]
fn the_row_shape_menu_lays_peaks_and_waves_and_shows_which_is_laid() {
    use egui_kittest::kittest::{NodeT, Queryable};
    use zigzag::document::RowShape;
    // (Yarn couched in zigzag rows has the same menu.)
    for id in ["banner", "banner couching border=0 seq=zigzag"] {
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
                <rect id="{id}" x="20" y="40" width="60" height="20" fill="#c00000"/></svg>"##);
        let mut doc = zigzag::document::Document::from_svg(&svg, "t", None).unwrap();
        doc.shapes[0].params.angle = Some(0.0);
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = false;
        h.state_mut().set_selection(&[0]);
        h.run_steps(5);
        assert_eq!(rows_now(&mut h), "Straight");
        // Nothing to turn over yet.
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Row Shape").click();
        h.run_steps(4);
        let flip = h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "Flip");
        assert!(flip.accesskit_node().is_disabled());
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Row Shape").click();
        h.run_steps(4);
        for (label, shape, points) in [
            ("Peak", RowShape::Peak, 3),
            ("Wave", RowShape::Wave, 5),
            ("Arc", RowShape::Arc, 3),
        ] {
            choose_rows(&mut h, label);
            assert_eq!(h.state().ed.doc.shapes[0].params.guide.as_ref().map(|g| g.len()), Some(points));
            assert_eq!(h.state().ed.doc.row_shape(0), Some((shape, false)), "{label}");
            assert_eq!(rows_now(&mut h), label);
            choose_rows(&mut h, "Flip");
            assert_eq!(h.state().ed.doc.row_shape(0), Some((shape, true)), "{label} turned over");
            assert_eq!(rows_now(&mut h), label, "still {label}");
            let undo = h.state().ed.undo.len();
            choose_rows(&mut h, label);
            assert_eq!(h.state().ed.doc.row_shape(0), Some((shape, true)), "what it is already: no change");
            assert_eq!(h.state().ed.undo.len(), undo);
        }
        assert_eq!(h.state().ed.undo.len(), 6, "a step each");
        // A line bent by hand is none of them.
        h.state_mut()
            .structural(|d| {
                let mut line = zigzag::design::fill_line_path(&d.shapes[0]).unwrap();
                line.anchors[1].p.y -= 40.0;
                zigzag::design::set_fill_line(&mut d.shapes[0], Some(&line));
                Ok(())
            })
            .unwrap();
        h.run_steps(5);
        assert_eq!(rows_now(&mut h), "Custom Line");
    }
}

#[test]
fn the_row_shape_menu_is_for_every_fill_selected() {
    use zigzag::document::RowShape;
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    let rows = |h: &Harness<'_, Studio>| [0, 1, 2].map(|i| h.state().ed.doc.row_shape(i));
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    choose_rows(&mut h, "Peak");
    choose_rows(&mut h, "Flip");
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    assert_eq!(rows_now(&mut h), "Mixed");
    // The one that's a peak already stays as it is.
    choose_rows(&mut h, "Peak");
    assert_eq!(rows(&h), [Some((RowShape::Peak, true)), Some((RowShape::Peak, false)), None]);
    assert_eq!(rows_now(&mut h), "Peak");
    choose_rows(&mut h, "Flip");
    assert_eq!(rows(&h), [Some((RowShape::Peak, false)), Some((RowShape::Peak, true)), None]);
    // With only the second one's line, Straight takes it away too.
    h.state_mut().ed.doc.shapes[0].params.guide = None;
    h.run_steps(5);
    assert_eq!(rows_now(&mut h), "Mixed");
    choose_rows(&mut h, "Straight");
    assert_eq!(rows(&h), [None; 3]);
    assert_eq!(rows_now(&mut h), "Straight");
}

#[test]
fn arc_lays_a_fills_line_as_an_arc_and_flip_bends_it_the_other_way() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <rect id="banner" x="20" y="40" width="60" height="20" fill="#c00000"/></svg>"##;
    let mut doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    doc.shapes[0].params.angle = Some(0.0);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    // Its middle above its ends, up the canvas; then below them.
    let bulge = |s: &Studio| {
        let p = zigzag::design::fill_line_path(&s.ed.doc.shapes[0]).expect("a line");
        let [a, m, b] = [0, 1, 2].map(|k| p.anchors[k].p);
        zigzag::geom::cross(b - a, m - a).signum()
    };
    choose_rows(&mut h, "Arc");
    let s = h.state();
    assert_eq!(s.ed.undo.len(), 1, "one step to undo");
    assert_eq!(s.ed.doc.shapes[0].params.guide.as_ref().unwrap().len(), 3);
    assert_eq!(s.ed.doc.shapes[0].params.angle, Some(0.0));
    assert_eq!(bulge(s), -1.0);
    assert!(s.ws.status.contains("line"), "{}", s.ws.status);
    choose_rows(&mut h, "Flip");
    assert_eq!(h.state().ed.undo.len(), 2);
    assert_eq!(bulge(h.state()), 1.0);
    // Straight takes it away, as any line.
    choose_rows(&mut h, "Straight");
    assert_eq!(h.state().ed.doc.shapes[0].params.guide, None);
}

#[test]
fn a_contours_rows_are_what_the_panel_says() {
    use crate::commands::Action;
    use egui_kittest::kittest::{NodeT, Queryable};
    use zigzag::stitch::contour::{Follow, RingJoin, Rows};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40"><rect id="a_ripple_s=3" x="5" y="5" width="25" height="25" fill="#00d66c"/><rect id="b_contour_spiral" x="35" y="5" width="25" height="25" fill="#00d66c"/><path id="c" d="M5 35H50" stroke="#000" fill="none"/></svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "rows", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.state_mut().set_document(doc);
    h.state_mut().select_index(Some(0));
    h.run_steps(4);
    let of = |h: &Harness<'_, Studio>, i: usize| h.state().ed.doc.shapes[i].params.clone();
    let lit = |h: &Harness<'_, Studio>, l: &str| {
        h.query_all_by_label(l).any(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
            || n.accesskit_node().is_selected() == Some(true))
    };
    let pick = |h: &mut Harness<'_, Studio>, l: &str| {
        h.get_by_label(l).click();
        h.run_steps(3);
    };
    // An older design's ripple is a contour, its rows as they were.
    assert!(h.query_by_label("Ripple").is_none() && h.query_by_label("Solid").is_none());
    assert_eq!((of(&h, 0).kind, of(&h, 0).spacing), (Some(Kind::Contour), Some(3.0)));
    assert!(["Contour", "Shape", "Rings"].iter().all(|l| lit(&h, l)));
    // The rows most need are there, the spacing right under what they
    // follow; the rest is under "…", in the short panel too.
    let there = |h: &Harness<'_, Studio>, l: &str| h.query_all_by_label(l).next().is_some();
    let rest = ["Rows", "Corners", "Join", "At a point"];
    for advanced in [false, true] {
        h.state_mut().prefs.advanced = advanced;
        h.run_steps(3);
        assert!(["Layout", "Spacing", "Length", "Style"].iter().all(|l| there(&h, l)), "{advanced}");
        let top = |l: &str| h.query_all_by_label(l).map(|n| n.rect().top()).fold(f32::MAX, f32::min);
        assert!(top("Layout") < top("Spacing") && top("Spacing") < top("Length") && top("Length") < top("Style"));
        assert!(rest.iter().all(|l| !there(&h, l)), "{advanced}");
    }
    pick(&mut h, "Options");
    assert!(rest.iter().all(|l| there(&h, l)));
    assert!(lit(&h, "Even") && !there(&h, "Join at") && !there(&h, "Custom"));
    // In the narrow panel the "…" ends where the row of icons above does.
    let fits = |h: &Harness<'_, Studio>| h.get_by_label("Options").rect().right() <= h.get_by_label("Rays").rect().right() + 3.0;
    h.state_mut().prefs.compact = true;
    h.run_steps(4);
    assert!(fits(&h));
    h.state_mut().prefs.compact = false;
    h.run_steps(4);
    // Contour again from its key changes nothing.
    let undo = h.state().ed.undo.len();
    h.state_mut().run_action(Action::Kind(Kind::Contour));
    assert_eq!(h.state().ed.undo.len(), undo);
    // Rings are joined, spirals begin somewhere, and only what follows
    // the shape has rows of one sort or the other.
    pick(&mut h, "Cut");
    assert_eq!(of(&h, 0).rings, Some(RingJoin::Cut));
    pick(&mut h, "Flexible");
    assert_eq!(of(&h, 0).rows, Some(Rows::Flexible));
    // (Copies of the outline turn as it does.)
    assert!(!there(&h, "Corners"));
    pick(&mut h, "Spiral");
    assert_eq!((of(&h, 0).spiral, of(&h, 0).contour_follow()), (Some(true), Follow::Shape));
    assert!(h.query_by_label("Cut").is_none() && lit(&h, "Flexible"));
    assert!(of(&h, 0).contour_from_center());
    pick(&mut h, "Edge");
    assert!(!of(&h, 0).contour_from_center());
    pick(&mut h, "Circle");
    assert_eq!(of(&h, 0).follow, Some(Follow::Circle));
    assert!(h.query_by_label("Flexible").is_none());
    assert_eq!(of(&h, 0).spacing, Some(3.0));
    // Rays are neither rings nor a spiral, and leave which it was. Where
    // they start is a row of its own, with no "…" beside nothing.
    pick(&mut h, "Rays");
    assert_eq!((of(&h, 0).follow, of(&h, 0).spiral), (Some(Follow::Rays), Some(true)));
    assert!(["Rings", "Spiral", "Edge", "At a point"].iter().all(|l| h.query_by_label(l).is_none()));
    assert!(!there(&h, "Options") && !there(&h, "Style"));
    assert!(there(&h, "Center") && there(&h, "Place it"));
    pick(&mut h, "Circle");
    assert!(lit(&h, "Spiral"));
    // Echo rows have the same choices, a spiral of them beginning at
    // the holes or the edge.
    pick(&mut h, "Echo");
    assert_eq!((of(&h, 0).follow, of(&h, 0).spiral), (Some(Follow::Echo), Some(true)));
    assert!(lit(&h, "Spiral") && lit(&h, "Edge") && h.query_by_label("Center").is_none());
    pick(&mut h, "Holes");
    assert!(of(&h, 0).contour_from_center());
    assert!(h.query_by_label("Style").is_some() && lit(&h, "Flexible"));
    pick(&mut h, "Rings");
    assert!(lit(&h, "Cut"));
    // At a point: the outline's to be clicked, and choosing another says
    // no more of it.
    let joining = |h: &Harness<'_, Studio>| h.state().ws.view_tools.marker_pick == Some(crate::view_tools::Marker::Join);
    pick(&mut h, "At a point");
    assert!(joining(&h) && lit(&h, "At a point"));
    assert_eq!((of(&h, 0).contour_rings(), of(&h, 0).join_at), (RingJoin::Sewn, None));
    pick(&mut h, "Cut");
    assert!(!joining(&h) && lit(&h, "Cut"));
    pick(&mut h, "At a point");
    pick(&mut h, "Rays");
    assert!(!joining(&h));
    pick(&mut h, "Echo");
    h.state_mut().ed.doc.shapes[0].params.join_at = Some(0.25);
    h.run_steps(3);
    assert!(lit(&h, "At a point"));
    pick(&mut h, "Circle");
    pick(&mut h, "Spiral");
    // An older design's spiral goes round in circles, and as rings
    // still does.
    h.state_mut().select_index(Some(1));
    h.run_steps(4);
    // (What was opened stays so for the next object like it.)
    if !there(&h, "Edge") {
        pick(&mut h, "Options");
    }
    assert!(["Circle", "Spiral", "Center"].iter().all(|l| lit(&h, l)));
    let was = of(&h, 1).middle;
    pick(&mut h, "Place it");
    assert!(was.is_none() && of(&h, 1).middle.is_some());
    pick(&mut h, "Middle");
    assert_eq!(of(&h, 1).middle, None);
    pick(&mut h, "Rings");
    assert_eq!((of(&h, 1).spiral, of(&h, 1).contour_follow()), (None, Follow::Circle));
    // Several: one is chosen for all, and what each goes round is its own.
    pick(&mut h, "Shape");
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(4);
    assert!(!lit(&h, "Shape") && !lit(&h, "Circle") && !lit(&h, "Rings") && !lit(&h, "Spiral"));
    pick(&mut h, "Rings");
    assert_eq!([0, 1].map(|i| of(&h, i).spiral), [None; 2]);
    assert_eq!([0, 1].map(|i| of(&h, i).contour_follow()), [Follow::Circle, Follow::Shape]);
    // Rows this far apart are no spacing for another stitch.
    h.state_mut().select_index(Some(0));
    h.state_mut().run_action(Action::Kind(Kind::Fill));
    assert_eq!((of(&h, 0).kind, of(&h, 0).spacing), (Some(Kind::Fill), None));
    assert!(!zigzag::editor::objects::takes_kind(&h.state().ed.doc.shapes[2], Kind::Ripple));
    // (Three rows of four, with the Stitch panel wide enough for four.)
    assert_eq!(crate::widgets::ALL_KINDS.iter().filter(|&&k| k != Kind::Skip).count(), 12);
}

/// Where a spiral or a couched fill starts is a place ("Début"), not a
/// command to begin ("Démarrer").
#[test]
fn where_a_fill_starts_is_a_noun_in_french() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40"><rect id="a_contour_spiral" x="5" y="5" width="25" height="25" fill="#00d66c"/><rect id="b" x="35" y="5" width="25" height="25" fill="#00d66c"/></svg>"##;
    let mut doc = zigzag::document::Document::from_svg(svg, "start", None).unwrap();
    doc.shapes[1].params.kind = Some(Kind::Couching);
    doc.shapes[1].params.border = Some(false);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.state_mut().set_document(doc);
    h.state_mut().prefs.advanced = true;
    for i in [0, 1] {
        h.state_mut().select_index(Some(i));
        h.run_steps(4);
        if i == 0 {
            h.get_by_label("Options").click();
            h.run_steps(3);
        }
        zigzag::i18n::set_thread_language(Some("fr"));
        h.run_steps(4);
        let [noun, verb] = ["Début", "Démarrer"].map(|l| h.query_all_by_label(l).count());
        zigzag::i18n::set_thread_language(None);
        h.run_steps(2);
        assert!(noun > 0 && verb == 0, "object {i}: {noun} Début, {verb} Démarrer");
    }
}
