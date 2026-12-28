use super::*;

/// A row's stitch type, clicked, is a bar of a few to pick from, the
/// one in use among them, and "…" for the rest: for its object, or all
/// those selected with it.
#[test]
fn a_rows_stitch_type_is_picked_from_a_bar() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#c00000"/>
            <path id="line" d="M5 40 L60 40" fill="none" stroke="#c00000" stroke-width="0.5"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = compact_harness(PanelId::Objects, doc);
    h.state_mut().prefs.compact = false;
    h.run_steps(10);
    let at = |h: &Harness<'_, Studio>, name: &str| {
        h.state().ed.names.iter().position(|n| n == name).unwrap()
    };
    let kinds = |h: &Harness<'_, Studio>| {
        ["one", "two", "three", "line"].map(|n| h.state().ed.doc.shapes[at(h, n)].params.kind)
    };
    let press = |h: &mut Harness<'_, Studio>, c: Pos2| {
        h.hover_at(c);
        h.run_steps(2);
        h.drag_at(c);
        h.run_steps(1);
        h.drop_at(c);
        h.run_steps(8);
    };
    let open = |h: &mut Harness<'_, Studio>, name: &str| {
        let row = layer_row(h, name);
        let icon = h
            .query_all_by_label("Stitch Type")
            .map(|n| n.rect())
            .find(|r| (r.center().y - row.center().y).abs() < 2.0)
            .unwrap_or_else(|| panic!("no icon on {name}"));
        press(h, icon.center());
    };
    let has = |h: &Harness<'_, Studio>, k: &str| h.query_by_label(k).is_some();
    let pick = |h: &mut Harness<'_, Studio>, k: &str| {
        let c = h.get_by_label(k).rect().center();
        press(h, c);
    };
    let was = kinds(&h);
    open(&mut h, "one");
    assert_eq!(kinds(&h), was);
    assert!(h.state().sel_indices().is_empty(), "it isn't selected for that");
    for k in ["Fill", "Satin", "Run", "Contour"] {
        assert!(has(&h, k), "{k}");
    }
    assert!(!has(&h, "Blanket") && !has(&h, "Tartan"));
    // The rest, in the same bar; then one of them, in one step.
    pick(&mut h, "More Stitch Types");
    assert!(has(&h, "Tartan") && has(&h, "Fewer Stitch Types"));
    let undo = h.state().ed.undo.len();
    pick(&mut h, "Meander");
    assert_eq!(kinds(&h)[0], Some(Kind::Meander));
    assert_eq!(kinds(&h)[1..], was[1..], "only its own");
    assert_eq!(h.state().ed.undo.len(), undo + 1);
    assert!(!has(&h, "Tartan"), "and it's closed");
    // Its own is among the few, the next time; not the rest.
    open(&mut h, "one");
    assert!(has(&h, "Meander") && has(&h, "Fill") && !has(&h, "Contour"));
    // Clicked again, it's off.
    pick(&mut h, "Meander");
    assert_eq!(kinds(&h)[0], Some(Kind::Skip));
    // One of those selected: all of them, and no others.
    let sel = [at(&h, "one"), at(&h, "two")];
    h.state_mut().set_selection(&sel);
    h.run_steps(4);
    open(&mut h, "two");
    pick(&mut h, "Contour");
    let now = kinds(&h);
    assert_eq!((now[0], now[1]), (Some(Kind::Contour), Some(Kind::Contour)));
    assert_eq!(now[2..], was[2..]);
    // (A row that isn't selected: just that.)
    open(&mut h, "three");
    pick(&mut h, "Satin");
    assert_eq!(kinds(&h)[2], Some(Kind::Satin));
    assert_eq!(kinds(&h)[0], Some(Kind::Contour));
    // A line's few are all it can have.
    open(&mut h, "line");
    assert!(has(&h, "Manual") && has(&h, "Blanket") && !has(&h, "Fill"));
    assert!(!has(&h, "More Stitch Types"));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    // What's locked can't be selected, nor this changed.
    let icons = h.query_all_by_label("Stitch Type").count();
    let i = at(&h, "three");
    h.state_mut().ed.doc.shapes[i].params.lock = Some(true);
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("Stitch Type").count(), icons - 1);
}

/// A Compact row has no eye or lock to hit by mistake: they're in the
/// menu its ⋮ opens, which is there under the pointer. What's hidden
/// or locked can't be selected, and its own menu still brings it back,
/// leaving what is selected alone.
#[test]
fn a_compact_rows_menu_hides_and_locks() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = compact_harness(PanelId::Objects, three_squares());
    h.state_mut().set_selection(&[0]);
    h.run_steps(3);
    let two = layer_row(&h, "two");
    assert!(h.query_by_label("Layer Options").is_none(), "only when pointed at");
    // Where the eye is in the Standard layout: a click selects.
    let at = two.left_center() + Vec2::new(9.0, 0.0);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
    assert!(!h.state().ed.doc.shapes[1].params.hidden());
    assert_eq!(h.state().sel_indices(), [1]);
    for (set, unset, flag) in [("Hide", "Show", Flag::Hide), ("Lock", "Unlock", Flag::Lock)] {
        for (label, on) in [(set, true), (unset, false)] {
            h.state_mut().set_selection(&[0]);
            h.hover_at(two.center());
            h.run_steps(3);
            let more = h.get_by_label("Layer Options").rect();
            assert!(two.contains_rect(more) && two.right() - more.right() < 6.0, "{more:?}");
            h.get_by_label("Layer Options").click();
            h.run_steps(6);
            // (The row's own, whatever else is selected.)
            assert_eq!(h.state().sel_indices(), if on { [1] } else { [0] }, "{label}");
            let more = h
                .query_all_by_label("Duplicate")
                .any(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem);
            assert_eq!(more, on, "{label}");
            h.get_by_label(label).click();
            h.run_steps(6);
            assert_eq!(h.state().flagged(&[1], flag), on, "{label}");
            assert!(!h.state().flagged(&[0], flag) && !h.state().flagged(&[2], flag));
            assert!(h.query_by_label(label).is_none(), "the menu's closed");
        }
    }
}

/// A click on the eye or padlock over a Compact row's picture shows or
/// unlocks what's in the row.
#[test]
fn a_compact_rows_marks_come_off_with_a_click() {
    use egui_kittest::kittest::Queryable;
    let cols = RowCols::of(true);
    let picture = |row: Rect| Pos2::new(row.left() + cols.picture, row.center().y);
    let mut h = compact_harness(PanelId::Objects, three_squares());
    let at = picture(layer_row(&h, "two"));
    // With no mark there, it's the row: a click selects.
    press_at(&mut h, at);
    assert_eq!(h.state().sel_indices(), [1]);
    h.state_mut().set_flag(&[1], Flag::Lock, true);
    h.state_mut().set_flag(&[1], Flag::Hide, true);
    h.run_steps(3);
    let flags = |h: &Harness<'_, Studio>| {
        let p = &h.state().ed.doc.shapes[1].params;
        (p.hidden(), p.locked())
    };
    // Beside it, a click does nothing, as before; a right-click on it
    // still opens the menu.
    let row = layer_row(&h, "two");
    press_at(&mut h, Pos2::new(row.left() + cols.name + 60.0, row.center().y));
    assert_eq!(flags(&h), (true, true));
    h.hover_at(at);
    h.run_steps(2);
    h.get_all_by_label("two")
        .find(|n| n.rect() == row)
        .unwrap()
        .click_secondary();
    h.run_steps(6);
    h.get_by_label("Unlock");
    h.key_press(egui::Key::Escape);
    h.run_steps(6);
    // Hidden and locked: the eye's shown first, then the padlock.
    press_at(&mut h, at);
    assert_eq!(flags(&h), (false, true));
    press_at(&mut h, at);
    assert_eq!(flags(&h), (false, false));
    assert!(!h.state().ed.doc.shapes[0].params.locked());

    // A group's, for all of it.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect id="solo" x="40" y="5" width="10" height="10" fill="#00a000"/>
            <g id="pair"><rect id="a" x="0" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="15" y="5" width="10" height="10" fill="#c00000"/></g></svg>"##;
    let doc = || zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    for flag in [Flag::Hide, Flag::Lock] {
        let mut h = compact_harness(PanelId::Objects, doc());
        let pair = h.state().group_members("pair");
        assert_eq!(pair.len(), 2);
        h.state_mut().set_flag(&pair, flag, true);
        h.run_steps(3);
        let at = picture(layer_row(&h, "pair"));
        press_at(&mut h, at);
        assert!(pair.iter().all(|&i| !h.state().flagged(&[i], flag)));
    }

    // A color block's is over its thread, which a click otherwise
    // changes.
    let mut h = compact_harness(PanelId::Sequence, doc());
    h.state_mut().set_flag(&[0], Flag::Lock, true);
    h.run_steps(3);
    let locked = |h: &Harness<'_, Studio>| h.state().flagged(&[0], Flag::Lock);
    assert!(locked(&h));
    let solo = layer_row(&h, "solo");
    // (Its bar is the row above it.)
    let bar = picture(solo.translate(Vec2::new(0.0, -solo.height())));
    press_at(&mut h, bar);
    assert!(!locked(&h));
    assert!(h.state().picker.is_none(), "not the thread picker");
    press_at(&mut h, bar);
    assert!(h.state().picker.is_some(), "unmarked, it is");
}

/// A design with a reference image, locked as one that's added is.
fn with_a_reference() -> (zigzag::document::Document, String) {
    let mut doc = three_squares();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let source = std::sync::Arc::from(format!("data:image/png;base64,{png}"));
    let id = doc.add_reference(source, 400.0, 400.0).unwrap();
    doc.image_flag(&[id.clone()], true, true).unwrap();
    (doc, id)
}

/// Drag the opacity slider that's showing to its right end: what the
/// image is drawn at part way, and the undo steps it took.
fn drag_opacity(h: &mut Harness<'_, Studio>) -> (u32, usize) {
    use egui_kittest::kittest::Queryable;
    let steps = h.state().ed.undo.len();
    let bar = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Opacity")
        .rect();
    let at = |t: f32| Pos2::new(bar.left() + bar.width() * t, bar.center().y);
    h.hover_at(at(0.4));
    h.run_steps(2);
    h.drag_at(at(0.4));
    h.run_steps(2);
    h.hover_at(at(0.7));
    h.run_steps(2);
    let image = h.state().image_placements()[0].clone();
    assert_eq!(image.shown, None, "the document's as it was");
    assert_eq!(h.state().ed.undo.len(), steps);
    let part_way = h.state().image_percent(&image);
    h.hover_at(Pos2::new(bar.right() + 30.0, bar.center().y));
    h.run_steps(2);
    h.drop_at(Pos2::new(bar.right() + 30.0, bar.center().y));
    h.run_steps(10);
    (part_way, h.state().ed.undo.len() - steps)
}

/// A reference image's row has a layer's menu in a Compact row, and its
/// opacity there though it's locked; the marks over it come off too.
#[test]
fn a_compact_reference_rows_menu_is_as_a_layers() {
    use egui_kittest::kittest::Queryable;
    let (doc, id) = with_a_reference();
    let mut h = compact_harness(PanelId::Objects, doc);
    let image = |h: &Harness<'_, Studio>| h.state().image_placements()[0].clone();
    let row = layer_row(&h, "Image");
    assert!(h.query_by_label("Layer Options").is_none(), "only when pointed at");
    let open = |h: &mut Harness<'_, Studio>| {
        h.hover_at(row.center());
        h.run_steps(3);
        let more = h.get_by_label("Layer Options").rect();
        assert!(row.contains_rect(more), "{more:?}");
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
    };
    open(&mut h);
    h.get_by_label("Hide");
    assert!(h.query_by_label("Flip Horizontal").is_none(), "locked");
    let (part_way, steps) = drag_opacity(&mut h);
    assert!((50..100).contains(&part_way), "{part_way}");
    assert_eq!(steps, 1);
    assert_eq!(image(&h).strength(), 1.0);
    assert!(image(&h).locked);
    // A click on the slider sets it too, and the menu's still open.
    let bar = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Opacity")
        .rect();
    press_at(&mut h, bar.center());
    assert!((0.4..0.6).contains(&image(&h).strength()), "{}", image(&h).strength());
    h.get_by_label("Unlock").click();
    h.run_steps(6);
    assert!(!image(&h).locked);
    assert!(h.query_by_label("Hide").is_none(), "the menu's closed");
    // Unlocked, it's selected with its menu, and can be deleted there.
    open(&mut h);
    assert_eq!(h.state().selected_images(), [id]);
    h.get_by_label("Flip Horizontal");
    h.get_by_label("Hide").click();
    h.run_steps(6);
    assert!(image(&h).hidden);
    assert!(h.state().selected_images().is_empty());
    // Its marks, as a layer's.
    let cols = RowCols::of(true);
    let mark = Pos2::new(row.left() + cols.picture, row.center().y);
    press_at(&mut h, mark);
    assert!(!image(&h).hidden);
    let ids = [image(&h).id];
    h.state_mut().flag_images(&ids, true, true);
    h.run_steps(3);
    press_at(&mut h, mark);
    assert!(!image(&h).locked);
    h.run_steps(3);
    h.state_mut().apply_history(crate::app::History::Undo);
    h.run_steps(3);
    assert!(image(&h).locked, "a step like any other");
}

/// Where a layer's stitches are counted, a reference image's row has
/// its opacity, to click, though the image is locked; a right-click has
/// its menu.
#[test]
fn a_reference_rows_opacity_is_set_from_the_row() {
    use egui_kittest::kittest::Queryable;
    let (doc, _) = with_a_reference();
    let mut h = compact_harness(PanelId::Objects, doc);
    h.state_mut().prefs.compact = false;
    h.run_steps(20);
    let row = layer_row(&h, "Image");
    let chip = h.get_by_label("Image opacity").rect();
    assert!(row.contains_rect(chip) && row.right() - chip.right() < 6.0, "{chip:?}");
    h.get_by_label("Image opacity").click();
    h.run_steps(6);
    let (_, steps) = drag_opacity(&mut h);
    assert_eq!(steps, 1);
    let image = h.state().image_placements()[0].clone();
    assert!(image.strength() == 1.0 && image.locked);
    h.key_press(egui::Key::Escape);
    h.run_steps(6);
    h.state_mut().apply_history(crate::app::History::Undo);
    h.run_steps(3);
    assert_eq!(h.state().image_percent(&h.state().image_placements()[0]), 35);
    h.get_all_by_label("Image")
        .find(|n| n.rect() == row)
        .unwrap()
        .click_secondary();
    h.run_steps(6);
    h.get_by_label("Unlock").click();
    h.run_steps(6);
    assert!(!h.state().image_placements()[0].locked);
    // Hidden: it says so there, as before.
    let ids = [h.state().image_placements()[0].id.clone()];
    h.state_mut().flag_images(&ids, false, true);
    h.run_steps(3);
    assert!(h.query_by_label("Image opacity").is_none());
}

/// A row's menu opens as tall as what's in it, the first time too: it
/// opened three rows high, the rest to be scrolled to.
#[test]
fn a_rows_menu_opens_at_its_full_height() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = compact_harness(PanelId::Objects, three_squares());
    let two = layer_row(&h, "two");
    h.hover_at(two.center());
    h.run_steps(3);
    h.get_by_label("Layer Options").click();
    // Each frame from the one it's first there in.
    let mut seen = 0;
    for _ in 0..6 {
        h.run_steps(1);
        let items: Vec<egui::Rect> = h
            .query_all(egui_kittest::kittest::By::new())
            .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem)
            .map(|n| n.rect())
            .collect();
        let (Some(first), Some(last)) = (
            items.iter().copied().min_by(|a, b| a.top().total_cmp(&b.top())),
            items.iter().copied().max_by(|a, b| a.top().total_cmp(&b.top())),
        ) else {
            continue;
        };
        assert!(items.len() > 5, "{}", items.len());
        let layer = |at: egui::Pos2| h.ctx.layer_id_at(at);
        assert_eq!(
            layer(last.center()),
            layer(first.center()),
            "the last item is in the menu, on screen: {last:?}"
        );
        seen += 1;
    }
    assert!(seen >= 3, "{seen}");
}

/// With several selected, the menu of one of them is for them all.
#[test]
fn a_compact_rows_menu_is_for_the_selection_its_in() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Objects, three_squares());
    h.state_mut().set_selection(&[0, 1]);
    let two = layer_row(&h, "two");
    h.hover_at(two.center());
    h.run_steps(3);
    h.get_by_label("Layer Options").click();
    h.run_steps(6);
    h.get_by_label("Hide").click();
    h.run_steps(6);
    let hid: Vec<bool> = h.state().ed.doc.shapes.iter().map(|s| s.params.hidden()).collect();
    assert_eq!(hid, [true, true, false]);
}

/// What the thread does after each, set from the mark or the menu of one
/// of several selected: for them all, in one step, and taken off them
/// all again. A row that isn't selected is on its own (issue 178).
#[test]
fn a_rows_mark_and_menu_set_the_thread_for_the_selection_its_in() {
    use egui_kittest::kittest::Queryable;
    type Said = (Option<bool>, Option<Join>, Option<bool>);
    let said = |h: &Harness<'_, Studio>| -> Vec<Said> {
        h.state().ed.doc.shapes.iter().map(|s| (s.params.trim, s.params.join, s.params.stop)).collect()
    };
    let point_at = |h: &mut Harness<'_, Studio>, row: &str| {
        let at = layer_row(h, row).center();
        h.hover_at(at);
        h.run_steps(3);
    };
    let away = |h: &mut Harness<'_, Studio>| {
        h.hover_at(Pos2::new(300.0, 500.0));
        h.run_steps(5);
    };
    let none: Said = (None, None, None);
    for panel in [PanelId::Objects, PanelId::Sequence] {
        // (A mark that's shown at rest has a row to itself: with nothing
        // set, the only one there is the pointed at row's.)
        let mark = |h: &mut Harness<'_, Studio>, row: &str, choose: &str| {
            point_at(h, row);
            let r = layer_row(h, row);
            h.query_all_by_label("After this object").find(|n| r.contains(n.rect().center())).expect("its mark").click();
            h.run_steps(5);
            let many = h.query_by_label("2 objects").is_some();
            h.get_by_label(choose).click();
            h.run_steps(5);
            many
        };
        let mut h = compact_harness(panel, three_red_squares());
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        let steps = h.state().ed.undo.len();
        assert!(mark(&mut h, "one", "Trim After"), "it says for how many");
        let cut: Said = (Some(true), None, None);
        assert_eq!(said(&h), [cut, cut, none], "{panel:?}");
        assert_eq!(h.state().ed.undo.len(), steps + 1, "one step");
        assert_eq!(h.state().sel_indices().len(), 2, "still selected");

        // From the other's: a jump in the cut's place, for both.
        assert!(mark(&mut h, "two", "Jump to Next"));
        let jump: Said = (None, Some(Join::Jump), None);
        assert_eq!(said(&h), [jump, jump, none]);

        // One that isn't selected: only its own.
        h.state_mut().set_selection(&[1, 2]);
        h.run_steps(3);
        assert!(!mark(&mut h, "one", "Jump to Next"));
        assert_eq!(said(&h), [none, jump, none]);

        // They differ: chosen, both have it; again, neither.
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(3);
        for want in [jump, none] {
            point_at(&mut h, "two");
            h.get_by_label("Layer Options").click();
            h.run_steps(6);
            assert!(h.query_by_label("After each object").is_some());
            h.get_by_label("Jump to Next").click();
            h.run_steps(6);
            assert_eq!(said(&h), [want, want, none]);
        }
        away(&mut h);

        // With one selected its menu's its own.
        h.state_mut().set_selection(&[1]);
        point_at(&mut h, "two");
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        assert!(h.query_by_label("After each object").is_none() && h.query_by_label("Trim After").is_some());
    }
}

/// Under the pointer a Compact row shows what the thread does after
/// its object, beside the ⋮, to click and set. Set, it's there at rest
/// too, in the same place.
#[test]
fn a_compact_row_shows_its_trim_under_the_pointer() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Objects, three_red_squares());
    let two = layer_row(&h, "two");
    assert!(h.query_by_label("After this object").is_none());
    h.hover_at(two.center());
    h.run_steps(3);
    let mark = h.get_by_label("After this object").rect();
    let more = h.get_by_label("Layer Options").rect();
    assert!(two.contains_rect(mark) && mark.right() <= more.left() + 1.0, "{mark:?} {more:?}");
    // It's there on the way to it, and while it's being set.
    h.hover_at(mark.center());
    h.run_steps(3);
    assert_eq!(h.get_by_label("After this object").rect(), mark);
    h.get_by_label("After this object").click();
    h.run_steps(5);
    let trim = h.get_by_label("Trim After").rect();
    h.hover_at(trim.center());
    h.run_steps(5);
    assert_eq!(h.get_by_label("After this object").rect(), mark, "off the row");
    h.get_by_label("Trim After").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[1].params.trim, Some(true));
    h.hover_at(Pos2::new(300.0, 500.0));
    h.run_steps(5);
    assert!(h.query_by_label("Layer Options").is_none());
    assert_eq!(h.get_by_label("After this object").rect(), mark, "at rest");
}

/// What the thread does after an object is in a Compact row's menu
/// too, where a finger finds it: there's no place for it at rest until
/// it's set.
#[test]
fn a_compact_rows_menu_sets_the_trim() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Objects, three_red_squares());
    assert!(h.query_by_label("After this object").is_none());
    let two = layer_row(&h, "two");
    h.hover_at(two.center());
    h.run_steps(3);
    h.get_by_label("Layer Options").click();
    h.run_steps(6);
    // Each is a row of the menu, by name.
    use egui_kittest::kittest::NodeT;
    let rows = ["Trim After", "Jump to Next", "Run to Next", "Stop"].map(|name| {
        let n = h
            .query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem)
            .unwrap_or_else(|| panic!("no {name}"));
        (n.rect(), n.accesskit_node().is_disabled())
    });
    assert!(rows.windows(2).all(|w| w[0].0.bottom() <= w[1].0.top() + 0.5), "{rows:?}");
    assert_eq!(rows.map(|r| r.1), [false; 4], "there's more of its thread to come");
    h.get_by_label("Trim After").click();
    h.run_steps(6);
    let trims: Vec<_> = h.state().ed.doc.shapes.iter().map(|s| s.params.trim).collect();
    assert_eq!(trims, [None, Some(true), None]);
    // Chosen again, it's taken off.
    h.hover_at(two.center());
    h.run_steps(3);
    h.get_by_label("Layer Options").click();
    h.run_steps(6);
    h.get_by_label("Trim After").click();
    h.run_steps(6);
    assert_eq!(h.state().ed.doc.shapes[1].params.trim, None);
}

/// A compact Sequence row's menu is its object's: putting the colors in
/// order is in the panel's.
#[test]
fn a_compact_sequence_rows_menu_leaves_the_order_to_the_panels() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Sequence, three_red_squares());
    let order = ["Back 1 Color", "Forward 1 Color", "Sequence by Selection"];
    h.hover_at(layer_row(&h, "two").center());
    h.run_steps(3);
    h.get_by_label("Layer Options").click();
    h.run_steps(6);
    assert!(h.query_by_label("Trim After").is_some(), "its menu's open");
    assert!(order.iter().all(|n| h.query_by_label(n).is_none()));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    h.get_by_label("Sequence menu").click();
    h.run_steps(6);
    assert!(order.iter().all(|n| h.query_by_label(n).is_some()));
}

/// On a touch screen there's no ⋮: a finger held on a row opens its menu.
#[test]
fn a_finger_held_on_a_compact_row_opens_its_menu() {
    use egui_kittest::kittest::Queryable;
    let mut h = compact_harness(PanelId::Objects, three_squares());
    let at = layer_row(&h, "two").center();
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase: egui::TouchPhase::Start,
        pos: at,
        force: None,
    });
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.run_steps(5);
    assert!(h.query_by_label("Layer Options").is_none());
    assert!(h.query_by_label("Hide").is_none(), "not yet");
    h.run_steps(90);
    assert!(h.query_by_label("Hide").is_some(), "held");
    assert_eq!(h.state().sel_indices(), [1]);
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase: egui::TouchPhase::End,
        pos: at,
        force: None,
    });
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.event(egui::Event::PointerGone);
    h.run_steps(10);
    assert!(h.query_by_label("Hide").is_some(), "it stays open when the finger's lifted");
    h.get_by_label("Hide").click();
    h.run_steps(6);
    assert!(h.state().ed.doc.shapes[1].params.hidden());
}
