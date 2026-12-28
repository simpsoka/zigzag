use super::*;

#[test]
fn layers_rows_have_a_place_for_what_the_thread_does_next() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="16" height="16" fill="#c00000"/>
            <rect id="two" x="30" y="5" width="16" height="16" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Objects);
    h.run_steps(4);
    // Layers rows have the place too, to point at and set (what's
    // shown at rest is the panel menu's to say).
    assert!(!h.state().dock.layers_commands);
    assert_eq!(h.query_all_by_label("After this object").count(), 2);
    assert_eq!(h.query_all_by_label("Before this object").count(), 0, "one place a row");
}

#[test]
fn a_sequence_row_shows_a_command_only_when_ones_set_and_offers_both_when_pointed_at() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="16" height="16" fill="#c00000"/>
            <rect id="two" x="30" y="5" width="16" height="16" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.run_steps(4);
    let one = h.state().ed.doc.object_names().iter().position(|n| n == "one").unwrap();
    // Each row has its two places (for a pointer, or a screen reader),
    // with nothing set in either.
    assert_eq!(h.query_all_by_label("After this object").count(), 2);
    assert_eq!(h.query_all_by_label("Before this object").count(), 0, "one place a row");
    let p = &h.state().ed.doc.shapes[one].params;
    assert_eq!((p.trim_before, p.trim, p.stop), (None, None, None));
    let blocks = h.state().ed.design.blocks.len();
    // After the first: its menu, and Stop from it. A stop in the same
    // thread is a block more at the machine, and a step to undo.
    let after = h.query_all_by_label("After this object").next().unwrap().rect();
    let row_one = h
        .query_all_by_label("one")
        .map(|n| n.rect())
        .find(|r| (r.center().y - after.center().y).abs() < 2.0);
    assert!(row_one.is_some(), "the first row's place is on its row");
    h.hover_at(after.center());
    h.run_steps(2);
    h.query_all_by_label("After this object").next().unwrap().click();
    h.run_steps(4);
    h.get_by_label("Stop").click();
    h.run_steps(4);
    h.state_mut().plan_now();
    h.run_steps(2);
    let p = &h.state().ed.doc.shapes[one].params;
    assert_eq!((p.trim, p.stop), (None, Some(true)));
    assert_eq!(h.state().ed.design.blocks.len(), blocks + 1);
    assert_eq!(h.state().ed.undo.len(), 1);
    // A cut too (each its own); then both off: ZigZag decides.
    h.query_all_by_label("After this object").next().unwrap().click();
    h.run_steps(4);
    // (The bar's marks are named when pointed at.)
    let trim = h.get_by_label("Trim After").rect();
    h.hover_at(trim.center());
    h.run_steps(60);
    assert_eq!(h.query_all_by_label("Trim After").count(), 2, "its name, in a tip");
    h.query_all_by_label("Trim After").next().unwrap().click();
    h.run_steps(4);
    let p = &h.state().ed.doc.shapes[one].params;
    assert_eq!((p.trim, p.stop), (Some(true), Some(true)));
    // The ones set, clicked again: off.
    for set in ["Trim After", "Stop"] {
        h.query_all_by_label("After this object").next().unwrap().click();
        h.run_steps(4);
        h.get_by_label(set).click();
        h.run_steps(4);
    }
    let p = &h.state().ed.doc.shapes[one].params;
    assert_eq!((p.trim, p.stop), (None, None));
    // The trim count also toggles Always Show Sewing Actions in Sequence.
    assert!(!h.state().dock.sequence_commands, "pointed at or selected, to begin with");
    let trims = h.state().ed.design.trim_count();
    let label = if trims == 1 { "1 trim".to_string() } else { format!("{trims} trims") };
    h.get_by_label(&label).click();
    h.run_steps(3);
    assert!(h.state().dock.sequence_commands);
    h.get_by_label(&label).click();
    h.run_steps(3);
    assert!(!h.state().dock.sequence_commands);
}

#[test]
fn each_panel_can_always_show_sewing_actions_independently() {
    for (panel, menu) in [
        (PanelId::Objects, "Layers menu"),
        (PanelId::Sequence, "Sequence menu"),
    ] {
        let mut h = compact_harness(panel, three_red_squares());
        for on in [true, false] {
            h.get_by_label(menu).click();
            h.run_steps(3);
            h.get_by_label("Always Show Sewing Actions").click();
            h.run_steps(3);
            let dock = &h.state().dock;
            assert_eq!(dock.layers_commands, on && panel == PanelId::Objects);
            assert_eq!(dock.sequence_commands, on && panel == PanelId::Sequence);
        }
    }
}

#[test]
fn the_rows_show_where_zigzag_cuts_of_its_own_accord() {
    use egui_kittest::kittest::Queryable;
    // Two squares of one thread, far apart: a cut between them that
    // nobody asked for.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="80" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.state_mut().replan();
    h.run_steps(4);
    let s = h.state();
    assert_eq!(s.ed.design.trim_count(), 1);
    let first = s.ed.design.sew_order[0];
    let cuts = s.planned_cuts();
    assert_eq!(cuts.iter().filter(|&&c| c).count(), 1);
    assert!(cuts[first], "after the one sewn first");
    // Said on its row (the mark is dim; nothing's set on the object).
    let end = h.query_all_by_label("After this object").next().unwrap().rect();
    h.hover_at(end.center());
    h.run_steps(40);
    assert!(h.query_by_label("ZigZag cuts the thread after this object").is_some());
    assert_eq!(h.state().ed.doc.shapes[first].params.trim, None);
    // Set on the object: it's the object's now, not ZigZag's.
    h.state_mut().ed.doc.shapes[first].params.trim = Some(true);
    h.state_mut().replan();
    assert!(h.state().planned_cuts().iter().all(|&c| !c));
}

#[test]
fn a_trim_or_stop_set_on_a_row_is_in_the_plan_and_the_counts_and_undone_in_a_step() {
    use egui_kittest::kittest::Queryable;
    // Two squares of one thread, well apart: a cut of ZigZag's own.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="70" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.state_mut().replan();
    h.run_steps(4);
    // (What ZigZag cuts by itself here, if anything: the measure.)
    let (own, shown) = (h.state().ed.design.trim_count(), h.state().planned_cuts());
    assert_eq!(shown.iter().filter(|&&c| c).count(), own);
    assert_eq!(h.state().ed.design.blocks.len(), 1);
    let first = h.state().ed.design.sew_order[0];
    let second = h.state().ed.design.sew_order[1];
    // ZigZag's own cut, pointed at on either row: where it is (for
    // the canvas's red point).
    let cut = h.state().link_at(first, true);
    assert!(matches!(cut, Some(Link::Cut(_))), "{cut:?}");
    assert_eq!(h.state().link_at(second, false), cut);
    assert_eq!(h.state().link_at(second, true), None, "the block's end");
    // The Stitch panel is of the object selected: what a row sets
    // shows there (they're the same settings).
    h.state_mut().set_selection(&[first]);
    h.run_steps(3);
    fn pick(h: &mut Harness<'_, Studio>, place: &str, what: &str) {
        use egui_kittest::kittest::NodeT;
        h.query_all_by_label(place).next().unwrap().click();
        h.run_steps(4);
        // (The bar's, not the Stitch panel's box of the same name.)
        h.query_all_by_label(what)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .unwrap()
            .click();
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(3);
    }
    // Trim After, on the first row: a cut in the plan (and so in the
    // count under the list and along the bottom), the object's own
    // (what the Stitch panel's box shows), and none of ZigZag's.
    // (An agent's before, say: set by hand now, and so the person's.)
    h.state_mut().ed.doc.shapes[first].params.agent_set = Some(true);
    pick(&mut h, "After this object", "Trim After");
    assert_eq!(h.state().ed.doc.shapes[first].params.agent_set, None);
    assert!(sewing_menu_has(&mut h, "End", "Trim After"), "in the Stitch panel too");
    assert!(!sewing_menu_has(&mut h, "End", "Stop"));
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[first].params.trim, Some(true));
    assert_eq!(s.ed.design.trim_count(), 1);
    assert!(s.planned_cuts().iter().all(|&c| !c), "the object's now, not ZigZag's");
    assert_eq!(s.ed.undo.len(), 1);
    // A stop as well: each its own (as the Stitch panel has them); a
    // block more at the machine and in the list.
    pick(&mut h, "After this object", "Stop");
    let s = h.state();
    let p = &s.ed.doc.shapes[first].params;
    assert_eq!((p.trim, p.stop), (Some(true), Some(true)));
    assert_eq!(s.ed.design.blocks.len(), 2);
    assert_eq!(s.sequence_runs().len(), 2);
    assert_eq!(s.ed.undo.len(), 2);
    // The stop off again (the lit one clicked): the cut stays.
    pick(&mut h, "After this object", "Stop");
    let s = h.state();
    let p = &s.ed.doc.shapes[first].params;
    assert_eq!((p.trim, p.stop), (Some(true), None));
    assert_eq!((s.ed.design.blocks.len(), s.ed.design.trim_count()), (1, 1));
    // And the cut: nothing set, and sewn through again.
    pick(&mut h, "After this object", "Trim After");
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[first].params.trim, None);
    assert_eq!((s.ed.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
    // Not cut after it, far as the next may be: by a jump (a run of
    // its own, uncut), or by a run (sewn there, one piece of thread).
    // One or the other, and not with a cut.
    pick(&mut h, "After this object", "Jump to Next");
    assert!(!sewing_menu_has(&mut h, "End", "Trim After"));
    assert!(sewing_menu_has(&mut h, "End", "Jump to Next"), "the Stitch panel's End menu");
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[first].params.join, Some(Join::Jump));
    assert_eq!(s.ed.design.trim_count(), 0);
    // (Nothing lit on the canvas for a jump: there's nothing of it
    // to take in hand.)
    assert_eq!((s.link_at(first, true), s.link_at(second, false)), (None, None));
    assert!(s.planned_cuts().iter().all(|&c| !c));
    pick(&mut h, "After this object", "Run to Next");
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[first].params.join, Some(Join::Run));
    assert_eq!((s.ed.design.trim_count(), s.ed.design.blocks[0].runs.len()), (0, 1));
    let way = s.link_at(first, true);
    assert!(matches!(&way, Some(Link::Way(w)) if w.len() >= 2), "{way:?}");
    pick(&mut h, "After this object", "Trim After");
    let p = &h.state().ed.doc.shapes[first].params;
    assert_eq!((p.trim, p.join), (Some(true), None));
    pick(&mut h, "After this object", "Jump to Next");
    let p = &h.state().ed.doc.shapes[first].params;
    assert_eq!((p.trim, p.join), (None, Some(Join::Jump)));
    pick(&mut h, "After this object", "Jump to Next");
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[first].params.join, None);
    assert_eq!((s.ed.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
    // A cut asked for before the second object (the Stitch panel's
    // Trim Before) is the same cut: it's on the first's row, where
    // the thread is cut, as set; and taken off from there.
    h.state_mut().set_selection(&[second]);
    h.run_steps(3);
    choose_in_sewing_menu(&mut h, "Start", "Trim Before");
    h.state_mut().plan_now();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[second].params.trim_before, Some(true));
    assert_eq!(s.ed.design.trim_count(), 1);
    assert!(s.planned_cuts().iter().all(|&c| !c), "its own, not ZigZag's too");
    let steps = s.ed.undo.len();
    let end = h.query_all_by_label("After this object").next().unwrap().rect();
    h.hover_at(end.center());
    h.run_steps(40);
    assert!(h.query_by_label("The thread is cut after this object").is_some());
    pick(&mut h, "After this object", "Trim After");
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[second].params.trim_before, None);
    assert_eq!(s.ed.doc.shapes[first].params.trim, None);
    assert_eq!((s.ed.design.trim_count(), s.planned_cuts()), (own, shown.clone()));
    assert_eq!(s.ed.undo.len(), steps + 1, "one step");
    // Undone: the cut's asked for again.
    h.state_mut().ed.pending_history = Some(crate::app::History::Undo);
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes[second].params.trim_before, Some(true));
}

#[test]
fn the_rows_show_where_zigzag_sews_on_of_its_own_accord() {
    use egui_kittest::kittest::Queryable;
    // Two squares of one thread near each other, in a document that sews
    // across gaps that short: a connection nobody set (the canvas
    // shows it, to take in hand).
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="two" x="23" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let mut doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    doc.settings.connect_mm = 40.0;
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.state_mut().replan();
    h.run_steps(4);
    let (first, second) = {
        let o = &h.state().ed.design.sew_order;
        (o[0], o[1])
    };
    let (a, b) = (h.state().ed.doc.shapes[first].uid, h.state().ed.doc.shapes[second].uid);
    assert_eq!(h.state().ed.design.trim_count(), 0);
    let ways = h.state().connections();
    assert_eq!(ways.iter().map(|c| c.uid).collect::<Vec<_>>(), [b], "to the second");
    // On the first's row: sewn on from there (and no cut).
    let made = h.state_mut().planned_after();
    assert!(made.sewn.contains(&a) && !made.sewn.contains(&b));
    assert!(made.cut.is_empty());
    // Every object that sews has something said of its end: the
    // second is the last sewn.
    assert_eq!((made.end, made.change.len()), (Some(b), 0));
    let end = h.query_all_by_label("After this object").next().unwrap().rect();
    h.hover_at(end.center());
    h.run_steps(40);
    assert!(h.query_by_label("ZigZag sews the thread on to the next object").is_some());
    // And the way it goes, for the canvas, from either row.
    let way = h.state().link_at(first, true);
    assert!(matches!(&way, Some(Link::Way(w)) if w.len() >= 2), "{way:?}");
    assert_eq!(h.state().link_at(second, false), way);
    // A cut set there: the object's, and no connection of ZigZag's.
    h.state_mut().ed.doc.shapes[first].params.trim = Some(true);
    h.state_mut().replan();
    h.run_steps(3);
    let made = h.state_mut().planned_after();
    assert!(made.sewn.is_empty() && made.cut.contains(&a), "cut there now (its own: shown as set)");
}

#[test]
fn a_command_set_on_a_row_leaves_the_list_as_it_is() {
    use egui_kittest::kittest::Queryable;
    // Four squares of one thread, drawn in an order that isn't the
    // shortest way round them: ZigZag sews a, c, then the far two.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="2" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="b" x="80" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="c" x="14" y="5" width="8" height="8" fill="#c00000"/>
            <rect id="d" x="66" y="5" width="8" height="8" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    h.state_mut().set_document(doc);
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.state_mut().replan();
    h.run_steps(4);
    let sewn = |s: &Studio| -> Vec<String> {
        let names = s.ed.doc.object_names();
        s.ed.design.sew_order.iter().map(|&i| names[i].clone()).collect()
    };
    let was = sewn(h.state());
    assert_eq!(was, ["a", "c", "d", "b"], "the shortest way, not as drawn");
    // Run to Next on the second row (c): it's d it runs to, as
    // listed, and the list is as it was. (An object with a command
    // isn't moved about to shorten the way; left to that, its block
    // would be sewn as drawn, and c followed by something else.)
    h.query_all_by_label("After this object").nth(1).unwrap().click();
    h.run_steps(4);
    h.get_by_label("Run to Next").click();
    h.run_steps(4);
    h.state_mut().plan_now();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(sewn(s), was);
    let c = s.ed.doc.object_names().iter().position(|n| n == "c").unwrap();
    assert_eq!(s.ed.doc.shapes[c].params.join, Some(Join::Run));
    assert_eq!(s.ed.undo.len(), 1, "one step");
    // The connection's there, from c to d, for the canvas to show.
    let d = s.ed.doc.object_names().iter().position(|n| n == "d").unwrap();
    let way = s.link_at(c, true);
    assert!(matches!(&way, Some(Link::Way(_))), "{way:?}");
    assert_eq!(s.link_at(d, false), way);
    // The same from the Stitch panel: d cut after, and the list as
    // it was. (An object with a cut isn't moved about either.)
    h.state_mut().set_selection(&[d]);
    h.run_steps(3);
    choose_in_sewing_menu(&mut h, "End", "Trim After");
    h.state_mut().plan_now();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(sewn(s), was);
    let d = s.ed.doc.object_names().iter().position(|n| n == "d").unwrap();
    assert_eq!(s.ed.doc.shapes[d].params.trim, Some(true));
    assert_eq!(s.ed.undo.len(), 2, "one step more");
    h.state_mut().ed.pending_history = Some(crate::app::History::Undo);
    h.run_steps(3);
    // Undone: the order drawn, and sewn the shortest way again.
    h.state_mut().ed.pending_history = Some(crate::app::History::Undo);
    h.run_steps(3);
    h.state_mut().plan_now();
    h.run_steps(3);
    assert_eq!(sewn(h.state()), was);
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.keep.is_none() && s.params.join.is_none()));
}

#[test]
fn a_texts_letters_say_what_the_thread_does_after_them() {
    use zigzag::params::Link;
    let mut s = Studio::with_file(None, None);
    let r = s.run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
    assert!(!r.is_error);
    s.replan();
    let text = 0;
    let cuts = s.ed.design.trim_count();
    assert_eq!(cuts, 3, "a cut between each letter and the next, left to itself");
    assert_eq!(s.ed.doc.glyph_boxes(text).len(), 4);
    let set = |s: &mut Studio, said: Vec<(usize, Link)>| {
        s.ed.doc.shapes[text].params.letters = (!said.is_empty()).then_some(said);
        s.replan();
        (s.ed.design.trim_count(), s.ed.design.blocks[0].runs.len())
    };
    let runs = s.ed.design.blocks[0].runs.len();
    // After the C, run on: one cut the fewer, and a run the fewer.
    assert_eq!(set(&mut s, vec![(0, Link::Run)]), (cuts - 1, runs - 1));
    // Jump: uncut, the pieces as they were.
    assert_eq!(set(&mut s, vec![(0, Link::Jump)]), (cuts - 1, runs));
    // Every letter run on: one piece of thread.
    let all = (0..4).map(|k| (k, Link::Run)).collect();
    assert_eq!(set(&mut s, all).0, 0);
    // None said: as it was.
    assert_eq!(set(&mut s, Vec::new()), (cuts, runs));
    // Kept in the file.
    s.ed.doc.shapes[text].params.letters = Some(vec![(0, Link::Run), (2, Link::Trim)]);
    let again = zigzag::document::Document::from_svg(&s.ed.doc.to_svg().unwrap(), "t", None).unwrap();
    assert_eq!(again.shapes[text].params.letters, Some(vec![(0, Link::Run), (2, Link::Trim)]));
}

/// Where a thread ends, at a change of thread or the design's end, a
/// cut or a stop comes to nothing, so none is offered; one that's set
/// can be taken off. An object's own stop doesn't end its thread.
#[test]
fn nothing_is_offered_after_the_last_object_in_a_thread() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = compact_harness(PanelId::Objects, three_squares());
    let menu = |h: &mut Harness<'_, Studio>, name: &str| {
        let r = layer_row(h, name);
        h.hover_at(r.center());
        h.run_steps(3);
        h.get_by_label("Layer Options").click();
        h.run_steps(6);
        let on = h.query_by_label("Trim After").map(|n| !n.accesskit_node().is_disabled());
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        on
    };
    // Its place only says what's there: a click opens nothing.
    let two = layer_row(&h, "two");
    h.hover_at(two.center());
    h.run_steps(3);
    let place = h.get_by_label("After this object").rect().center();
    h.hover_at(place);
    h.run_steps(2);
    h.drag_at(place);
    h.run_steps(1);
    h.drop_at(place);
    h.run_steps(6);
    assert!(h.query_by_label("Stop").is_none(), "no bar");
    for name in ["one", "two", "three"] {
        assert_eq!(menu(&mut h, name), None, "{name}");
    }
    // Set before (or since moved there): it can be taken off.
    h.state_mut().ed.doc.shapes[1].params.trim = Some(true);
    h.state_mut().plan_now();
    h.run_steps(6);
    assert_eq!(menu(&mut h, "two"), Some(true));
    // Stopped partway through a thread, there's still a cut to set.
    let mut h = compact_harness(PanelId::Objects, three_red_squares());
    h.state_mut().plan_now();
    let first = h.state().ed.design.block_shapes[0][0];
    let name = h.state().ed.names[first].clone();
    h.state_mut().ed.doc.shapes[first].params.stop = Some(true);
    h.state_mut().ed.dirty = true;
    h.run_steps(2);
    h.state_mut().plan_now();
    h.run_steps(6);
    assert_eq!(h.state().ed.design.blocks.len(), 2);
    assert_eq!(menu(&mut h, &name), Some(true));
}

/// While it's set for several, the canvas shows each place it's for:
/// the same as each on its own.
#[test]
fn the_places_after_several_are_those_after_each() {
    let mut doc = three_red_squares();
    doc.shapes[0].params.trim = Some(true);
    doc.shapes[1].params.join = Some(Join::Run);
    let mut h = compact_harness(PanelId::Sequence, doc);
    h.state_mut().plan_now();
    let s = h.state();
    let each: Vec<Link> = (0..3).filter_map(|i| s.link_at(i, true)).collect();
    assert!(each.len() == 2 && matches!(each[..], [Link::Cut(_), Link::Way(_)]), "{each:?}");
    assert_eq!(s.links_after(&[0, 1, 2]), each);
    assert_eq!(s.links_after(&[1]), each[1..]);
}

/// A cut that's the next object's Trim Before is lit after this one, and
/// taken off there: for several selected as for one.
#[test]
fn taking_the_cuts_off_several_takes_off_the_nexts_trim_before() {
    use egui_kittest::kittest::Queryable;
    let mut doc = three_red_squares();
    doc.shapes[0].params.trim = Some(true);
    doc.shapes[2].params.trim_before = Some(true);
    let mut h = compact_harness(PanelId::Objects, doc);
    h.state_mut().set_selection(&[0, 1]);
    h.state_mut().plan_now();
    let two = layer_row(&h, "two").center();
    h.hover_at(two);
    h.run_steps(5);
    h.get_by_label("Layer Options").click();
    h.run_steps(6);
    h.get_by_label("Trim After").click();
    h.run_steps(6);
    let set: Vec<_> = h.state().ed.doc.shapes.iter().map(|s| (s.params.trim, s.params.trim_before)).collect();
    assert_eq!(set, [(None, None); 3]);
}

/// Four lines apart, the first three running stitch and the last a
/// satin, with the Stitch panel open on its own.
fn lines_apart() -> Harness<'static, Studio> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
            <path id="one_run" d="M10 50 L10 10 L20 30" fill="none" stroke="#202020" stroke-width="0.4"/>
            <path id="two_run" d="M30 50 L30 10 L40 30" fill="none" stroke="#202020" stroke-width="0.4"/>
            <path id="three_run" d="M50 50 L50 10 L60 30" fill="none" stroke="#202020" stroke-width="0.4"/>
            <path id="four_satin" d="M75 50 L75 10" fill="none" stroke="#202020" stroke-width="3"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.compact = false;
    h.state_mut().plan_now();
    h.run_steps(5);
    h
}

/// Several selected: what the thread does before and after each is set
/// for them all at once, in one undo step, and where each starts and
/// ends stays its own (issue 178).
#[test]
fn several_objects_are_cut_joined_and_stopped_together() {
    use egui_kittest::kittest::Queryable;
    use zigzag::params::Join;
    let mut h = lines_apart();
    for i in 0..2 {
        let pr = &mut h.state_mut().ed.doc.shapes[i].params;
        (pr.start, pr.end) = (Some(0.9999), Some(0.0));
    }
    h.state_mut().set_selection(&[0, 1, 2]);
    h.state_mut().plan_now();
    h.run_steps(5);
    type Said = (Option<bool>, Option<Join>, Option<bool>, Option<bool>);
    let said = |h: &Harness<'_, Studio>| -> Vec<Said> {
        let mut all: Vec<_> = h.state().ed.doc.shapes.iter()
            .map(|s| (s.uid, (s.params.trim, s.params.join, s.params.trim_before, s.params.stop)))
            .collect();
        all.sort_by_key(|s| s.0);
        all.into_iter().map(|s| s.1).collect()
    };
    let none: Said = (None, None, None, None);
    let steps = h.state().ed.undo.len();

    choose_in_sewing_menu(&mut h, "End", "Trim After");
    let cut: Said = (Some(true), None, None, None);
    assert_eq!(said(&h), [cut, cut, cut, none]);
    assert_eq!(h.state().ed.undo.len(), steps + 1, "one step");
    assert_eq!(h.state().sel_indices().len(), 3, "still selected");
    assert!(sewing_menu_has(&mut h, "End", "Trim After"));
    h.state_mut().plan_now();
    assert!(h.state().ed.design.trim_count() >= 3);

    // A jump takes the cut's place, for each of them; a stop is apart.
    choose_in_sewing_menu(&mut h, "End", "Jump to Next");
    choose_in_sewing_menu(&mut h, "End", "Stop");
    choose_in_sewing_menu(&mut h, "Start", "Trim Before");
    let all: Said = (None, Some(Join::Jump), Some(true), Some(true));
    assert_eq!(said(&h), [all, all, all, none]);
    choose_in_sewing_menu(&mut h, "Start", "Trim Before");
    choose_in_sewing_menu(&mut h, "End", "Stop");
    choose_in_sewing_menu(&mut h, "End", "Automatic");
    assert_eq!(said(&h), [none; 4]);
    for s in h.state().ed.doc.shapes.iter().filter(|s| s.id.starts_with("one") || s.id.starts_with("two")) {
        assert!(s.params.start.unwrap() > 0.99 && s.params.end == Some(0.0), "{}: {:?}", s.id, s.params.start);
    }

    // Its points are one object's to set.
    press_sewing_menu(&mut h, "End");
    assert!(h.query_by_label("Trim After").is_some());
    assert!(h.query_by_label("Set End Point").is_none() && h.query_by_label("Clear End Point").is_none());
    press_sewing_menu(&mut h, "End");

    // Undone, a step at a time, for all of them.
    let undo = |h: &mut Harness<'_, Studio>| {
        h.state_mut().run_action(crate::commands::Action::Undo);
        h.run_steps(3);
    };
    undo(&mut h);
    let jump: Said = (None, Some(Join::Jump), None, None);
    assert_eq!(said(&h), [jump, jump, jump, none]);
    for _ in 0..3 {
        undo(&mut h);
    }
    assert_eq!(said(&h)[..2], [(None, Some(Join::Jump), None, Some(true)); 2][..]);
    for _ in 0..3 {
        undo(&mut h);
    }
    assert_eq!(said(&h), [none; 4]);
    assert_eq!(h.state().ed.undo.len(), steps);
}

/// Where they differ nothing's checked, and what's chosen is for all.
#[test]
fn objects_that_differ_are_set_alike() {
    use zigzag::params::Join;
    let mut h = lines_apart();
    h.state_mut().ed.doc.shapes[0].params.trim = Some(true);
    h.state_mut().ed.doc.shapes[0].params.stop = Some(true);
    h.state_mut().ed.doc.shapes[1].params.join = Some(Join::Run);
    // (With a satin among them: what's after an object is the same
    // whatever its stitch type.)
    h.state_mut().set_selection(&[0, 1, 3]);
    h.state_mut().plan_now();
    h.run_steps(5);
    for row in ["Automatic", "Trim After", "Jump to Next", "Run to Next", "Stop"] {
        assert!(!sewing_menu_has(&mut h, "End", row), "{row}");
    }
    choose_in_sewing_menu(&mut h, "End", "Run to Next");
    assert!(sewing_menu_has(&mut h, "End", "Run to Next"));
    choose_in_sewing_menu(&mut h, "End", "Stop");
    assert!(sewing_menu_has(&mut h, "End", "Stop"));
    for s in &h.state().ed.doc.shapes {
        let of = !s.id.starts_with("three");
        let pr = &s.params;
        assert_eq!((pr.trim, pr.join, pr.stop), (None, of.then_some(Join::Run), of.then_some(true)), "{}", s.id);
    }
}

/// One that's stitched, selected with one that isn't: its Sewing is
/// there, but not its points, which are set with it alone selected.
#[test]
fn a_stitched_object_among_unstitched_ones_has_no_points_to_set() {
    use egui_kittest::kittest::Queryable;
    let mut h = lines_apart();
    h.state_mut().ed.doc.shapes[1].params.kind = Some(Kind::Skip);
    for (sel, points) in [(vec![0, 1], false), (vec![0], true)] {
        h.state_mut().set_selection(&sel);
        h.state_mut().plan_now();
        h.run_steps(5);
        press_sewing_menu(&mut h, "Start");
        assert!(h.query_by_label("Trim Before").is_some());
        assert_eq!(h.query_by_label("Set Start Point").is_some(), points, "{sel:?}");
        press_sewing_menu(&mut h, "Start");
    }
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    choose_in_sewing_menu(&mut h, "End", "Trim After");
    let cut: Vec<_> = h.state().ed.doc.shapes.iter().map(|s| s.params.trim).collect();
    assert_eq!(cut, [Some(true), None, None, None]);
}

/// Reset to Defaults puts back what the panel shows of several, and
/// not where each starts and ends, which it doesn't.
#[test]
fn resetting_several_puts_back_their_sewing() {
    use egui_kittest::kittest::Queryable;
    let mut h = lines_apart();
    for i in 0..3 {
        let pr = &mut h.state_mut().ed.doc.shapes[i].params;
        (pr.trim, pr.stop, pr.trim_before, pr.start) = (Some(true), Some(true), Some(true), Some(0.25));
    }
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    h.get_by_label("Reset to Defaults").click();
    h.run_steps(5);
    let set: Vec<_> = h.state().ed.doc.shapes.iter()
        .map(|s| (s.params.trim, s.params.stop, s.params.trim_before, s.params.start))
        .collect();
    let back = (None, None, None, Some(0.25));
    assert_eq!(set[..3], [back, back, (Some(true), Some(true), Some(true), Some(0.25))]);
}

#[test]
fn layers_and_sequence_show_the_move_and_stop_as_one_button() {
    use egui_kittest::kittest::Queryable;
    for panel in [PanelId::Objects, PanelId::Sequence] {
        let mut doc = three_red_squares();
        let pr = &mut doc.shapes[1].params;
        pr.start = Some(0.1);
        pr.end = Some(0.6);
        let mut h = compact_harness(panel, doc);
        // Point placement alone adds nothing to a resting row.
        assert!(h.query_by_label("After this object").is_none());
        let row = layer_row(&h, "two");
        h.hover_at(row.center());
        h.run_steps(3);
        let single = h.get_by_label("After this object").rect();
        let more = h.get_by_label("Layer Options").rect();
        for action in ["Trim After", "Stop"] {
            // Closing the bar can leave the pointer on a different row.
            h.hover_at(layer_row(&h, "two").center());
            h.run_steps(3);
            h.get_by_label("After this object").click();
            h.run_steps(4);
            h.get_by_label(action).click();
            h.run_steps(5);
        }
        h.hover_at(Pos2::new(300.0, 500.0));
        h.run_steps(4);
        let both = h.get_by_label("After this object").rect();
        assert!(both.width() > single.width());
        assert_eq!(both.right(), single.right());
        assert!(both.right() <= more.left());
        assert_eq!(layer_row(&h, "two").height(), row.height());
        h.hover_at(both.center());
        h.run_steps(45);
        assert!(h.query_by_label("Trim After · Stop").is_some());
        // Both ends open the same pop-up, with independent toggles.
        for x in [both.left() + 6.0, both.right() - 6.0] {
            let at = Pos2::new(x, both.center().y);
            h.hover_at(at);
            h.run_steps(2);
            h.drag_at(at);
            h.run_steps(1);
            h.drop_at(at);
            h.run_steps(5);
            assert!(h.query_by_label("Trim After").is_some());
            assert!(h.query_by_label("Stop").is_some());
            if x < both.center().x {
                h.key_press(egui::Key::Escape);
            } else {
                h.get_by_label("Stop").click();
            }
            h.run_steps(4);
        }
        h.hover_at(Pos2::new(300.0, 500.0));
        h.run_steps(3);
        assert_eq!(h.get_by_label("After this object").rect(), single);
        let pr = &h.state().ed.doc.shapes[1].params;
        assert_eq!((pr.trim, pr.stop), (Some(true), None));
    }
}

#[test]
fn stop_does_not_hide_a_jump_or_run() {
    use egui_kittest::kittest::Queryable;
    for (join, tip) in [(Join::Jump, "Jump to Next · Stop"), (Join::Run, "Run to Next · Stop")] {
        let mut doc = three_red_squares();
        doc.shapes[1].params.join = Some(join);
        doc.shapes[1].params.stop = Some(true);
        let mut h = compact_harness(PanelId::Sequence, doc);
        h.get_by_label("After this object").hover();
        h.run_steps(45);
        assert!(h.query_by_label(tip).is_some(), "{tip}");
    }
}

/// The dot by a changed setting says what it means when it's pointed
/// at, as its label does: in a row of a narrow panel or a wide one,
/// and in a group.
/// A connection taken off is as it was before it: cut, where ZigZag
/// cuts. Its way, changed on the canvas, is kept with the object it
/// goes to, and stayed there, so the thread was still sewn across,
/// with nothing set to take off.
#[test]
fn a_connection_taken_off_takes_its_route_with_it() {
    use crate::app::History;
    use egui_kittest::kittest::{NodeT, Queryable};
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="30mm" viewBox="0 0 80 30">
            <rect id="left" x="0" y="0" width="10" height="10" fill="#aa0000"/>
            <rect id="right" x="60" y="0" width="10" height="10" fill="#aa0000"/>
        </svg>"##;
    let new = || {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 1300.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.state_mut()
            .set_document(zigzag::document::Document::from_svg(SVG, "t", None).unwrap());
        h.state_mut().dock.reveal(PanelId::Sequence);
        h.run_steps(4);
        let order = h.state().sequence_order();
        (h, order[0], order[1])
    };
    let settle = |h: &mut Harness<'static, Studio>| {
        h.run_steps(4);
        h.state_mut().plan_now();
        h.run_steps(3);
    };
    // The route as a drag on the canvas leaves it.
    let route = |h: &mut Harness<'static, Studio>, to: usize| {
        let uid = h.state().ed.doc.shapes[to].uid;
        h.state_mut().set_route(uid, vec![zigzag::params::LinePoint::corner(0.0, 8.0)]);
        settle(h);
        assert_eq!((h.state().ed.design.routes.len(), h.state().ed.design.trim_count()), (1, 0));
    };
    let open = |h: &mut Harness<'static, Studio>| {
        h.query_all_by_label("After this object").next().unwrap().click();
        h.run_steps(4);
    };
    let lit = |h: &Harness<'static, Studio>, what: &str| {
        use egui::accesskit::{Role, Toggled};
        h.query_all_by_label(what)
            .find(|n| n.accesskit_node().role() == Role::Button)
            .map(|n| n.accesskit_node().toggled() == Some(Toggled::True))
            .unwrap()
    };
    let choose = |h: &mut Harness<'static, Studio>, what: &str| {
        h.query_all_by_label(what)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .unwrap()
            .click();
        settle(h);
    };
    let said = |h: &Harness<'static, Studio>, i: usize, j: usize| {
        let s = &h.state().ed.doc.shapes;
        (s[i].params.trim, s[i].params.join, s[j].params.via.is_some())
    };
    for joined in [true, false] {
        for what in ["Run to Next", "Trim After", "Jump to Next"] {
            let (mut h, a, b) = new();
            assert_eq!(h.state().ed.design.trim_count(), 1, "ZigZag cuts it");
            if joined {
                open(&mut h);
                choose(&mut h, "Run to Next");
                assert_eq!(h.state().ed.design.trim_count(), 0);
            }
            route(&mut h, b);
            let (before, steps) = (said(&h, a, b), h.state().ed.undo.len());
            // It's set, and says so: Run, and nothing else.
            open(&mut h);
            assert!(lit(&h, "Run to Next") && !lit(&h, "Trim After") && !lit(&h, "Jump to Next"));
            choose(&mut h, what);
            let now = match what {
                "Run to Next" => (None, None, false),
                "Trim After" => (Some(true), None, false),
                _ => (None, Some(Join::Jump), false),
            };
            assert_eq!(said(&h, a, b), now, "{what}, joined {joined}");
            assert!(h.state().ed.design.routes.is_empty(), "{what}");
            let trims = if what == "Jump to Next" { 0 } else { 1 };
            assert_eq!(h.state().ed.design.trim_count(), trims, "{what}, joined {joined}");
            // One step to undo, the route with it.
            assert_eq!(h.state().ed.undo.len(), steps + 1);
            h.state_mut().apply_history(History::Undo);
            settle(&mut h);
            assert_eq!(said(&h, a, b), before, "{what}, undone");
            assert_eq!(h.state().ed.design.routes.len(), 1);
        }
    }
    // A cut taken off again: ZigZag's to decide, with no route.
    let (mut h, a, b) = new();
    route(&mut h, b);
    for _ in 0..2 {
        open(&mut h);
        choose(&mut h, "Trim After");
    }
    assert_eq!((said(&h, a, b), h.state().ed.design.trim_count()), ((None, None, false), 1));
    // The Stitch panel has it as Run too, and Automatic takes it off;
    // so does Reset to Defaults.
    for reset in [false, true] {
        let (mut h, a, b) = new();
        route(&mut h, b);
        h.state_mut().set_selection(&[a]);
        h.run_steps(4);
        let steps = h.state().ed.undo.len();
        assert!(sewing_menu_has(&mut h, "End", "Run to Next"), "the End menu says Run to Next");
        if reset {
            h.get_by_label("Reset to Defaults").scroll_to_me();
            h.run_steps(20);
            h.get_by_label("Reset to Defaults").click();
        } else {
            choose_in_sewing_menu(&mut h, "End", "Automatic");
        }
        settle(&mut h);
        assert_eq!(said(&h, a, b), (None, None, false), "reset {reset}");
        assert_eq!(h.state().ed.design.trim_count(), 1, "reset {reset}");
        assert_eq!(h.state().ed.undo.len(), steps + 1, "reset {reset}");
        h.state_mut().apply_history(History::Undo);
        settle(&mut h);
        assert_eq!(h.state().ed.design.routes.len(), 1, "reset {reset}: undone");
    }
}
