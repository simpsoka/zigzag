use super::*;

#[test]
fn the_sequence_view_lists_color_blocks_and_drags_them() {
    use egui_kittest::kittest::NodeT;
    // Two reds one after another (one block), a green and a blue.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="right" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#0000c0"/>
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
    let order = |h: &Harness<'_, Studio>| h.state().ed.names.clone();
    let row = |h: &Harness<'_, Studio>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
            .unwrap()
            .rect()
    };
    // A block's bar: its number, and its thread's name.
    let bar = |h: &Harness<'_, Studio>, k: usize, c: [u8; 3]| {
        let (_, name, number) = crate::threads::nearest(h.state().brand, c);
        format!("{k}  {}", crate::threads::label(name, number))
    };
    let (red, green, blue) = ([0xc0, 0, 0], [0, 0xa0, 0], [0, 0, 0xc0]);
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
    let click_at = |h: &mut Harness<'_, Studio>, at: Pos2| {
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(2);
    };
    // A tab beside Layers.
    h.get_by_label("Sequence tab").click();
    h.run_steps(3);
    assert_eq!(
        h.state().dock.active[PanelId::Objects.index()],
        Some(PanelId::Sequence)
    );
    // Three blocks in the order sewn, each with what it sews under it.
    let blocks = h.state().sequence_blocks();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].0, Some(red));
    assert_eq!(blocks[0].1.len(), 2);
    let (b1, b2, b3) = (bar(&h, 1, red), bar(&h, 2, green), bar(&h, 3, blue));
    assert!(row(&h, &b1).top() < row(&h, "left").top());
    assert!(row(&h, "left").top() < row(&h, &b2).top());
    assert!(row(&h, "right").top() < row(&h, &b2).top());
    assert!(row(&h, &b2).top() < row(&h, "solo").top());
    assert!(row(&h, "solo").top() < row(&h, &b3).top());
    assert!(row(&h, &b3).top() < row(&h, "other").top());

    // A click on a bar selects what its thread sews there.
    let at = row(&h, &b1).center();
    click_at(&mut h, at);
    assert_eq!(h.state().sel_indices().len(), 2);

    // An object dragged above the first bar is sewn first: a block of
    // its own, and the others are numbered after it.
    let (from, onto) = (row(&h, "other"), row(&h, &b1));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h)[0], "other");
    assert_eq!(h.state().sequence_blocks()[0].0, Some(blue));
    // A bar dragged takes everything it sews: the reds to the end.
    let (from, last) = (row(&h, &bar(&h, 2, red)), row(&h, "solo"));
    drag(&mut h, from.center(), last.center() + Vec2::new(0.0, 6.0));
    assert_eq!(order(&h)[..2], ["other", "solo"]);
    let colors: Vec<_> = h.state().sequence_blocks().iter().map(|b| b.0).collect();
    assert_eq!(colors, [Some(blue), Some(green), Some(red)]);

    // The arrows: up is earlier, and takes the object past its
    // neighbour (here into a block of its own between the others).
    h.state_mut().set_selection(&[1]);
    h.run_steps(2);
    h.get_by_label("Sew earlier").click();
    h.run_steps(3);
    assert_eq!(order(&h)[..2], ["solo", "other"]);

    // A bar closes over its objects.
    let reds = bar(&h, 3, red);
    let at = row(&h, &reds).left_center() + Vec2::new(GUTTER + 10.0, 0.0);
    click_at(&mut h, at);
    assert!(h.query_by_label("left").is_none());
    assert!(h.query_by_label(&reds).is_some());

    // In cap order the plan decides: nothing moves.
    h.state_mut().ed.doc.settings.hat_order = true;
    h.run_steps(3);
    let was = order(&h);
    let (from, onto) = (row(&h, "other"), row(&h, "solo"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(order(&h), was);

    // Back to the stack: the same objects, the top one first.
    h.state_mut().ed.doc.settings.hat_order = false;
    h.get_by_label("Layers tab").click();
    h.run_steps(3);
    assert!(h.query_by_label(&reds).is_none());
}

#[test]
fn a_sequence_put_in_order_by_hand_stays_so() {
    use egui_kittest::kittest::NodeT;
    // Four of one thread, listed zigzag across the hoop: the plan
    // sews them the shortest way round (a, b, c, d by where they are).
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="c" x="55" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="b" x="30" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="d" x="80" y="5" width="12" height="12" fill="#c00000"/>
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
    let sewn = |h: &Harness<'_, Studio>| -> Vec<String> {
        let s = h.state();
        s.ed.design.sew_order.iter().map(|&i| s.ed.names[i].clone()).collect()
    };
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
        h.run_steps(4);
    };
    assert_eq!(sewn(&h), ["a", "b", "c", "d"]);
    // (The Threads panel stays as it is: it lists each thread once.)
    h.get_by_label("Sequence tab").click();
    h.run_steps(3);
    assert!(!h.state().dock.collapsed(PanelId::Threads));
    // The list is the order sewn, not the document's.
    assert!(row(&h, "b").top() < row(&h, "c").top());

    // d dragged above b is sewn there, and the block keeps the order
    // listed: the document's now, and every object's to keep.
    let (from, onto) = (row(&h, "d"), row(&h, "b"));
    drag(&mut h, from.center(), onto.center() - Vec2::new(0.0, 6.0));
    assert_eq!(h.state().ed.names, ["a", "d", "b", "c"]);
    assert_eq!(sewn(&h), ["a", "d", "b", "c"]);
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.keep == Some(true)));
    assert!(row(&h, "d").top() < row(&h, "b").top());
    // The arrows too.
    h.state_mut().set_selection(&[3]);
    h.run_steps(2);
    h.get_by_label("Sew earlier").click();
    h.run_steps(4);
    assert_eq!(sewn(&h), ["a", "d", "c", "b"]);
    // It's saved with the design.
    let saved = h.state().ed.doc.to_svg().unwrap();
    let again = zigzag::document::Document::from_svg(&saved, "t", None).unwrap();
    assert!(again.shapes.iter().all(|s| s.params.keep == Some(true)));

    // The panel's menu puts it back: the shortest way round again.
    h.get_by_label("Sequence menu").click();
    h.run_steps(2);
    h.get_by_label("Reset Sequence Order").click();
    h.run_steps(4);
    assert!(h.state().ed.doc.shapes.iter().all(|s| s.params.keep.is_none()));
    assert_eq!(sewn(&h), ["a", "b", "c", "d"]);

    // An object that stops the machine ends its block: what's sewn
    // after it, in the same thread, is a block of its own, marked.
    assert_eq!(h.state().sequence_blocks().len(), 1);
    assert!(h.query_by_label_contains("stop").is_none());
    h.state_mut().ed.doc.shapes[1].params.stop = Some(true);
    h.state_mut().replan();
    h.run_steps(3);
    assert_eq!(h.state().sequence_blocks().len(), 2);
    assert!(h.query_by_label_contains("· stop").is_some());
    // Under the list: the blocks and the trims.
    assert!(h.query_by_label_contains("2 color blocks ·").is_some());
}

#[test]
fn an_appliques_steps_in_one_thread_are_under_one_bar() {
    use egui_kittest::kittest::Queryable;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <rect id="patch_applique_material=1" x="5" y="5" width="20" height="20" fill="#c00000"/>
        </svg>"##;
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
    h.state_mut().set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.state_mut().replan();
    h.state_mut().set_selection(&[0]);
    h.state_mut().break_apart_applique_selected(zigzag::document::Sewn::Apart);
    h.state_mut().replan();
    h.run_steps(4);
    // Four blocks at the machine, a stop between them, one bar here.
    let bars = |h: &Harness<'_, Studio>| -> Vec<(Option<(usize, usize)>, usize)> {
        h.state()
            .sequence_rows()
            .iter()
            .filter_map(|r| match r {
                ObjRow::Group { block: Some(b), part, .. } => Some((b.at, part.len())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(h.state().sequence_blocks().len(), 4);
    assert_eq!(bars(&h), [(Some((1, 4)), 4)]);
    assert!(h.query_by_label_contains("· stop").is_none());
    assert!(h.query_by_label_contains("4 color blocks ·").is_some());
    // The cover in a thread of its own has a bar of its own.
    h.state_mut().ed.doc.shapes[3].color = [0, 0, 0xc0];
    h.state_mut().replan();
    h.run_steps(4);
    assert_eq!(bars(&h), [(Some((1, 3)), 3), (Some((4, 4)), 1)]);
}

#[test]
fn the_sequence_holds_its_order_while_the_plan_is_behind() {
    // Four of one thread, sewn the shortest way round: a, b, c, d.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="c" x="55" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="b" x="30" y="5" width="12" height="12" fill="#c00000"/>
            <rect id="d" x="80" y="5" width="12" height="12" fill="#c00000"/>
        </svg>"##;
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
    s.replan();
    let listed = |s: &Studio| -> Vec<String> {
        let names = s.ed.doc.object_names();
        s.sequence_blocks()
            .iter()
            .flat_map(|b| b.1.iter().map(|&i| names[i].clone()))
            .collect()
    };
    let at = |s: &Studio, name: &str| {
        s.ed.doc.object_names().iter().position(|n| n == name).unwrap()
    };
    assert_eq!(listed(&s), ["a", "b", "c", "d"]);
    // d is put before b. A big design's plan comes later, off this
    // thread: until it does, the one shown is of the document as it
    // was, and the list is as it was put, not that plan's places read
    // off the objects now there.
    assert!(s.sequence_move(&[at(&s, "d")], at(&s, "b")));
    assert!(!s.plan_is_current());
    assert_eq!(listed(&s), ["a", "d", "b", "c"]);
    // Another move before the plan's here moves what's listed.
    assert!(s.sequence_move(&[at(&s, "c")], at(&s, "d")));
    assert_eq!(s.ed.doc.object_names(), ["a", "c", "d", "b"]);
    assert_eq!(listed(&s), ["a", "c", "d", "b"]);
    assert!(s.ed.doc.shapes.iter().all(|x| x.params.keep == Some(true)));
    s.replan();
    assert_eq!(listed(&s), ["a", "c", "d", "b"]);
}

#[test]
fn the_sequence_numbers_its_bars_as_the_machine_numbers_its_blocks() {
    // A red square wholly under a blue one (it sews nothing), a band,
    // and a red square again, over the band's end (so after it).
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="under" x="8" y="8" width="10" height="10" fill="#c00000"/>
            <rect id="over" x="5" y="5" width="16" height="16" fill="#0000c0"/>
            <rect id="band" x="30" y="5" width="30" height="4" fill="#00a000"/>
            <rect id="last" x="55" y="5" width="15" height="15" fill="#c00000"/>
        </svg>"##;
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
    s.replan();
    let names = s.ed.doc.object_names();
    let under = names.iter().position(|n| n == "under").unwrap();
    let band = names.iter().position(|n| n == "band").unwrap();
    assert_eq!(s.ed.design.per_shape[under], 0, "covered: nothing to sew");
    // No bar of its own for what the machine never sews: the bars are
    // the machine's blocks, numbered as it numbers them.
    let runs = s.sequence_runs();
    assert_eq!(s.ed.design.blocks.len(), 3);
    assert_eq!(runs.len(), 3);
    assert!(runs[0].members.contains(&under));
    let at: Vec<_> = runs.iter().map(|r| r.at).collect();
    assert_eq!(at, [Some((1, 1)), Some((2, 2)), Some((3, 3))]);
    // The band as a satin in two threads: two blocks at the machine,
    // one bar here, numbered for both, and what's after it numbered
    // as the machine has it.
    s.ed.doc.shapes[band].params.kind = Some(Kind::Satin);
    s.ed.doc.shapes[band].params.colors = Some(vec![[0, 0xa0, 0], [0xe0, 0xc0, 0]]);
    s.replan();
    let runs = s.sequence_runs();
    let blocks = s.ed.design.blocks.len();
    assert_eq!(blocks, 4, "{:?}", s.ed.design.block_shapes);
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[1].members, [band]);
    assert_eq!(runs[1].at, Some((2, 3)));
    assert_eq!(runs[2].at, Some((4, 4)));
}

#[test]
fn a_block_hidden_whole_keeps_its_bar_in_the_sequence() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="a" x="5" y="5" width="10" height="10" fill="#c00000"/>
            <rect id="b" x="25" y="5" width="10" height="10" fill="#0000c0"/>
            <rect id="b2" x="25" y="20" width="10" height="10" fill="#0000c0"/>
            <rect id="c" x="45" y="5" width="10" height="10" fill="#00a000"/>
        </svg>"##;
    let mut s = Studio::with_file(None, None);
    s.set_document(zigzag::document::Document::from_svg(svg, "t", None).unwrap());
    s.replan();
    let at = |s: &Studio, n: &str| s.ed.doc.object_names().iter().position(|m| m == n).unwrap();
    let (a, b, b2, c) = (at(&s, "a"), at(&s, "b"), at(&s, "b2"), at(&s, "c"));
    let runs = s.sequence_runs();
    assert_eq!(runs.len(), 3);
    // (Each row's end: the last of a block says the thread it changes
    // to; the last of all, that it's the end.)
    let made = s.planned_after();
    let uid = |i: usize| s.ed.doc.shapes[i].uid;
    assert_eq!(made.change.get(&uid(a)), Some(&[0, 0, 0xc0]));
    assert_eq!(made.change.len(), 2);
    assert_eq!(made.end, Some(uid(c)));
    let mut blue = runs[1].members.clone();
    blue.sort();
    assert_eq!(blue, [b.min(b2), b.max(b2)]);
    s.ws.sequence_listed =
        runs.iter().flat_map(|r| &r.members).map(|&i| s.ed.doc.shapes[i].uid).collect();
    // The blue block hidden (its bar's eye): still a bar, where it was,
    // in its thread, with both under it; not sewn, so not numbered.
    // The blocks either side are the machine's first and second.
    for i in [b, b2] {
        s.ed.doc.shapes[i].params.hide = Some(true);
    }
    s.replan();
    let runs = s.sequence_runs();
    assert_eq!(runs.len(), 3, "{:?}", runs.iter().map(|r| &r.members).collect::<Vec<_>>());
    assert_eq!(runs[0].members, [a]);
    assert_eq!(runs[1].members.len(), 2);
    assert_eq!((runs[1].at, runs[1].color), (None, None));
    assert_eq!(runs[1].hid, Some([0, 0, 0xc0]));
    // Not a thread to load, nor a block at the machine (the bar along
    // the bottom is of those).
    assert_eq!(s.design_threads().len(), 2);
    assert_eq!(s.ed.design.blocks.len(), 2);
    // The same list while the plan of it is still on its way.
    let listed: Vec<usize> = runs.iter().flat_map(|r| r.members.clone()).collect();
    let unplanned = s.color_runs_hid(&listed);
    assert_eq!(unplanned.len(), 3);
    assert_eq!(unplanned[1].2, Some([0, 0, 0xc0]));
    assert_eq!((runs[2].members.clone(), runs[2].at), (vec![c], Some((2, 2))));
    // One of a block hidden: listed in its block still, no bar more.
    s.ed.doc.shapes[b].params.hide = None;
    s.replan();
    let runs = s.sequence_runs();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[1].members.len(), 2);
    assert_eq!(runs[1].at, Some((2, 2)));
}

#[test]
fn the_sequence_menu_moves_by_color_and_by_selection() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="left" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="right" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="solo" x="45" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="other" x="65" y="5" width="15" height="15" fill="#0000c0"/>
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
    h.get_by_label("Sequence tab").click();
    h.run_steps(3);
    let order = |h: &Harness<'_, Studio>| h.state().ed.names.clone();
    let at = |h: &Harness<'_, Studio>, name: &str| {
        h.state().ed.names.iter().position(|n| n == name).unwrap()
    };
    let menu = |h: &mut Harness<'_, Studio>, item: &str| {
        h.get_by_label("Sequence menu").click();
        h.run_steps(2);
        h.get_by_label(item).click();
        h.run_steps(4);
    };
    // Back 1 Color: before the block before it.
    let i = at(&h, "other");
    h.state_mut().set_selection(&[i]);
    h.run_steps(2);
    menu(&mut h, "Back 1 Color");
    assert_eq!(order(&h), ["left", "right", "other", "solo"]);
    // Forward 1 Color: after the block after it.
    let i = at(&h, "left");
    h.state_mut().set_selection(&[i]);
    h.run_steps(2);
    menu(&mut h, "Forward 1 Color");
    assert_eq!(order(&h), ["right", "other", "left", "solo"]);
    // Sequence by Selection: one after another as selected, where the
    // first of them sewn was.
    let (a, b) = (at(&h, "solo"), at(&h, "right"));
    h.state_mut().set_selection(&[a, b]);
    h.run_steps(2);
    menu(&mut h, "Sequence by Selection");
    assert_eq!(order(&h), ["solo", "right", "other", "left"]);

    // Collapse All: the color blocks alone; Expand All: their objects.
    menu(&mut h, "Collapse All");
    assert!(h.query_by_label("solo").is_none());
    menu(&mut h, "Expand All");
    assert!(h.query_by_label("solo").is_some());

    // A bar's swatch: the thread picker, for everything it sews.
    h.state_mut().set_selection(&[]);
    h.run_steps(2);
    assert!(h.state().picker.is_none());
    h.get_by_label("Thread of block 2").click();
    h.run_steps(3);
    assert!(h.state().picker.is_some());
    assert_eq!(h.state().sel_indices(), vec![at(&h, "right")]);
}
