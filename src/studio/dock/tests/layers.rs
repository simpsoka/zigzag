use super::*;

#[test]
fn merging_from_the_object_menu_does_not_keep_a_stale_shape_index() {
    let mut s = Studio::with_file(None, None);
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <path id="left" d="M10 10 L30 10" fill="none" stroke="#cc0000" stroke-width="0.3"/>
            <path id="right" d="M30 10 L50 10" fill="none" stroke="#cc0000" stroke-width="0.3"/>
        </svg>"##;
    s.set_document(zigzag::document::Document::from_svg(svg, "runs", None).unwrap());
    s.set_selection(&[0, 1]);
    let mut h = Harness::builder()
        .with_size(Vec2::new(600.0, 600.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.object_menu_items(ui, None),
            s,
        );
    h.run_steps(2);
    h.get_by_label("Merge Run Segments").click();
    h.run_steps(2);
    assert_eq!(h.state().ed.doc.shapes.len(), 1);
    assert_eq!(h.state().sel_indices(), vec![0]);
}

#[test]
fn the_merge_row_shows_only_for_two_or_more_run_objects() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="fill" x="5" y="5" width="20" height="20" fill="#cc0000"/>
            <path id="a" d="M10 30 L30 30" fill="none" stroke="#cc0000" stroke-width="0.3"/>
            <path id="b" d="M30 30 L50 30" fill="none" stroke="#cc0000" stroke-width="0.3"/>
            <text id="words" x="5" y="25" font-size="5" fill="#000000">Hi</text>
        </svg>"##;
    let shown = |sel: Vec<&str>| -> bool {
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(svg, "runs", None).unwrap());
        let idx: Vec<usize> = sel
            .iter()
            .map(|name| {
                s.ed
                    .doc
                    .shapes
                    .iter()
                    .position(|sh| sh.id.starts_with(name))
                    .unwrap()
            })
            .collect();
        s.set_selection(&idx);
        let mut h = Harness::builder()
            .with_size(Vec2::new(600.0, 600.0))
            .build_ui_state(|ui, s: &mut Studio| s.object_menu_items(ui, None), s);
        h.run_steps(2);
        h.query_all_by_label("Merge Run Segments").count() > 0
    };
    assert!(!shown(vec!["fill"]));
    assert!(!shown(vec!["words"]));
    assert!(!shown(vec!["a"]));
    assert!(!shown(vec!["fill", "a"]));
    assert!(shown(vec!["a", "b"]));
}

#[test]
fn layers_are_dragged_to_another_place_in_the_sewing_order() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="four" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.state_mut().set_document(doc);
    h.run_steps(4);
    let order = |h: &Harness<'_, Studio>| h.state().ed.names.clone();
    let row = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
    };
    use egui_kittest::kittest::NodeT;
    let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(3);
    };
    assert_eq!(order(&h), ["one", "two", "three", "four"]);
    // What's on top is listed first, the background last.
    assert!(row(&h, "four").top() < row(&h, "three").top());
    assert!(row(&h, "two").top() < row(&h, "one").top());

    // "four" onto the top half of "two": it goes just above it, sewn
    // right after it.
    let (from, onto) = (row(&h, "four"), row(&h, "two"));
    h.hover_at(from.center());
    h.run_steps(1);
    h.drag_at(from.center());
    h.run_steps(1);
    h.hover_at(onto.center() - Vec2::new(0.0, 6.0));
    h.run_steps(2);
    // Under way: nothing moved yet, a copy of the row at the pointer.
    assert!(h.state().dock_ui.layer_drag.is_some());
    assert_eq!(order(&h), ["one", "two", "three", "four"]);
    h.drop_at(onto.center() - Vec2::new(0.0, 6.0));
    h.run_steps(3);
    assert!(h.state().dock_ui.layer_drag.is_none());
    assert_eq!(order(&h), ["one", "two", "four", "three"]);
    assert_eq!(h.state().ed.undo.len(), 1, "one undo step");
    // The order is the file's: it comes back from it.
    let saved = h.state().ed.doc.to_svg().unwrap();
    let again = zigzag::document::Document::from_svg(&saved, "t", None).unwrap();
    assert_eq!(
        zigzag::svg::display_names(&again.shapes),
        ["one", "two", "four", "three"]
    );

    // Onto the bottom half of a row: under it, sewn before it. Below
    // them all: sewn first.
    let (from, onto) = (row(&h, "three"), row(&h, "two"));
    drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["one", "three", "two", "four"]);
    let (from, last) = (row(&h, "four"), row(&h, "one"));
    drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 40.0));
    assert_eq!(order(&h), ["four", "one", "three", "two"]);
    assert_eq!(h.state().ed.undo.len(), 3);

    // Dropped where it is already, or outside the list: nothing, and
    // nothing to undo. A click still just selects.
    let at = row(&h, "one");
    drag(&mut h, at.center(), at.center() + Vec2::new(0.0, 6.0));
    drag(&mut h, at.center(), at.center() - Vec2::new(400.0, 0.0));
    assert_eq!(order(&h), ["four", "one", "three", "two"]);
    assert_eq!(h.state().ed.undo.len(), 3);
    h.get_by_label("three").click();
    h.run_steps(2);
    assert_eq!(h.state().sel_index(), Some(2));

    // Several selected, one of them dragged: they all go, in their
    // own order, and stay selected.
    h.state_mut().set_selection(&[0, 2]);
    h.run_steps(2);
    let (from, onto) = (row(&h, "three"), row(&h, "two"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["one", "two", "four", "three"]);
    let mut sel = h.state().sel_indices();
    sel.sort_unstable();
    assert_eq!(sel, [2, 3]);
    // Undo puts them back.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(order(&h), ["four", "one", "three", "two"]);

    // Escape while dragging calls it off.
    let (from, onto) = (row(&h, "four"), row(&h, "two"));
    h.hover_at(from.center());
    h.run_steps(1);
    h.drag_at(from.center());
    h.run_steps(1);
    h.hover_at(onto.center());
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.drop_at(onto.center());
    h.run_steps(3);
    assert_eq!(order(&h), ["four", "one", "three", "two"]);
}

#[test]
fn a_group_is_dragged_whole_and_dropped_on_as_one() {
    use egui_kittest::kittest::NodeT;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="pair">
              <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
              <rect id="right" x="25" y="5" width="15" height="15" fill="#00a000"/>
            </g>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.state_mut().set_document(doc);
    h.run_steps(4);
    let order = |h: &Harness<'_, Studio>| h.state().ed.names.clone();
    let row = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
    };
    let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(3);
    };
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);
    // (The document's only group starts open; closed, for its row.)
    assert!(h.state().layout.expanded.contains("pair"));
    h.state_mut().layout.expanded.clear();
    h.run_steps(2);
    // The group's row (closed) dragged above "solo": both its layers go.
    let (from, onto) = (row(&h, "pair"), row(&h, "solo"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["solo", "left", "right", "other"]);
    // A layer dropped on the group's top half goes above all of it
    // (sewn after it); on its bottom half, under all of it.
    let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);
    let (from, onto) = (row(&h, "other"), row(&h, "pair"));
    drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["other", "left", "right", "solo"]);
    assert_eq!(h.state().ed.undo.len(), 3);
}

#[test]
fn text_in_separate_layers_and_sequence_has_no_widget_id_clashes() {
    let mut s = Studio::with_file(None, None);
    assert!(
        !s.run_mcp_call(
            "add_text",
            &serde_json::json!({"text":"CAMP","size_mm":15.0})
        )
        .is_error
    );
    s.replan();
    s.dock.separate(PanelId::Sequence);
    s.dock
        .move_panel(PanelId::Sequence, Place::Right, Some(PanelId::Objects));
    s.dock.reveal(PanelId::Sequence);
    s.dock.reveal(PanelId::Objects);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1800., 1100.))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    fn clashes(shape: &egui::Shape) -> Vec<String> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains("use of widget ID") => {
                vec![t.galley.text().to_owned()]
            }
            egui::Shape::Vec(v) => v.iter().flat_map(clashes).collect(),
            _ => Vec::new(),
        }
    }
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    h.ctx.options_mut(|o| o.warn_on_id_clash = true);
    h.run_steps(8);
    assert_eq!(h.query_all_by_label("Letters").count(), 2);
    let assert_no_clashes = |h: &Harness<Studio>| {
        let errors: Vec<_> = h
            .output()
            .shapes
            .iter()
            .flat_map(|s| clashes(&s.shape))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
    };
    assert_no_clashes(&h);
    // Both lists share the text's expanded state, but not widget IDs.
    h.query_all_by_label("Letters").next().unwrap().click();
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("After this letter").count(), 6);
    assert_no_clashes(&h);
}

#[test]
fn a_texts_row_opens_to_its_letters_each_with_a_place_for_the_thread_after_it() {
    use egui_kittest::kittest::Queryable;
    use zigzag::params::Link;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    let r = h.state_mut().run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
    assert!(!r.is_error);
    h.state_mut().replan();
    h.run_steps(4);
    if let Ok(to) = std::env::var("ZIGZAG_WRITE_TEXT_SVG") {
        std::fs::write(to, h.state().ed.doc.to_svg().unwrap()).unwrap();
    }
    let cuts = h.state().ed.design.trim_count();
    assert_eq!(cuts, 3);
    // Shut: the text's one row, and no letters.
    assert_eq!(h.query_all_by_label("After this letter").count(), 0);
    let rows = h.state().object_rows().len();
    h.get_by_label("Letters").click();
    h.run_steps(4);
    // Open: a row for each letter, in the order sewn, each saying the
    // thread's cut after it; but the last, which the text's own row
    // speaks for.
    let visits = h.state().letter_visits(0);
    let mut names: Vec<String> = visits.iter().map(|v| v.label.clone()).collect();
    assert_eq!(visits.len(), 4, "{visits:?}");
    assert!(visits[..3].iter().all(|v| v.after == LetterAfter::Cut), "{visits:?}");
    assert_eq!(visits[3].after, LetterAfter::End);
    names.sort();
    assert_eq!(names, ["A", "C", "M", "P"]);
    assert_eq!(h.state().object_rows().len(), rows + 4);
    assert_eq!(h.query_all_by_label("After this letter").count(), 3);
    // Run to Next on the first letter sewn: kept on the text, by the
    // letter's place in it; a cut the fewer; one undo step.
    let first = visits[0].glyph;
    h.query_all_by_label("After this letter").next().unwrap().click();
    h.run_steps(4);
    h.get_by_label("Run to Next").click();
    h.run_steps(4);
    h.state_mut().plan_now();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(s.ed.doc.shapes[0].params.letters, Some(vec![(first, Link::Run)]));
    assert_eq!(s.ed.design.trim_count(), cuts - 1);
    assert_eq!(s.letter_visits(0)[0].after, LetterAfter::Sewn);
    // The one set, clicked again: off, and cut as before.
    h.query_all_by_label("After this letter").next().unwrap().click();
    h.run_steps(4);
    h.get_by_label("Run to Next").click();
    h.run_steps(4);
    h.state_mut().plan_now();
    h.run_steps(3);
    assert_eq!(h.state().ed.doc.shapes[0].params.letters, None);
    assert_eq!(h.state().ed.design.trim_count(), cuts);
    // The text is a text still.
    assert!(h.state().ed.doc.lettering(0).is_some_and(|t| t.text == "CAMP"));
}

#[test]
fn layers_in_sewing_order_list_and_drop_the_other_way_up() {
    use egui_kittest::kittest::NodeT;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="pair">
              <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
              <rect id="right" x="25" y="5" width="15" height="15" fill="#00a000"/>
            </g>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#0000c0"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#c0a000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.state_mut().set_document(doc);
    h.run_steps(4);
    let order = |h: &Harness<'_, Studio>| h.state().ed.names.clone();
    let row = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
    };
    let drag = |h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2| {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(3);
    };
    // What's on top is at the top, until the panel's menu says
    // otherwise: then what's sewn first is.
    assert!(row(&h, "other").top() < row(&h, "solo").top());
    assert!(row(&h, "solo").top() < row(&h, "pair").top());
    h.get_by_label("Layers menu").click();
    h.run_steps(2);
    h.get_by_label("List in Sewing Order").click();
    h.run_steps(3);
    assert!(h.state().dock.layers_sewing_order);
    assert!(row(&h, "pair").top() < row(&h, "left").top());
    assert!(row(&h, "left").top() < row(&h, "right").top());
    assert!(row(&h, "right").top() < row(&h, "solo").top());
    assert!(row(&h, "solo").top() < row(&h, "other").top());
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);

    // The top half of a row is before it now, the bottom half after,
    // and below them all is last.
    let (from, onto) = (row(&h, "other"), row(&h, "solo"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["left", "right", "other", "solo"]);
    let (from, onto) = (row(&h, "other"), row(&h, "solo"));
    drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);
    let (from, last) = (row(&h, "solo"), row(&h, "other"));
    drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 40.0));
    assert_eq!(order(&h), ["left", "right", "other", "solo"]);
    // A closed group: its top half is before all of it, its bottom
    // half after all of it.
    h.state_mut().layout.expanded.clear();
    h.run_steps(2);
    let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["solo", "left", "right", "other"]);
    let (from, onto) = (row(&h, "solo"), row(&h, "pair"));
    drag(&mut h, from.center(), onto.center() + Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);

    // The arrows under the list move the row the way they point.
    h.state_mut().set_selection(&[2]);
    h.run_steps(2);
    h.get_by_label("Sew earlier").click();
    h.run_steps(3);
    assert_eq!(order(&h), ["left", "solo", "right", "other"]);
    let (up, down) = (
        h.get_by_label("Sew earlier").rect(),
        h.get_by_label("Sew later").rect(),
    );
    assert!(up.left() < down.left(), "up arrow first: earlier");
    h.state_mut().dock.layers_sewing_order = false;
    h.run_steps(2);
    let (up, down) = (
        h.get_by_label("Sew later").rect(),
        h.get_by_label("Sew earlier").rect(),
    );
    assert!(up.left() < down.left(), "up arrow first: later");
    h.get_by_label("Sew later").click();
    h.run_steps(3);
    assert_eq!(order(&h), ["left", "right", "solo", "other"]);
}

#[test]
fn a_group_with_other_layers_between_its_own_is_listed_in_runs_each_its_own_part() {
    let rect = |id: &str, x: u32| {
        format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}{}{}</g>{}</svg>"##,
        rect("a", 5),
        rect("b", 20),
        rect("c", 35),
        rect("d", 50),
        rect("e", 65),
    );
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
    s.layout.expanded.clear();
    let rows = |s: &Studio| -> Vec<(usize, usize)> {
        s.object_rows()
            .iter()
            .map(|r| match r {
                ObjRow::Group { members, part, .. } => (part.len(), members.len()),
                ObjRow::Item { .. } | ObjRow::Letter { .. } => (0, 0),
            })
            .collect()
    };
    // Together: one row, all of it. (The layer beside it is on top.)
    assert_eq!(rows(&s), [(0, 0), (4, 4)]);
    // The other layer sewn between its second and third: a row for
    // each run, saying how much of the group it is.
    s.ed.doc.shapes[2..].rotate_right(1);
    assert_eq!(rows(&s), [(2, 4), (0, 0), (2, 4)]);
    let listed: Vec<Vec<usize>> = s
        .object_rows()
        .into_iter()
        .filter_map(|r| match r {
            ObjRow::Group { part, .. } => Some(part),
            ObjRow::Item { .. } | ObjRow::Letter { .. } => None,
        })
        .collect();
    assert_eq!(listed, [vec![4, 3], vec![1, 0]]);
    // A click on the canvas selects the run its object is in, as the
    // list shows it (⌘-click, the one object).
    let mut clicked = |i: usize, direct: bool| {
        s.click_select(i, false, direct);
        let mut sel = s.sel_indices();
        sel.sort();
        sel
    };
    assert_eq!(clicked(0, false), [0, 1]);
    assert_eq!(clicked(4, false), [3, 4]);
    assert_eq!(clicked(4, true), [4]);
    assert_eq!(clicked(2, false), [2], "the layer between, alone");
    s.set_selection(&[]);
    // And the rows say so.
    let mut h = Harness::builder()
        .with_size(Vec2::new(300.0, 400.0))
        .build_ui_state(|ui, s: &mut Studio| s.objects_body(ui, false), s);
    h.run_steps(3);
    assert_eq!(h.state().dock_ui.thumbs.len(), 3, "a picture for each row");
    // A click on a run's row selects that run, not the rest of the
    // group listed elsewhere.
    h.query_all_by_label("set").next().unwrap().click();
    h.run_steps(3);
    let mut picked = h.state().sel_indices();
    picked.sort();
    assert_eq!(picked, [3, 4]);
    // And a run opens and shuts on its own: the other stays as it was.
    let open = |h: &Harness<'_, Studio>| -> Vec<bool> {
        h.state()
            .object_rows()
            .iter()
            .filter_map(|r| match r {
                ObjRow::Group { open, .. } => Some(*open),
                ObjRow::Item { .. } | ObjRow::Letter { .. } => None,
            })
            .collect()
    };
    assert_eq!(open(&h), [false, false]);
    h.state_mut().toggle_run("set", 4);
    assert_eq!(open(&h), [true, false]);
    assert_eq!(h.state().object_rows().len(), 5, "two rows more");
    // And stays open as its layers are sewn in another order (it's the
    // run that's open, whichever of them is first).
    h.state_mut().ed.doc.shapes.swap(3, 4);
    assert_eq!(open(&h), [true, false]);
    h.state_mut().ed.doc.shapes.swap(3, 4);
    // (Open as a whole, as an entered group is: shutting one run
    // leaves the other open.)
    h.state_mut().layout.expanded.clear();
    h.state_mut().layout.expanded.insert("set".into());
    assert_eq!(open(&h), [true, true]);
    h.state_mut().toggle_run("set", 0);
    assert_eq!(open(&h), [true, false]);
    // A rename, undone or redone, preserves each run separately.
    h.state_mut().rename_group("set", "Wings");
    assert_eq!(open(&h), [true, false]);
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    assert_eq!(open(&h), [true, false]);
    assert!(h.state_mut().apply_history(crate::app::History::Redo));
    assert_eq!(open(&h), [true, false]);
}

#[test]
fn layers_go_into_groups_and_out_of_them_and_groups_are_made_and_merged() {
    use crate::commands::Action;
    let rect = |id: &str, x: u32| {
        format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}</g><g id="pair" transform="translate(0 12)">{}{}</g>{}</svg>"##,
        rect("a", 5),
        rect("b", 20),
        rect("c", 35),
        rect("d", 50),
        rect("e", 65),
    );
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
    // (By the first word of its id: the rest is its place in the order.)
    let word = |x: &zigzag::svg::Shape| x.id.split('_').next().unwrap_or("").to_string();
    let at = |s: &Studio, id: &str| s.ed.doc.shapes.iter().position(|x| word(x) == id).unwrap();
    let group = |s: &Studio, id: &str| s.shown_group(at(s, id));
    let order = |s: &Studio| -> String { s.ed.doc.shapes.iter().map(word).collect() };
    let place = |s: &Studio, id: &str| {
        let b = crate::app::shape_bounds(&s.ed.doc.shapes[at(s, id)]);
        ((b.min.x * 10.0).round(), (b.min.y * 10.0).round())
    };
    let places = |s: &Studio| ["a", "b", "c", "d", "e"].map(|id| place(s, id));
    let was = places(&s);
    assert_eq!(order(&s), "abcde");
    // A layer dropped among a group's: in the group, sewn there.
    let undo = s.ed.undo.len();
    assert!(s.drop_layers(&[at(&s, "e")], at(&s, "b"), Some("set")));
    assert_eq!(group(&s, "e").as_deref(), Some("set"));
    assert_eq!((order(&s).as_str(), s.ed.undo.len()), ("aebcd", undo + 1));
    assert_eq!(places(&s), was, "where it was on the cloth");
    // And dropped out at the end: in no group.
    assert!(s.drop_layers(&[at(&s, "e")], 5, None));
    assert_eq!((group(&s, "e"), order(&s).as_str()), (None, "abcde"));
    // A group's layers dropped into another: the two are one, and the
    // one they left is gone (they were turned in it: here as before).
    let pair = [at(&s, "c"), at(&s, "d")];
    assert!(s.drop_layers(&pair, at(&s, "b") + 1, Some("set")));
    for id in ["a", "b", "c", "d"] {
        assert_eq!(group(&s, id).as_deref(), Some("set"), "{id}");
    }
    assert!(!s.ed.doc.to_svg().unwrap().contains("id=\"pair\""));
    assert_eq!(places(&s), was);
    // Ungroup: the selected ones, out.
    s.set_selection(&[at(&s, "c"), at(&s, "d")]);
    assert!(s.action_enabled(Action::Ungroup));
    s.run_action(Action::Ungroup);
    assert_eq!((group(&s, "c"), group(&s, "d")), (None, None));
    assert_eq!(group(&s, "a").as_deref(), Some("set"));
    assert!(!s.action_enabled(Action::Ungroup), "they're in none now");
    // Group: a new one of the selection, sewn together where the last is.
    s.set_selection(&[at(&s, "a"), at(&s, "d")]);
    assert!(s.action_enabled(Action::Group));
    s.run_action(Action::Group);
    let made = group(&s, "d").expect("a group");
    // (At the top, as one of them was: the other leaves its group.)
    assert_eq!(s.ed.doc.shapes[at(&s, "a")].groups, [made.clone()]);
    assert_eq!(order(&s), "bcade");
    assert_eq!(places(&s), was);
    let mut picked = s.sel_indices();
    picked.sort();
    assert_eq!(picked, [at(&s, "a"), at(&s, "d")], "the group, selected");
    // Each of those was one step, undone one at a time.
    s.apply_history(crate::app::History::Undo);
    assert_eq!(group(&s, "d"), None);
    s.apply_history(crate::app::History::Undo);
    assert_eq!(group(&s, "d").as_deref(), Some("set"));
    // And it comes back from the file as it is.
    let again =
        zigzag::document::Document::from_svg(&s.ed.doc.to_svg().unwrap(), "t", None).unwrap();
    assert_eq!(
        again.shapes.iter().map(|x| x.groups.clone()).collect::<Vec<_>>(),
        s.ed.doc.shapes.iter().map(|x| x.groups.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn a_layer_dragged_onto_a_groups_row_goes_into_it_and_beside_one_in_no_group_comes_out() {
    let rect = |id: &str, x: u32| {
        format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40"><g id="set">{}{}</g>{}{}</svg>"##,
        rect("a", 5),
        rect("b", 20),
        rect("e", 65),
        rect("f", 80),
    );
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
    s.layout.expanded.clear();
    // (The rows' names, kept as the frame would keep them.)
    let mut h = Harness::builder()
        .with_size(Vec2::new(300.0, 400.0))
        .build_ui_state(
            |ui, s: &mut Studio| {
                s.ed.names = s.ed.doc.object_names();
                s.objects_body(ui, false)
            },
            s,
        );
    h.run_steps(3);
    let at = |h: &Harness<'_, Studio>, id: &str| {
        h.state()
            .ed.doc
            .shapes
            .iter()
            .position(|x| x.id.split('_').next() == Some(id))
            .unwrap()
    };
    // Onto the middle of the shut group's row: into it.
    let (from, onto) = (h.get_by_label("e").rect(), h.get_by_label("set").rect());
    drag(&mut h, from.center(), onto.center());
    assert_eq!(h.state().shown_group(at(&h, "e")).as_deref(), Some("set"));
    assert_eq!(h.state().group_members("set").len(), 3);
    assert!(h.query_by_label("e").is_none(), "in the group, which is shut");
    // Open, and one of its layers dragged up beside the layer above
    // it, which is in no group: out of it.
    h.state_mut().toggle_run("set", 0);
    h.run_steps(3);
    let (from, beside) = (h.get_by_label("b").rect(), h.get_by_label("f").rect());
    drag(&mut h, from.center(), beside.center() - Vec2::new(0.0, 8.0));
    assert_eq!(h.state().shown_group(at(&h, "b")), None);
    assert_eq!(h.state().group_members("set").len(), 2);
}

#[test]
fn a_documents_only_group_starts_open() {
    let open = |body: &str| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">{body}</svg>"##
        );
        let mut s = Studio::with_file(None, None);
        s.set_document(zigzag::document::Document::from_svg(&svg, "t", None).unwrap());
        let mut open: Vec<String> = s.layout.expanded.iter().cloned().collect();
        open.sort();
        open
    };
    let rect = |id: &str, x: u32| {
        format!(r##"<rect id="{id}" x="{x}" y="5" width="10" height="10" fill="#c00000"/>"##)
    };
    let (a, b, c, d) = (rect("a", 5), rect("b", 20), rect("c", 35), rect("d", 50));
    // The whole design in one group, or one group with layers beside it.
    assert_eq!(open(&format!(r#"<g id="all">{a}{b}{c}</g>"#)), ["all"]);
    assert_eq!(open(&format!(r#"<g id="pair">{a}{b}</g>{c}"#)), ["pair"]);
    // Nothing in it but another group: that one too, and no further
    // once there's a choice.
    assert_eq!(
        open(&format!(
            r#"<g id="outer"><g id="inner"><g id="p">{a}{b}</g><g id="q">{c}{d}</g></g></g>"#
        )),
        ["inner", "outer"]
    );
    // Two groups, or none: as they were, closed.
    assert!(open(&format!(r#"<g id="one">{a}{b}</g><g id="two">{c}{d}</g>"#)).is_empty());
    assert!(open(&format!("{a}{b}")).is_empty());
    // The next document doesn't keep the last one's open groups.
    let mut s = Studio::with_file(None, None);
    s.layout.expanded.insert("stale".into());
    s.set_document(zigzag::document::Document::empty());
    assert!(s.layout.expanded.is_empty());
}

#[test]
fn moving_layers_keeps_their_own_order() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="20" y="5" width="10" height="10" fill="#00a000"/>
            <rect id="c" x="35" y="5" width="10" height="10" fill="#0000c0"/>
            <rect id="d" x="50" y="5" width="10" height="10" fill="#c0a000"/>
            <rect id="e" x="65" y="5" width="10" height="10" fill="#00a0c0"/>
        </svg>"##;
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
    s.replan();
    let order = |s: &Studio| {
        s.ed.doc
            .shapes
            .iter()
            .map(|x| x.id.clone())
            .collect::<Vec<_>>()
    };
    assert!(s.move_layers(&[3, 1], 0));
    assert_eq!(order(&s), ["b", "d", "a", "c", "e"]);
    assert!(s.move_layers(&[0, 1], 5));
    assert_eq!(order(&s), ["a", "c", "e", "b", "d"]);
    assert!(s.move_layers(&[0, 4], 2));
    assert_eq!(order(&s), ["c", "a", "d", "e", "b"]);
    // Where they are already (before themselves, or just after).
    assert!(!s.move_layers(&[1, 2], 1));
    assert!(!s.move_layers(&[1, 2], 3));
    assert!(!s.move_layers(&[], 0));
    assert!(!s.move_layers(&[9], 0));
    assert_eq!(s.ed.undo.len(), 3);
}

#[test]
fn a_double_click_on_a_layers_name_renames_it_and_nothing_less_does() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="30mm" viewBox="0 0 60 30">
            <rect id="patch" x="5" y="5" width="20" height="20" fill="#203040"/>
            <rect id="stripe_satin" x="30" y="5" width="20" height="3" fill="#c00000"/>
        </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
    // (Frames a sixtieth of a second apart, so two clicks can be a
    // double-click or not by how many frames lie between them.)
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.state_mut().set_document(doc);
    h.run_steps(4);
    // Longer than a double-click takes.
    const A_WHILE: usize = 45;
    // Where a row's name is, and where its thread dot is.
    let row = |h: &Harness<'_, Studio>, name: &str| h.get_by_label(name).rect();
    // (Past the eye and lock columns at the row's left.)
    let on_name = |r: Rect| Pos2::new(r.left() + GUTTER + 70.0, r.center().y);
    let on_dot = |r: Rect| Pos2::new(r.left() + GUTTER + 29.0, r.center().y);
    let click = |h: &mut Harness<'_, Studio>, at: Pos2, times: usize| {
        h.hover_at(at);
        h.run_steps(1);
        for _ in 0..times {
            h.drag_at(at);
            h.run_steps(1);
            h.drop_at(at);
            h.run_steps(1);
        }
        h.run_steps(3);
    };
    let patch = on_name(row(&h, "patch"));
    // One click selects. So does another, a while later: clicking a
    // selected layer again is not asking to rename it.
    click(&mut h, patch, 1);
    assert_eq!(h.state().sel_index(), Some(0));
    assert!(h.state().renaming.is_none());
    h.run_steps(A_WHILE);
    click(&mut h, patch, 1);
    assert!(h.state().renaming.is_none(), "a slow second click");
    h.run_steps(A_WHILE);
    // Nor is a double-click off the name (on the thread dot).
    let dot = on_dot(row(&h, "patch"));
    click(&mut h, dot, 2);
    assert!(h.state().renaming.is_none(), "a double-click on the dot");
    h.run_steps(A_WHILE);
    assert!(h.query_by_label("Layer name").is_none());
    // A double-click on the name: a field, with the name in it.
    click(&mut h, patch, 2);
    assert_eq!(
        h.state().renaming.as_ref().map(|r| (r.0.clone(), r.1.as_str())),
        Some((RenameOf::Object(h.state().ed.doc.shapes[0].uid), "patch"))
    );
    assert!(h.query_by_label("Layer name").is_some());
    // Typing replaces it (it was selected); Enter keeps the new name.
    h.get_by_label("Layer name").type_text("Front Patch");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.state().renaming.is_none());
    assert_eq!(h.state().ed.names[0], "Front Patch");
    assert!(h.state().ed.modified);
    assert!(h.query_by_label("Front Patch").is_some());
    assert!(h.state().ed.doc.to_svg().unwrap().contains("id=\"Front_Patch"));
    // One undo step.
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    h.state_mut().replan();
    h.run_steps(3);
    assert_eq!(h.state().ed.names[0], "patch");
    // Escape leaves the name alone; so does a name that's a stitch
    // setting, with a word about why.
    h.run_steps(A_WHILE);
    let stripe = on_name(row(&h, "stripe"));
    click(&mut h, stripe, 2);
    assert!(h.state().renaming.is_some());
    h.get_by_label("Layer name").type_text("Never Mind");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.state().renaming.is_none());
    assert_eq!(h.state().ed.names[1], "stripe");
    h.run_steps(A_WHILE);
    click(&mut h, stripe, 2);
    h.get_by_label("Layer name").type_text("fill");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().ed.names[1], "stripe");
    assert_eq!(h.state().ed.doc.shapes[1].params.kind, Some(Kind::Satin));
    assert!(
        h.state().ws.status.contains("stitch setting"),
        "{}",
        h.state().ws.status
    );
}

fn rename_fixture(extra_rows: usize) -> Harness<'static, Studio> {
    let mut svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <g id="pair">
              <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
              <rect id="right" x="25" y="5" width="15" height="15" fill="#00a000"/>
            </g>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#0000c0"/>"##
        .to_string();
    for i in 0..extra_rows {
        svg.push_str(&format!(
            r##"<rect id="extra{i}" x="{i}" y="22" width="2" height="2" fill="#0000c0"/>"##
        ));
    }
    svg.push_str("</svg>");
    let doc = zigzag::document::Document::from_svg(&svg, "t", None).unwrap();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Objects);
    h.state_mut().set_document(doc);
    h.run_steps(4);
    h
}

fn rename_pair_from_menu(h: &mut Harness<'_, Studio>) {
    let at = layer_row(h, "pair").center();
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(3);
    h.get_by_label("Rename").click();
    h.run_steps(4);
}

#[test]
fn group_menu_renames_the_group_even_with_a_locked_child() {
    for compact in [false, true] {
        let mut h = rename_fixture(0);
        h.state_mut().prefs.compact = compact;
        h.state_mut().ed.doc.shapes[0].params.lock = Some(true);
        h.run_steps(4);
        rename_pair_from_menu(&mut h);
        assert!(matches!(&h.state().renaming, Some((RenameOf::Group(g, _), _, _)) if g == "pair"));
        h.get_by_label("Layer name").type_text("Wings");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().ed.doc.shapes[1].groups, ["Wings"]);
        assert_eq!(h.state().ed.names[1], "right");
    }
}

#[test]
fn f2_reveals_an_offscreen_group_and_preserves_its_open_state() {
    for open in [false, true] {
        let mut h = rename_fixture(60);
        if !open {
            h.state_mut().toggle_run("pair", 0);
        }
        h.state_mut().set_selection(&[0, 1]);
        h.run_steps(5);
        assert!(h.query_by_label("pair").is_none());
        h.key_press(egui::Key::F2);
        h.run_steps(30);
        h.get_by_label("Layer name").type_text("Wings");
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().ed.doc.shapes[0].groups, ["Wings"]);
        assert_eq!(h.state().run_open("Wings", 0), open);
    }
}

#[test]
fn f2_opens_layers_from_icons_and_escape_cancels_rename() {
    let mut h = rename_fixture(0);
    h.state_mut().dock.iconic = [true, true];
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(5);
    h.key_press(egui::Key::F2);
    h.run_steps(15);
    h.get_by_label("Layer name").type_text("Wings");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.state().renaming.is_none());
    assert_eq!(h.state().ed.doc.shapes[0].groups, ["pair"]);
}

/// A group is renamed as an object is: a double-click on its name in
/// Layers (on the rest of its row it opens and closes), F2, or Rename
/// in its row's menu. Its row stays open under its new name.
#[test]
fn a_group_is_renamed_by_double_click_f2_and_its_menu() {
    let mut h = rename_fixture(0);
    const A_WHILE: usize = 45;
    let click = |h: &mut Harness<'_, Studio>, at: Pos2, times: usize| {
        h.hover_at(at);
        h.run_steps(1);
        for _ in 0..times {
            h.drag_at(at);
            h.run_steps(1);
            h.drop_at(at);
            h.run_steps(1);
        }
        h.run_steps(3);
    };
    let uid = |h: &Harness<'_, Studio>, i: usize| h.state().ed.doc.shapes[i].uid;
    assert!(h.state().layout.expanded.contains("pair"));
    // A double-click on the group's name: a field with its name in it,
    // and the group stays open.
    let pair = layer_row(&h, "pair");
    let name = Pos2::new(pair.left() + GUTTER + 70.0, pair.center().y);
    click(&mut h, name, 2);
    assert!(
        matches!(&h.state().renaming, Some((RenameOf::Group(g, _), name, _)) if g == "pair" && name == "pair"),
        "{:?}",
        h.state().renaming
    );
    assert!(h.state().layout.expanded.contains("pair"), "not closed");
    h.get_by_label("Layer name").type_text("Wings");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.state().renaming.is_none());
    assert_eq!(h.state().group_label(&h.state().ed.doc.shapes[0].groups[0]), "Wings");
    assert!(h.state().ed.doc.to_svg().unwrap().contains("id=\"Wings\""));
    // (Still open, under its new id.)
    assert!(h.state().layout.expanded.contains("Wings"));
    assert!(layer_row(&h, "Wings").height() > 0.0);
    // One undo step.
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    h.run_steps(3);
    assert_eq!(h.state().group_label(&h.state().ed.doc.shapes[0].groups[0]), "pair");
    assert!(h.state().run_open("pair", 0));
    assert!(h.state_mut().apply_history(crate::app::History::Redo));
    assert!(h.state().run_open("Wings", 0));
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    // F2 with one object selected: its name.
    h.run_steps(A_WHILE);
    h.state_mut().set_selection(&[2]);
    h.run_steps(2);
    h.key_press(egui::Key::F2);
    h.run_steps(4);
    assert_eq!(
        h.state().renaming.as_ref().map(|r| r.0.clone()),
        Some(RenameOf::Object(uid(&h, 2)))
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.state().renaming.is_none());
    assert_eq!(h.state().ed.names[2], "solo");
    // F2 with the group selected (its row clicked): the group's.
    h.run_steps(A_WHILE);
    h.state_mut().set_selection(&[0, 1]);
    h.run_steps(2);
    h.key_press(egui::Key::F2);
    h.run_steps(4);
    assert!(matches!(h.state().renaming, Some((RenameOf::Group(..), _, _))));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    // Rename in the group row's menu.
    h.run_steps(A_WHILE);
    rename_pair_from_menu(&mut h);
    assert!(matches!(h.state().renaming, Some((RenameOf::Group(..), _, _))));
    h.get_by_label("Layer name").type_text("Left and right");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().group_label(&h.state().ed.doc.shapes[0].groups[0]), "Left and right");
    // Nothing to rename: several objects that aren't a group.
    h.state_mut().set_selection(&[1, 2]);
    assert!(!h.state().action_enabled(crate::commands::Action::Rename));
}
