use super::*;

#[test]
fn a_single_satin_thread_opens_the_existing_picker() {
    let mut h = compact_harness(PanelId::Stitch, wide_satin_stroke());
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    let dock = h.state().ws.canvas_rect.right();
    let swatch = h.query_all_by_label("Thread color")
        .find(|n| n.rect().left() > dock).expect("the satin thread");
    let y = swatch.rect().center().y;
    assert!(h.query_all_by_label("+").any(|n| (n.rect().center().y - y).abs() < 3.));
    swatch.click();
    h.run_steps(4);
    assert!(h.state().picker.is_some());
    assert!(h.state().ed.doc.shapes[0].params.colors.is_none());
}

#[test]
fn satin_thread_buttons_align_and_add_or_remove_a_color() {
    for compact in [false, true] {
        let mut h = compact_harness(PanelId::Stitch, wide_satin_stroke());
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.);
        h.state_mut().prefs.compact = compact;
        h.state_mut().prefs.set_fold("more-stitch", true);
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        let button = |h: &Harness<'_, Studio>, mark: &str| {
            let y = h.get_by_role_and_label(egui::accesskit::Role::Label, "Threads").rect().center().y;
            h.query_all_by_label(mark)
                .find(|n| n.rect().y_range().contains(y))
                .unwrap_or_else(|| panic!("missing {mark} at {y} in compact={compact}"))
                .rect()
        };
        let add = button(&h, "+");
        press_at(&mut h, add.center());
        let colors = &h.state().ed.doc.shapes[0].params.colors;
        assert_eq!(colors.as_ref().map(Vec::len), Some(2), "compact={compact} add={add:?}");
        let remove = button(&h, "−");
        assert_eq!(button(&h, "+").y_range(), remove.y_range());
        press_at(&mut h, remove.center());
        assert!(h.state().ed.doc.shapes[0].params.colors.is_none(), "compact={compact} remove={remove:?}");
    }
}

#[test]
fn satin_arrows_align_and_settings_have_room_inside_their_frames() {
    use egui::accesskit::Role;
    for compact in [false, true] {
        let mut doc = three_red_squares();
        let p = &mut doc.shapes[0].params;
        p.kind = Some(Kind::Satin);
        p.lean = Some(9.0);
        p.satin_underlay = Some(underlay::ZIGZAG);
        let mut h = compact_harness(PanelId::Stitch, doc);
        // (Tall enough for each satin setting open below the stitch
        // type tiles, without scrolling.)
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.0);
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);

        let underlay = satin_arrow(&h, "Underlay");
        for (name, last_tab, first, last) in [
            ("Shape", "Border", "Corners", "Corners"),
            ("Stitch", "", "Short stitches", "Edge"),
            ("Underlay", "", "Inset", "Zigzag gap"),
        ] {
            let arrow = satin_arrow(&h, name);
            assert!(!h.output().shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect == arrow && r.stroke.width > 0.0
            )), "unexpected border on {name} in compact={compact}");
            assert!(arrow.width() > arrow.height(), "room for {name}'s ellipsis and chevron");
            assert_eq!(arrow.x_range(), underlay.x_range(), "{name} compact={compact}");
            if name == "Stitch" {
                assert!(h.query_by_label("Zig-zag").is_none());
            }
            let control = h.query_by_role_and_label(Role::Tab, last_tab)
                .or_else(|| h.query_by_role_and_label(Role::ComboBox, name))
                .unwrap_or_else(|| panic!("no {name} selector in compact={compact}"))
                .rect();
            assert!(control.right() < arrow.left() && control.y_range().contains(arrow.center().y),
                "{name} compact={compact}: {control:?} {arrow:?}");
            toggle_satin_details(&mut h, name);
            let row = |label: &str| {
                h.query_all_by_label(label)
                    .map(|n| n.rect())
                    .reduce(Rect::union)
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            let rows = row(first).union(row(last));
            let gap = if compact { theme::space::XS } else { theme::space::S };
            assert!(h.output().shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.stroke.width > 0.0
                    && r.fill == Color32::TRANSPARENT
                    && r.rect.top() >= arrow.bottom() + gap - 0.5
                    && r.rect.shrink(7.0).contains_rect(rows)
            )), "{name} compact={compact}: {arrow:?} {rows:?}");
            toggle_satin_details(&mut h, name);
        }
    }
}

#[test]
fn satin_auto_split_keeps_length_and_variation_together() {
    use egui::accesskit::Role;
    for compact in [false, true] {
        let mut doc = three_red_squares();
        for shape in &mut doc.shapes {
            shape.params.kind = Some(Kind::Satin);
            shape.params.split = Some(12.);
        }
        doc.shapes[0].params.split_random = Some(25.);
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(10);
        let undo = h.state().ed.undo.len();
        toggle_satin_details(&mut h, "Stitch");
        let check = |name| h.get_by_role_and_label(Role::CheckBox, name).rect();
        assert!(check("Short stitches").bottom() < check("Even").top());
        assert_eq!(h.state().ed.undo.len(), undo);
        let slider = |h: &Harness<'_, Studio>| {
            h.query_by_role_and_label(Role::Slider, "Vary split").map(|n| n.rect())
        };
        let bar = slider(&h);
        assert_eq!(bar.is_none(), compact);
        if let Some(bar) = bar {
            assert!((32.0..=68.0).contains(&bar.width()), "{bar:?}");
            h.drag_at(bar.center());
            h.run_steps(2);
            h.hover_at(bar.right_center());
            h.run_steps(3);
            h.drop_at(bar.right_center());
            h.run_steps(4);
        } else {
            h.get_by_label("Vary split").click();
            h.run_steps(3);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.event(egui::Event::Text("100".into()));
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
            h.run_steps(4);
        }
        let amounts = |h: &Harness<'_, Studio>| {
            [0, 1].map(|i| h.state().ed.doc.shapes[i].params.satin_split_random_pct())
        };
        assert_eq!(amounts(&h), [100.; 2]);
        assert_eq!(slider(&h), bar);
        let enabled = h.get_by_role_and_label(Role::CheckBox, "Auto split");
        let length = h.get_by_role_and_label(Role::Slider, "Split length").rect();
        let number = h.get_by_label(if compact { "Vary split" } else { "Vary split (%)" }).rect();
        let mut row = vec![enabled.rect(), length];
        row.extend(bar);
        row.push(number);
        for pair in row.windows(2) {
            assert!(pair[0].right() < pair[1].left(), "{row:?}");
            assert!((pair[0].center().y - pair[1].center().y).abs() < 1., "{row:?}");
        }
        assert!(h.output().shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.stroke.width > 0. && r.fill == Color32::TRANSPARENT
                && r.rect.shrink(5.).contains_rect(enabled.rect().union(number))
        )), "compact={compact}: {row:?}");
        enabled.click();
        h.run_steps(6);
        assert!(h.query_by_label("Vary split").is_none());
        assert!(h.query_by_label("Split length").is_none());
        h.get_by_role_and_label(Role::CheckBox, "Auto split").click();
        h.run_steps(6);
        assert_eq!(amounts(&h), [100.; 2]);
        assert!(h.query_by_label("Vary split").is_some());
        for _ in 0..3 {
            h.state_mut().run_action(crate::commands::Action::Undo);
            h.run_steps(4);
        }
        assert_eq!(amounts(&h), [25., 0.]);
    }
}

#[test]
fn satin_edge_mode_keeps_split_settings_and_recalls_each_side() {
    use egui::accesskit::Role;
    let mut doc = three_red_squares();
    for s in &mut doc.shapes {
        s.params.kind = Some(Kind::Satin);
        s.params.split_random = Some(32.);
    }
    doc.shapes[1].params.edge_b = Some(27.);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(8);
    toggle_satin_details(&mut h, "Stitch");
    let amounts = |h: &Harness<'_, Studio>| {
        [0, 1].map(|j| h.state().ed.doc.shapes[j].params.satin_edges())
    };
    let sliders = |h: &Harness<'_, Studio>, visible| {
        for label in ["Vary edge A", "Vary edge B"] {
            assert_eq!(h.query_by_role_and_label(Role::Slider, label).is_some(), visible);
        }
    };
    let choose = |h: &mut Harness<'_, Studio>, mode: &str| {
        h.get_by_role_and_label(Role::Tab, mode).click();
        h.run_steps(6);
    };
    let original = amounts(&h);
    let undo = h.state().ed.undo.len();
    sliders(&h, false);
    choose(&mut h, "Random");
    sliders(&h, true);
    let varied = [[0.15; 2], [0., 0.27]];
    assert_eq!(amounts(&h), varied);
    assert_eq!(h.state().ed.undo.len(), undo + 1);
    choose(&mut h, "Straight");
    sliders(&h, false);
    assert_eq!(amounts(&h), [[0.; 2]; 2]);
    choose(&mut h, "Random");
    sliders(&h, true);
    assert_eq!(amounts(&h), varied);
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.split_random == Some(32.)));
    for expected in [[[0.; 2]; 2], varied, original] {
        h.state_mut().run_action(crate::commands::Action::Undo);
        h.run_steps(4);
        assert_eq!(amounts(&h), expected);
    }
}

#[test]
fn satin_brush_and_stitch_menus_align_in_both_layouts() {
    use egui::accesskit::Role;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40">
          <path id="ribbon_satin_w=5_lean=5" fill="none" stroke="#008888" stroke-width="5" d="M5 20 Q35 5 65 20"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "ribbon", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.set_fold("more-stitch", true);
    h.state_mut().set_selection(&[0]);
    for compact in [false, true] {
        h.state_mut().prefs.compact = compact;
        h.run_steps(10);
        let menu = |name| h.get_by_role_and_label(Role::ComboBox, name).rect();
        let brush = menu("Brush");
        let stitch = menu("Stitch");
        use egui_kittest::kittest::NodeT;
        let selected = h.get_by_role_and_label(Role::ComboBox, "Brush");
        assert_eq!(selected.accesskit_node().value().as_deref(), Some("Round"));
        assert_eq!(brush.left(), stitch.left(), "compact={compact}");
        if compact {
            assert!(brush.width() <= 41., "{brush:?}");
        } else {
            assert_eq!(brush.right(), stitch.right());
        }
        let density = h.get_by_role_and_label(Role::Slider, "Density").rect();
        assert_eq!(menu("Underlay").x_range(), density.x_range(), "compact={compact}");
        if compact {
            // Both are as wide as their icon needs.
            assert_eq!(stitch.x_range(), brush.x_range());
        } else {
            assert_eq!(stitch.x_range(), density.x_range());
        }
        // Its options are in line with the row below's all the same.
        assert!(density.right() < satin_arrow(&h, "Stitch").left());
        assert_eq!(satin_arrow(&h, "Stitch").x_range(), satin_arrow(&h, "Underlay").x_range());
    }
}

#[test]
fn satin_corner_options_show_the_choice_and_apply_to_mixed_lines() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    use zigzag::stitch::satin::SatinCorner;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <path id="a_satin_w=4" fill="none" stroke="#198874" stroke-width="4" d="M5 5V30H25"/>
            <path id="b_satin_w=4_corner=mitre" fill="none" stroke="#198874" stroke-width="4" d="M35 5V30H55"/>
        </svg>"##;
    for compact in [false, true] {
        let doc = zigzag::document::Document::from_svg(svg, "corners", None).unwrap();
        let mut h = compact_harness(PanelId::Stitch, doc);
        h.state_mut().prefs.compact = compact;
        h.state_mut().prefs.set_fold("more-stitch", true);
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(10);
        assert!(h.query_by_role_and_label(Role::ComboBox, "Corner").is_none());
        toggle_satin_details(&mut h, "Stitch");
        let menu = h.get_by_role_and_label(Role::ComboBox, "Corner");
        assert_eq!(menu.accesskit_node().value().as_deref(), Some(theme::MIXED));
        // As wide as the sliders (less its section's inset in
        // Compact), not the panel.
        let density = h.get_by_role_and_label(Role::Slider, "Density").rect();
        assert!((menu.rect().width() - density.width()).abs() <= 8., "{:?} {density:?}", menu.rect());
        let edge = if compact {
            h.get_by_role_and_label(Role::ComboBox, "Edge")
        } else {
            h.get_by_role_and_label(Role::Tab, "Straight")
        };
        assert!(menu.rect().bottom() < edge.rect().top());
        let corners = |h: &Harness<'_, Studio>| [0, 1].map(|i| h.state().ed.doc.shapes[i].params.satin_corner);
        let before = corners(&h);
        assert_eq!(before, [None, Some(SatinCorner::Mitered)]);
        for (label, expected) in [
            ("Hand sewn", Some(SatinCorner::HandSewn)),
            ("Mitred", Some(SatinCorner::Mitered)),
            ("Capped", Some(SatinCorner::Capped)),
            ("Auto", None),
        ] {
            h.get_by_role_and_label(Role::ComboBox, "Corner").click();
            h.run_steps(4);
            h.get_by_label(label).click();
            h.run_steps(6);
            assert_eq!(corners(&h), [expected; 2]);
            let menu = h.get_by_role_and_label(Role::ComboBox, "Corner");
            assert_eq!(menu.accesskit_node().value().as_deref(), Some(label));
        }
        for _ in 0..4 {
            h.state_mut().run_action(crate::commands::Action::Undo);
            h.run_steps(4);
        }
        assert_eq!(corners(&h), before);
    }
}

#[test]
fn opening_satin_edges_reveals_the_controls_in_a_short_panel() {
    use egui::accesskit::Role;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="40mm" viewBox="0 0 70 40">
          <path id="ribbon_satin_w=5" fill="none" stroke="#008888" stroke-width="5" d="M5 20 Q35 5 65 20"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "ribbon", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(400.);
    h.state_mut().set_selection(&[0]);
    h.run_steps(10);
    let foot = h.get_by_label("Stitch panel height").rect().top();
    let start = satin_arrow(&h, "Stitch").top();
    toggle_satin_details(&mut h, "Stitch");
    h.run_steps(25);
    let random = h.get_by_role_and_label(Role::Tab, "Random");
    assert!(random.rect().bottom() <= foot);
    assert!(satin_arrow(&h, "Stitch").top() < start);
    random.click();
    h.run_steps(30);
    let last = h.get_by_role_and_label(Role::Slider, "Vary edge B").rect();
    assert!(last.bottom() <= foot, "{last:?} below {foot}");
}

#[test]
fn satin_edge_can_be_dragged_through_zero_without_auto_split() {
    use egui::accesskit::Role;
    let mut doc = three_red_squares();
    let p = &mut doc.shapes[0].params;
    p.kind = Some(Kind::Satin);
    p.edge_a = Some(20.);
    p.split = Some(0.);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(800.);
    h.state_mut().set_selection(&[0]);
    h.run_steps(8);
    toggle_satin_details(&mut h, "Stitch");
    assert!(h.query_by_label("Vary split").is_none());
    let bar = h.get_by_role_and_label(Role::Slider, "Vary edge A").rect();
    h.hover_at(bar.center());
    h.run_steps(2);
    h.drag_at(bar.center());
    h.run_steps(1);
    h.hover_at(bar.left_center());
    h.run_steps(4);
    assert_eq!(h.state().ed.doc.shapes[0].params.satin_edges(), [0.; 2]);
    assert!(h.query_by_label("Vary edge A").is_some());
    h.hover_at(bar.right_center());
    h.run_steps(2);
    h.drop_at(bar.right_center());
    h.run_steps(4);
    assert_eq!(h.state().ed.doc.shapes[0].params.satin_edges(), [0.4, 0.]);
    h.get_by_role_and_label(Role::Tab, "Straight").click();
    h.run_steps(4);
    assert!(h.query_by_label("Vary edge A").is_none());
    assert_eq!(h.state().ed.doc.shapes[0].params.satin_edges(), [0.; 2]);
    assert_eq!(h.state().ed.doc.shapes[0].params.satin_split(), None);
}

#[test]
fn satin_edge_sliders_show_the_corresponding_rail_without_editing() {
    use egui::accesskit::Role;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="50mm" viewBox="0 0 80 50">
          <path id="band_satin_w=5_edgea=20_edgeb=10" fill="none" stroke="#840053" stroke-width="5" d="M5 12 C30 42 48 10 74 20"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "band", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(760.);
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(8);
    let undo = h.state().ed.undo.len();
    toggle_satin_details(&mut h, "Stitch");
    let info = h.state().ws.satin_info(&h.state().ed, 0);
    let (a, b) = &info.rails[0];
    let shown = |h: &Harness<'_, Studio>, edge: &[zigzag::geom::P]| {
        let ws = &h.state().ws;
        let first = ws.view.to_screen(ws.canvas_rect, edge[0]);
        h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Path(p)
            if p.stroke.width == 4. && p.points.first().is_some_and(|q| q.distance(first) < 0.5)))
    };
    for (name, near, far) in [("Vary edge A", a, b), ("Vary edge B", b, a)] {
        let pos = h.get_by_role_and_label(Role::Slider, name).rect().center();
        h.hover_at(pos);
        h.run_steps(4);
        assert!(shown(&h, near) && !shown(&h, far), "{name}");
    }
    h.hover_at(h.state().ws.canvas_rect.center());
    h.run_steps(4);
    assert!(!shown(&h, a) && !shown(&h, b));
    assert_eq!(h.state().ed.undo.len(), undo);
}

#[test]
fn satin_disclosures_follow_the_shape_and_keep_edits() {
    use egui::accesskit::Role;
    for compact in [false, true] {
        let mut doc = three_red_squares();
        let p = &mut doc.shapes[0].params;
        p.kind = Some(Kind::Satin);
        p.lean = Some(9.0);
        p.satin_underlay = Some(underlay::CONTOUR);
        let mut h = compact_harness(PanelId::Stitch, doc);
        // (Tall enough for each satin setting open below the stitch
        // type tiles, without scrolling.)
        h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(700.0);
        h.state_mut().prefs.compact = compact;
        h.state_mut().set_selection(&[0]);
        h.run_steps(10);
        let undo = h.state().ed.undo.len();
        for label in ["Corners", "Short stitches", "Even", "Lean", "Auto split", "Vary edge A", "Vary edge B", "Inset"] {
            assert!(h.query_by_label(label).is_none(), "{label} starts folded");
        }
        toggle_satin_details(&mut h, "Stitch");
        for label in ["Short stitches", "Even", "Lean", "Auto split", "Vary split", "Edge"] {
            assert!(h.query_by_label(label).is_some(), "{label} opens with Stitch");
        }
        for label in ["Vary edge A", "Vary edge B"] {
            assert!(h.query_by_label(label).is_none(), "{label} waits for Random");
        }
        if let Some(menu) = h.query_by_role_and_label(Role::ComboBox, "Edge") {
            menu.click();
            h.run_steps(6);
            assert!(h.query_by_label("Random").is_some());
            h.get_by_label("Straight").click();
            h.run_steps(4);
        } else {
            assert!(h.query_by_role_and_label(Role::Tab, "Straight").is_some());
            assert!(h.query_by_role_and_label(Role::Tab, "Random").is_some());
        }
        toggle_satin_details(&mut h, "Shape");
        assert!(h.query_by_label("Corners").is_some());
        assert!(h.query_by_label("Lean").is_some());
        toggle_satin_details(&mut h, "Stitch");
        assert!(h.query_by_label("Lean").is_none());
        assert_eq!(h.state().ed.doc.shapes[0].params.lean, Some(9.0));
        assert_eq!(h.state().ed.undo.len(), undo);
        // When the segments can't fit beside the arrow, use the menu.
        if let Some(menu) = h.query_by_role_and_label(Role::ComboBox, "Shape") {
            menu.click();
            h.run_steps(6);
        }
        h.get_by_label("Border").click();
        h.run_steps(8);
        assert!(h.query_by_label("Corners").is_none());
        let has_slider = |h: &Harness<'_, Studio>, label: &str| {
            h.query_by_role_and_label(Role::Slider, label).is_some()
        };
        assert!(has_slider(&h, "Width") && has_slider(&h, "Position"));
        toggle_satin_details(&mut h, "Shape");
        assert!(!has_slider(&h, "Width") && !has_slider(&h, "Position"));
        assert!(has_slider(&h, "Density"));
        toggle_satin_details(&mut h, "Underlay");
        assert!(has_slider(&h, "Inset") && !has_slider(&h, "Zigzag gap"));
        h.state_mut().ed.doc.shapes[0].params.satin_underlay = Some(underlay::ZIGZAG);
        h.run_steps(6);
        assert!(has_slider(&h, "Zigzag gap"));
        h.state_mut().ed.doc.shapes[0].params.satin_underlay = Some(underlay::CENTER);
        h.run_steps(6);
        assert!(has_slider(&h, "Length"));
        assert!(!has_slider(&h, "Inset") && !has_slider(&h, "Zigzag gap"));
    }
}

#[test]
fn a_filled_satins_corners_are_auto_mitred_or_cut() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <path id="H_satin" fill="#123456" d="M10 10 L13 10 L13 19 L27 19 L27 10 L30 10 L30 30 L27 30 L27 21 L13 21 L13 30 L10 30 Z"/>
            </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.state_mut().prefs.advanced = true;
    h.state_mut().set_document(doc);
    h.run_steps(3);
    h.state_mut().set_selection(&[0]);
    h.run_steps(3);
    assert!(h.query_by_label("Corners").is_none());
    toggle_satin_details(&mut h, "Shape");
    // Cut unless it's asked to be mitred where that's clean (Auto) or
    // everywhere; and back.
    let p = |h: &Harness<Studio>| {
        let p = &h.state().ed.doc.shapes[0].params;
        (p.cut, p.mitred)
    };
    assert_eq!(p(&h), (None, None));
    h.get_by_label("Auto").click();
    h.run_steps(3);
    assert_eq!(p(&h), (Some(false), None));
    h.get_by_label("Mitred").click();
    h.run_steps(3);
    assert_eq!(p(&h), (Some(false), Some(true)));
    h.get_by_label("Cut").click();
    h.run_steps(3);
    assert_eq!(p(&h), (None, None));
}

#[test]
fn a_satin_sewn_in_rows_says_so_and_can_be_narrowed_from_its_note() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Stitch, wide_satin_stroke());
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    for _ in 0..400 {
        h.run_steps(1);
        if !h.state().ed.issues.is_empty() && !h.state().ed.dirty {
            break;
        }
    }
    h.run_steps(5);
    let said: Vec<String> = h.state().ed.issues.iter().map(|i| i.message.clone()).collect();
    assert!(said.iter().any(|m| m.starts_with(zigzag::checks::SAID_ROWS)), "{said:?}");
    let before = h.state().ed.design.stitch_count();
    // (Under the stitch types, in view: not down among the notes.)
    let (note, types) = (h.get_by_label("Narrow to Satin Width").rect(), h.get_by_label("Density").rect());
    assert!(note.bottom() < types.top(), "{note:?} {types:?}");
    h.get_by_label("Narrow to Satin Width").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.undo.len(), 1, "one step to undo");
    for _ in 0..400 {
        h.run_steps(1);
        if !h.state().ed.dirty && !h.state().ed.planner.pending {
            break;
        }
    }
    h.run_steps(5);
    let said: Vec<String> = h.state().ed.issues.iter().map(|i| i.message.clone()).collect();
    assert!(
        !said.iter().any(|m| {
            m.starts_with(zigzag::checks::SAID_ROWS) || m.starts_with(zigzag::checks::SAID_FILLED)
        }),
        "satin now: {said:?}"
    );
    assert!(h.state().ed.design.stitch_count() < before, "a stitch across, not rows of them");
    assert!(h.query_by_label("Narrow to Satin Width").is_none());
}
