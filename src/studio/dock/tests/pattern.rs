use super::*;

#[test]
fn a_small_tile_warns_once_by_size_or_the_explicit_tile() {
    use egui_kittest::kittest::NodeT;
    let mut d = three_squares();
    d.shapes[0].params.motif = Some(vec![vec![(0., 0.), (1., 1.)]]);
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    h.run_steps(12);
    let y = |h: &Harness<'_, Studio>, label: &str| {
        h.query_all_by_role(egui::accesskit::Role::Label)
            .find(|n| n.accesskit_node().value().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("missing {label}")).rect().center().y
    };
    let warning = "Increase Size or Repeat spacing to at least 1.5 mm in both directions.";
    let at = y(&h, warning);
    assert!(y(&h, "Size") < at && at < y(&h, "Layout"));
    assert!(h.query_by_label_contains("The tile is too small").is_none());
    h.state_mut().ed.doc.shapes[0].params.tile = Some((1., 2.));
    h.run_steps(5);
    let at = y(&h, warning);
    assert!(y(&h, "Repeat spacing") < at && at < y(&h, "Angle"));
    h.state_mut().ed.doc.shapes[0].params.tile = Some((1.5, 2.));
    h.run_steps(5);
    assert!(h.query_by_label(warning).is_none());
}

#[test]
fn pattern_fill_starters_are_pickable_and_edit_as_copies() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    h.get_by_label("More").click();
    h.run_steps(5);
    h.get_by_label("Pattern Fill").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params.pattern_id, Some(1));
    use egui_kittest::kittest::NodeT;
    h.query_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Waves"))
        .expect("pattern gallery").click();
    h.run_steps(5);
    for p in zigzag::document::patterns::STARTERS.iter().skip(1) {
        assert!(h.query_by_label(&p.name).is_some(), "missing {}", p.name);
    }
    h.get_by_label("Hearts").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params.pattern_id, Some(5));
    h.get_by_label("Texture").click();
    h.run_steps(5);
    let p = &h.state().ed.doc.shapes[0].params;
    assert_eq!(p.kind, Some(Kind::Fill));
    assert_eq!(p.pattern_id, Some(5));
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    assert!(h.state().pattern_editor.is_some());
    h.get_by_label("Save").click();
    h.run_steps(5);
    let d = &h.state().ed.doc;
    assert_eq!(d.settings.patterns.len(), 1);
    assert_eq!(d.shapes[0].params.pattern_id, Some(d.settings.patterns[0].id));
    assert!(d.pattern(5).unwrap().builtin());
    h.state_mut().run_action(crate::commands::Action::Undo);
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params.pattern_id, Some(5));
    assert!(h.state().ed.doc.settings.patterns.is_empty());
}

#[test]
fn pattern_fill_fits_repeat_spacing_without_changing_the_motif() {
    let mut doc = three_squares();
    let p = &mut doc.shapes[0].params;
    zigzag::document::patterns::STARTERS[0].apply(p, false);
    p.kind = Some(Kind::Motif);
    p.tile = Some((10., 7.));
    let mut expected = p.clone();
    expected.tile = None;
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().prefs.advanced = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    h.get_by_label("Fit spacing to motif").click();
    h.run_steps(5);
    assert_eq!(h.state().ed.doc.shapes[0].params, expected);
    assert!(h.query_by_label("Fit spacing to motif").is_none());
    assert!(h.query_by_label("Repeat spacing").is_some());
}

#[test]
fn pattern_fill_measurements_follow_the_status_bar_without_resizing() {
    use crate::units::{Unit, current, set_current};
    use egui_kittest::kittest::NodeT;
    let old = current();
    let mut doc = three_squares();
    let p = &mut doc.shapes[0].params;
    zigzag::document::patterns::STARTERS[0].apply(p, false);
    p.kind = Some(Kind::Motif);
    p.len = Some(2.5);
    let original = p.clone();
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().set_selection(&[0]);
    for unit in Unit::ALL {
        h.state_mut().dock.units = unit;
        set_current(unit);
        h.run_steps(6);
        let values: Vec<_> = h.query_all_by_role(egui::Role::SpinButton)
            .filter_map(|n| n.accesskit_node().numeric_value()).collect();
        for mm in [8., 5.5, 2.5] {
            assert!(values.iter().any(|&x| (x - mm / unit.mm()).abs() < 1e-5), "{unit:?} {values:?}");
        }
        let p = &h.state().ed.doc.shapes[0].params;
        assert_eq!(p.tile, original.tile);
        assert_eq!(p.motif, original.motif);
        assert_eq!(p.len, original.len);
    }
    set_current(old);
}

#[test]
fn pattern_fill_canvas_saves_to_its_owner_even_after_tabs_move() {
    use crate::commands::Action;
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Edit on Canvas").click();
    h.run_steps(6);
    let s = h.state_mut();
    assert_eq!(s.tab_count(), 2);
    assert!(s.is_pattern_tab());
    assert_eq!(s.ed.doc.shapes.len(), 1);
    let flip = |s: &mut Studio| s.structural(|d| d.transform(&[0], [1.,0.,0.,-1.,0.,0.])).unwrap();
    flip(s);
    s.move_tab(1, 0);
    s.run_action(Action::Save);
    assert!(s.file_dialog.is_none() && !s.ed.modified);
    s.switch_tab(1);
    assert!(s.ed.modified);
    let id = s.ed.doc.shapes[0].params.pattern_id.unwrap();
    assert!(id >= 100);
    assert_eq!(s.ed.doc.settings.patterns.len(), 1);
    let first = s.ed.doc.pattern(id).unwrap().clone();
    assert_ne!(first.lines, s.ed.doc.pattern(1).unwrap().lines);
    assert_eq!(s.ed.doc.shapes[0].params.motif.as_ref(), Some(&first.lines));
    first.apply(&mut s.ed.doc.shapes[1].params, false);
    s.ed.doc.shapes[1].params.kind = Some(Kind::Fill);
    s.switch_tab(0);
    flip(s);
    assert!(s.save(None));
    s.switch_tab(1);
    assert_eq!(s.ed.doc.settings.patterns.len(), 1);
    let second = s.ed.doc.pattern(id).unwrap();
    assert_ne!(first.lines, second.lines);
    assert_eq!(s.ed.doc.shapes[1].params.motif.as_ref(), Some(&second.lines));
    assert_eq!(s.ed.doc.shapes[1].params.kind, Some(Kind::Fill));
    assert!(s.apply_history(crate::app::History::Undo));
    assert_eq!(s.ed.doc.pattern(id), Some(&first));
    s.switch_tab(0);
    flip(s);
    assert!(!s.save(None), "a stale tab cannot overwrite an undo");
    assert!(s.ed.modified);
    s.discard_tab(1);
    assert!(!s.is_pattern_tab());
}

#[test]
fn pattern_fill_fit_spacing_on_line() {
    let mut d = three_squares();
    let mut pat = zigzag::document::patterns::STARTERS[0].clone();
    pat.lines = vec![vec![(0., 0.), (6., 0.)]];
    pat.id = d.save_pattern(pat.clone()).unwrap();
    pat.apply(&mut d.shapes[0].params, false);
    d.shapes[0].params.kind = Some(Kind::Motif);
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    let p = &h.state().ed.doc.shapes[0].params;
    assert!(zigzag::design::shape_motif(p).is_some());
    h.get_by_label("Fit spacing to motif").click();
    h.run_steps(6);
    let p = &h.state().ed.doc.shapes[0].params;
    assert!(
        zigzag::design::shape_motif(p).is_some(),
        "pattern silently lost"
    );
}

#[test]
fn pattern_fill_edit_conflicting_pasted_swatch() {
    let mut a = three_squares();
    let mut custom = zigzag::document::patterns::STARTERS[0].clone();
    custom.name = "waves copy".into();
    custom.id = a.save_pattern(custom.clone()).unwrap();
    custom.apply(&mut a.shapes[0].params, false);
    a.shapes[0].params.kind = Some(Kind::Motif);
    let mut b = a.clone();
    let mut changed = custom.clone();
    changed.lines = vec![vec![(0., 0.), (5., 2.), (8., 0.)]];
    b.save_pattern(changed.clone()).unwrap();
    let f = a.copy(&[0]).unwrap();
    let i = b.paste(&f, zigzag::geom::P::new(0., 200.)).unwrap()[0];
    assert_eq!(b.shapes[i].params.pattern_id, None);
    let before = b.shapes[i].params.motif.clone();
    assert_ne!(b.shapes[0].params.motif, before);
    changed.lines[0][1] = (3., 1.);
    b.save_pattern(changed).unwrap();
    assert!(
        b.shapes[i].params.motif == before,
        "editing destination pattern overwrote pasted motif"
    );
}

#[test]
fn pattern_fill_untouched_detailed_pattern() {
    let mut d = three_squares();
    let mut pat = zigzag::document::patterns::STARTERS[0].clone();
    pat.lines = vec![
        (0..201)
            .map(|i| (i as f64 / 20., (i % 2) as f64 * 2.))
            .collect(),
    ];
    pat.id = d.save_pattern(pat.clone()).unwrap();
    pat.apply(&mut d.shapes[0].params, false);
    d.shapes[0].params.kind = Some(Kind::Motif);
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Edit on Canvas").click();
    h.run_steps(6);
    let s = h.state_mut();
    assert!(s.is_pattern_tab());
    assert!(!s.ed.modified);
    assert!(s.save(None));
    s.switch_tab(0);
    assert_eq!(s.ed.doc.pattern(pat.id).unwrap().lines[0].len(), 201);
}

#[test]
fn pattern_fill_recovered_pattern_tab() {
    let mut d = three_squares();
    let mut pat = zigzag::document::patterns::STARTERS[0].clone();
    pat.lines = vec![vec![(0., 0.), (4.345, 2.123), (9., 0.)]];
    pat.id = d.save_pattern(pat.clone()).unwrap();
    pat.apply(&mut d.shapes[0].params, false);
    d.shapes[0].params.kind = Some(Kind::Motif);
    let mut h = compact_harness(PanelId::Stitch, d);
    let dir = std::env::temp_dir().join(format!("zigzag-pattern-recovery-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().session = crate::session::SessionState::in_dir(Some(dir.clone()));
    h.state_mut().ed.modified = true;
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Edit on Canvas").click();
    h.run_steps(6);
    let s = h.state_mut();
    assert!(s.is_pattern_tab());
    s.structural(|d| d.transform(&[0], [1., 0., 0., -1., 0., 0.]))
        .unwrap();
    s.flush_session();
    drop(h);
    let mut restored = Studio::with_file(None, None);
    restored.session = crate::session::SessionState::in_dir(Some(dir.clone()));
    assert!(restored.restore_session());
    assert_eq!(restored.tab_count(), 2);
    assert_eq!(restored.pattern_tabs.len(), 1);
    assert!(restored.is_pattern_tab());
    assert!(restored.save(None), "{}", restored.ws.status);
    restored.switch_tab(0);
    assert_ne!(restored.ed.doc.pattern(pat.id).unwrap().lines, pat.lines);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pattern_fill_untouched_custom_pattern() {
    let mut d = three_squares();
    let mut pat = zigzag::document::patterns::STARTERS[0].clone();
    pat.lines = vec![vec![(0., 0.), (4.345, 2.123), (9., 0.)]];
    pat.id = d.save_pattern(pat.clone()).unwrap();
    pat.apply(&mut d.shapes[0].params, false);
    d.shapes[0].params.kind = Some(Kind::Motif);
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Edit on Canvas").click();
    h.run_steps(6);
    let s = h.state_mut();
    assert!(s.is_pattern_tab());
    assert!(!s.ed.modified);
    assert!(s.save(None));
    s.switch_tab(0);
    assert_eq!(s.ed.doc.pattern(pat.id).unwrap().lines, pat.lines);
}

#[test]
fn pattern_fill_canvas_cancel_and_invalid_save_leave_the_design_alone() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Edit on Canvas").click();
    h.run_steps(6);
    let s = h.state_mut();
    s.structural(|d| d.delete(0)).unwrap();
    assert!(!s.save(None));
    assert!(s.ed.modified);
    s.discard_tab(1);
    assert_eq!(s.ed.doc.shapes[0].params.pattern_id, Some(1));
    assert!(s.ed.doc.settings.patterns.is_empty());
    assert!(s.pattern_tabs.is_empty());
}

#[test]
fn pattern_fill_gallery_draws_without_changing_mode_and_scrolls_under_its_header() {
    use egui_kittest::kittest::NodeT;
    let mut doc = three_squares();
    let p = &mut doc.shapes[0].params;
    p.kind = Some(Kind::Fill);
    zigzag::document::patterns::STARTERS[0].apply(p, false);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    let open = |h: &mut Harness<'_, Studio>, name: &str| {
        h.query_all_by_role(egui::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some(name))
            .expect("pattern gallery").click();
        h.run_steps(6);
    };
    open(&mut h, "Waves");
    h.get_by_label("Create Pattern…").click();
    h.run_steps(6);
    assert!(h.query_by_label("Save and Apply").is_none(), "nothing to save yet");
    h.get_by_label("Create on Canvas").click();
    h.run_steps(6);
    draw_pattern(h.state_mut(), "M0 0 L40 30 L80 0");
    h.run_steps(4);
    h.get_by_label("Save Pattern").click();
    h.run_steps(6);
    assert_eq!(h.state().tab_count(), 1);
    let d = &h.state().ed.doc;
    assert_eq!(d.settings.patterns.len(), 1);
    let pattern = &d.settings.patterns[0];
    assert_eq!(pattern.lines[0].len(), 3);
    assert_eq!(d.shapes[0].params.kind, Some(Kind::Fill));
    assert_eq!(d.shapes[0].params.pattern_id, Some(pattern.id));
    assert!(d.shapes[1].params.pattern_id.is_none());

    open(&mut h, "Pattern 1");
    let add = h.get_by_label("Create Pattern…").rect();
    let first = h.get_by_label("Pattern 1").rect();
    let last = h.get_by_label("Ribbons").rect();
    h.hover_at(first.center());
    h.run_steps(2);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0., -600.),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(25);
    assert_eq!(h.get_by_label("Create Pattern…").rect(), add);
    assert!(h.get_by_label("Ribbons").rect().top() < last.top() - 20.);
    h.get_by_label("Ribbons").click();
    h.run_steps(6);
    assert_eq!(h.state().ed.doc.shapes[0].params.pattern_id, Some(48));
}

/// Draw a line in the pattern's tab in front: `M`/`L` path data, in
/// design units.
fn draw_pattern(s: &mut Studio, path: &str) {
    assert!(s.is_pattern_tab());
    let anchors = path
        .split(['M', 'L'])
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            let (x, y) = p.trim().split_once(' ').unwrap();
            zigzag::bezier::Anchor::corner(zigzag::geom::P::new(x.parse().unwrap(), y.parse().unwrap()))
        })
        .collect();
    let path = vec![zigzag::bezier::SubPath { anchors, closed: false }];
    s.structural(|d| d.add_drawing_path(&path, [0; 3], Kind::Run).map(|_| ())).unwrap();
}

/// Open the menu that says `name` now (the pattern gallery, its folder).
fn open_gallery(h: &mut Harness<'_, Studio>, name: &str) {
    use egui_kittest::kittest::NodeT;
    h.query_all_by_role(egui::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some(name))
        .expect("the menu").click();
    h.run_steps(6);
}

#[test]
fn the_pattern_gallery_is_as_tall_as_its_folder_needs_there_and_back() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    let mut one = zigzag::document::patterns::STARTERS[0].clone();
    (one.id, one.name, one.folder) = (0, "Only".into(), "One".into());
    h.state_mut().ed.doc.save_pattern(one).unwrap();
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    // (The first swatch is one's own.)
    open_gallery(&mut h, "Only");
    // The menu's own height.
    let tall = |h: &Harness<'_, Studio>| {
        // (The smallest area "+", in its header, is in.)
        let plus = h.get_by_label("Create Pattern…").rect();
        h.ctx.memory(|m| m.areas().visible_layer_ids().iter()
            .filter_map(|l| m.area_rect(l.id)).filter(|r| r.contains_rect(plus))
            .map(|r| r.height()).fold(f32::INFINITY, f32::min))
    };
    let all = tall(&h);
    assert!(all > 120.0, "{all}");
    let pick = |h: &mut Harness<'_, Studio>, now: &str, folder: &str| {
        h.get_by_label(now).click();
        h.run_steps(6);
        h.get_by_label(folder).click();
        h.run_steps(8);
    };
    pick(&mut h, "All", "One");
    assert!(h.query_by_label("Chevrons").is_none());
    let one = tall(&h);
    assert!(one < all - 40.0, "{one} of {all}");
    pick(&mut h, "One", "All");
    assert!((tall(&h) - all).abs() < 1.0, "{} of {all}", tall(&h));
}

#[test]
fn a_pattern_made_on_the_canvas_goes_to_its_shape_and_folder() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    open_gallery(&mut h, "Waves");
    h.get_by_label("Create Pattern…").click();
    h.run_steps(6);
    // A folder of its own, by the menu.
    open_gallery(&mut h, "My patterns");
    assert!(h.query_by_label("Nature").is_some());
    h.get_by_label("New Folder…").click();
    h.run_steps(4);
    h.event(egui::Event::Text("Quilts".into()));
    h.run_steps(3);
    h.get_by_label("Create on Canvas").click();
    h.run_steps(6);
    let s = h.state();
    assert!(s.is_pattern_tab() && s.ed.doc.shapes.is_empty() && !s.ed.modified);
    assert_eq!(s.ws.tool, crate::app::Tool::Pen);
    // The Pen's own options keep clear of the bar.
    let bar = h.get_by_label("Save Pattern").rect();
    let pen = h.ctx.memory(|m| m.areas().visible_layer_ids().iter()
        .filter_map(|l| m.area_rect(l.id)).filter(|r| r.height() < 60.0 && r.intersects(bar)).count());
    assert_eq!(pen, 1, "only its own bar is there");
    // Nothing drawn: said, and it stays.
    h.get_by_label("Save Pattern").click();
    h.run_steps(4);
    assert!(h.state().is_pattern_tab());
    assert_eq!(h.state().ws.status, "Draw the pattern first, then save it.");
    draw_pattern(h.state_mut(), "M0 0 L50 30 L100 0");
    h.run_steps(3);
    // The shape it was for has gone: the pattern's kept all the same.
    let owner = 0;
    h.state_mut().visit(owner, |s| s.structural(|d| d.delete(0))).unwrap();
    h.get_by_label("Save Pattern").click();
    h.run_steps(6);
    let s = h.state();
    assert_eq!((s.tab_count(), s.is_pattern_tab()), (1, false));
    let p = &s.ed.doc.settings.patterns[0];
    assert_eq!((p.folder.as_str(), p.lines[0].len()), ("Quilts", 3));
    assert!(s.ed.doc.shapes.iter().all(|s| s.params.pattern_id != Some(p.id)));
}

#[test]
fn canceling_a_pattern_tab_goes_back_and_asks_only_for_a_drawing() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    for draws in [false, true] {
        h.get_by_label("Edit Pattern").click();
        h.run_steps(5);
        h.get_by_label("Edit on Canvas").click();
        h.run_steps(6);
        if draws {
            draw_pattern(h.state_mut(), "M0 0 L50 30");
            h.run_steps(3);
        }
        h.get_by_label("Cancel").click();
        h.run_steps(6);
        assert_eq!(h.state().is_pattern_tab(), draws);
        assert_eq!(h.state().tabs.asking, draws);
    }
    assert!(h.state().ed.doc.settings.patterns.is_empty());
}

#[test]
fn a_new_pattern_tab_comes_back_after_a_crash() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    let dir = std::env::temp_dir().join(format!("zigzag-new-pattern-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().session = crate::session::SessionState::in_dir(Some(dir.clone()));
    h.state_mut().ed.modified = true;
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    open_gallery(&mut h, "Waves");
    h.get_by_label("Create Pattern…").click();
    h.run_steps(6);
    h.get_by_label("Create on Canvas").click();
    h.run_steps(6);
    draw_pattern(h.state_mut(), "M0 0 L50 30 L100 0");
    h.state_mut().flush_session();
    drop(h);
    let mut back = Studio::with_file(None, None);
    back.session = crate::session::SessionState::in_dir(Some(dir.clone()));
    assert!(back.restore_session());
    assert!(back.is_pattern_tab());
    assert!(back.save(None), "{}", back.ws.status);
    back.switch_tab(0);
    let d = &back.ed.doc;
    assert_eq!(d.shapes[0].params.pattern_id, Some(d.settings.patterns[0].id));
    let _ = std::fs::remove_dir_all(dir);
}

/// A Texture's own settings are parted from the fill's under them.
#[test]
fn a_divider_parts_a_textures_settings_from_its_fills() {
    let mut d = three_squares();
    zigzag::document::patterns::STARTERS[0].apply(&mut d.shapes[0].params, false);
    d.shapes[0].params.kind = Some(Kind::Fill);
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    let top = |h: &Harness<'_, Studio>, name: &str| h.query_all_by_label(name).next().expect(name).rect().top();
    let row = top(&h, "Spacing") - top(&h, "Angle");
    let parted = top(&h, "Angle") - top(&h, "Pattern only");
    assert!(parted > row + 15.0, "{parted} from Pattern only to Angle, {row} from row to row");
}

#[test]
fn a_texture_can_be_only_its_pattern_with_longer_stitches() {
    let mut doc = three_squares();
    let p = &mut doc.shapes[0].params;
    zigzag::document::patterns::STARTERS[0].apply(p, false);
    p.kind = Some(Kind::Fill);
    let mut h = compact_harness(PanelId::Stitch, doc);
    h.state_mut().set_selection(&[0]);
    h.run_steps(6);
    assert_eq!(h.query_all_by_label("Length").count(), 0, "an advanced one, unset");
    h.get_by_label("Pattern only").click();
    h.run_steps(6);
    let p = &h.state().ed.doc.shapes[0].params;
    assert!(p.pattern_only() && p.len.is_none(), "{p:?}");
    assert_eq!(p.fill_len(&h.state().ed.doc.settings.fabric()), 12.0);
    assert!(h.query_all_by_label("Length").count() > 0);
    h.get_by_label("Pattern only").click();
    h.run_steps(6);
    assert_eq!(h.state().ed.doc.shapes[0].params.only_pattern, Some(false));
    // A motif fill has no needle points off it to leave out.
    h.get_by_label("Motif").click();
    h.run_steps(6);
    assert!(h.query_by_label("Pattern only").is_none());
}

#[test]
fn pattern_fill_gallery_moves_designs_and_folders_without_applying_them() {
    use egui_kittest::kittest::NodeT;
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    h.query_all_by_role(egui::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Waves"))
        .unwrap().click();
    h.run_steps(6);
    let move_onto = |h: &mut Harness<'_, Studio>, from: &str, to: &str| {
        let a = h.get_by_label(from).rect().center();
        let b = h.get_by_label(to).rect().center();
        drag(h, a, b);
    };
    assert!(h.query_by_label("Floral").is_none());
    h.get_by_label("All").click();
    h.run_steps(6);
    move_onto(&mut h, "Borders", "Floral");
    assert_eq!(h.state().ed.doc.settings.pattern_folders()[0], "Borders");
    h.get_by_label("Floral").click();
    h.run_steps(6);
    assert!(h.query_by_label("Chevrons").is_none());
    h.get_by_label("Floral").click();
    h.run_steps(6);
    h.get_by_label("All").click();
    h.run_steps(6);
    move_onto(&mut h, "Hearts", "Chevrons");
    assert_eq!(h.state().ed.doc.settings.swatches()[1].name, "Hearts");
    let at = h.get_by_label("Hearts").rect().center();
    let menu = h.get_by_label("All").rect().center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.hover_at(menu);
    h.run_steps(6);
    let dest = h.get_by_label("Floral").rect().center();
    h.hover_at(dest);
    h.run_steps(2);
    h.drop_at(dest);
    h.run_steps(5);
    let d = &h.state().ed.doc;
    assert_eq!(d.settings.gallery.folder(d.pattern(5).unwrap()), "Floral");
    assert_eq!(d.shapes[0].params.pattern_id, Some(1));
    h.get_by_label("All").click();
    h.run_steps(6);
    h.get_by_label("Floral").click();
    h.run_steps(6);
    h.get_by_label("Hearts");
    assert!(h.query_by_label("Chevrons").is_none());
    h.get_by_label("Daisies").click();
    h.run_steps(6);
    h.query_all_by_role(egui::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Daisies"))
        .unwrap().click();
    h.run_steps(6);
    h.get_by_label("All");
    h.get_by_label("Chevrons");
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    let d = &h.state().ed.doc;
    assert_ne!(d.settings.gallery.folder(d.pattern(5).unwrap()), "Floral");
}

#[test]
fn pattern_fill_browses_folders_and_imports_one_svg_as_one_swatch() {
    use egui_kittest::kittest::NodeT;
    use crate::file_dialog::Then;
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(6);
    h.query_all_by_role(egui::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("Waves"))
        .unwrap().click();
    h.run_steps(6);
    h.get_by_label("All").click();
    h.run_steps(6);
    h.get_by_label("Floral").click();
    h.run_steps(6);
    assert!(h.query_by_label("Daisies").is_some());
    assert!(h.query_by_label("Clover").is_some());
    assert!(h.query_by_label("Pebbles").is_none());
    h.get_by_label("Create Pattern…").click();
    h.run_steps(5);
    h.get_by_label("Import SVG…");
    let path = std::env::temp_dir().join(format!("zigzag-tile-{}.svg",std::process::id()));
    std::fs::write(&path, "invalid").unwrap();
    h.state_mut().file_chosen(Then::ImportPattern, Some(path.clone()), None);
    h.run_steps(4);
    h.get_by_label("Choose a simpler SVG with visible lines or shapes.");
    assert!(h.state().ed.doc.settings.patterns.is_empty());
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="10mm" viewBox="0 0 20 10">
            <rect x="1" y="1" width="4" height="4" fill="red" stroke="blue"/>
            <g transform="translate(10,2)"><path stroke="green" fill="none" d="M0 0 L5 3"/></g>
        </svg>"#;
    std::fs::write(&path,svg).unwrap();
    h.state_mut().file_chosen(Then::ImportPattern, Some(path.clone()), None);
    std::fs::remove_file(&path).unwrap();
    h.run_steps(5);
    assert!(h.state().ed.doc.settings.patterns.is_empty());
    h.get_by_label("Save and Apply").click();
    h.run_steps(5);
    let d = &h.state().ed.doc;
    assert_eq!(d.shapes.len(),3);
    let swatch = &d.settings.patterns[0];
    assert_eq!(swatch.folder, "Floral");
    assert_eq!(swatch.lines.len(),2);
    assert_eq!(swatch.lines[1],vec![(9.,1.),(14.,4.)]);
    assert_eq!(d.shapes[0].params.pattern_id,Some(swatch.id));
    assert_eq!(d.shapes[0].params.kind,Some(Kind::Motif));
    assert!(h.state_mut().apply_history(crate::app::History::Undo));
    assert!(h.state().ed.doc.settings.patterns.is_empty());
}

#[test]
fn pattern_fill_from_one_line_leaves_the_source_and_can_be_used_later() {
    use crate::commands::Action;
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
            <path stroke="red" fill="none" d="M1 2 L7 2"/>
            <rect x="10" y="10" width="30" height="20"/>
        </svg>"#;
    let d = zigzag::document::Document::from_svg(svg, "line", None).unwrap();
    let mut h = compact_harness(PanelId::Stitch, d);
    h.state_mut().set_selection(&[0]);
    assert!(h.state().action_enabled(Action::CreatePattern));
    h.state_mut().run_action(Action::CreatePattern);
    h.run_steps(5);
    h.get_by_label("Save").click();
    h.run_steps(5);
    let d = &h.state().ed.doc;
    assert_eq!(d.shapes.len(), 2);
    assert_eq!(d.settings.patterns.len(), 1);
    let id = d.settings.patterns[0].id;
    h.state_mut().set_selection(&[1]);
    h.state_mut().run_action(Action::Kind(Kind::Motif));
    h.run_steps(5);
    let p = &h.state().ed.doc.shapes[1].params;
    assert_eq!(p.pattern_id, Some(id));
    assert!(zigzag::design::shape_motif(p).is_some());
    h.get_by_label("Edit Pattern").click();
    h.run_steps(5);
    h.get_by_label("Remove from gallery").click();
    h.run_steps(5);
    let d = &h.state().ed.doc;
    assert!(d.settings.patterns.is_empty());
    assert_eq!(d.shapes[1].params.pattern_id, None);
    assert!(zigzag::design::shape_motif(&d.shapes[1].params).is_some());
}

#[test]
fn a_motif_shows_in_the_stitch_panel_and_comes_off_again() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
              <rect id="tile_fill_motif=0:2+2:0+4:2+2:4+0:2" x="10" y="10" width="30" height="30" fill="#2a6ab0"/>
            </svg>"##;
    let doc = zigzag::document::Document::from_svg(svg, "t", None).unwrap();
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
    for row in ["Pattern", "Repeat spacing", "Layout"] {
        assert!(h.query_by_label(row).is_some(), "{row}");
    }
    h.get_by_label("Remove").click();
    h.run_steps(3);
    assert!(h.state().ed.doc.shapes[0].params.motif.is_none());
    assert!(h.query_by_label("Layout").is_none());
    // A plain fill has no Pattern row, with every setting shown too:
    // there'd be nothing in it.
    h.state_mut().prefs.advanced = true;
    h.run_steps(3);
    assert!(h.query_by_label("Pattern").is_none());
    assert!(h.query_by_label_contains("Use as Motif.").is_none());
}

/// A Pattern Fill's Size bar dragged slowly follows the pointer: it has
/// no default to catch at (the size it has would be one that follows
/// the handle).
#[test]
fn a_motifs_size_bar_follows_a_slow_drag() {
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.state_mut().set_kind_selected(Kind::Motif);
    h.run_steps(10);
    let size = |h: &Harness<'_, Studio>| {
        let lines = h.state().ed.doc.shapes[0].params.motif.clone().unwrap_or_default();
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for &(x, y) in lines.iter().flatten() {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        (hi.0 - lo.0).max(hi.1 - lo.1)
    };
    let start = size(&h);
    let from = on_bar(&h, "Size", (start - 1.0) / 29.0);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    let mut seen = vec![start];
    for px in 1..=16 {
        h.hover_at(from + Vec2::new(px as f32, 0.0));
        h.run_steps(1);
        seen.push(size(&h));
    }
    h.drop_at(from + Vec2::new(16.0, 0.0));
    h.run_steps(3);
    let moves = seen.windows(2).filter(|w| (w[1] - w[0]).abs() > 1e-6).count();
    let biggest = seen.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
    eprintln!("sizes a point at a time: {seen:.2?}; {moves} moves in 16 points, biggest {biggest:.2} mm; ends {:.2}", size(&h));
    assert!(moves >= 10 && biggest < 0.6, "{moves} moves, biggest jump {biggest:.2} mm");
}
