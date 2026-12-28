use super::*;

/// As the Standard layout's dock is made narrower, its settings stay
/// on their lines, and its rows become the compact ones.
#[test]
fn the_standard_layouts_panels_fit_themselves_to_the_dock() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut h = compact_harness(PanelId::Stitch, three_squares());
    h.state_mut().prefs.compact = false;
    h.state_mut().set_selection(&[0]);
    h.run_steps(5);
    let mut widths = Vec::new();
    for narrower in [0.0, 25.0, 35.0, 40.0, 60.0] {
        let edge = Pos2::new(h.state().ws.canvas_rect.max.x + 1.0, 400.0);
        if narrower > 0.0 {
            let to = edge + Vec2::new(narrower, 0.0);
            h.hover_at(edge);
            h.run_steps(1);
            h.drag_at(edge);
            h.run_steps(1);
            h.hover_at(to);
            h.run_steps(1);
            h.drop_at(to);
            h.run_steps(5);
        }
        let w = 968.0 - h.state().ws.canvas_rect.max.x;
        widths.push(w);
        for name in ["Angle", "Spacing", "Length"] {
            let label = h
                .query_all_by_role(egui::accesskit::Role::Label)
                .find(|n| n.accesskit_node().value().as_deref() == Some(name))
                .unwrap_or_else(|| panic!("no {name} at {w}"))
                .rect();
            let on_line = h
                .query_all_by_role(egui::accesskit::Role::SpinButton)
                .filter(|n| (n.rect().center().y - label.center().y).abs() < 4.0)
                .count();
            assert_eq!(on_line, 1, "{name}'s number beside it at {w}");
        }
    }
    assert!(widths[0] - widths[4] > 100.0, "it was made narrower: {widths:?}");
    for p in ALL {
        h.state_mut().dock.hidden[p.index()] = p != PanelId::Objects;
    }
    h.run_steps(5);
    h.hover_at(layer_row(&h, "two").center());
    h.run_steps(3);
    assert!(h.query_by_label("Layer Options").is_some());
}

/// Layers and Sequence, tabs of one group, have one icon between them
/// in a strip: it opens the one that was in front, stays lit for
/// either, and takes them both when it's dragged. Apart, they've one
/// each.
#[test]
fn layers_and_sequence_have_one_icon_while_theyre_tabs() {
    let mut h = harness();
    h.state_mut().dock.iconic = [false, true];
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.run_steps(4);
    let both = "Layers · Sequence";
    assert_eq!(h.query_all_by_label(both).count(), 1);
    assert!(h.query_by_label("Layers").is_none() && h.query_by_label("Sequence").is_none());
    h.get_by_label(both).click();
    h.run_steps(8);
    assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Sequence), "the one that was in front");
    // Over to the other: it's still the same icon's, which shuts it.
    h.get_by_label("Layers tab").click();
    h.run_steps(8);
    let group = h.state().dock.lead_of(PanelId::Objects);
    assert_eq!(h.state().dock.active[group.index()], Some(PanelId::Objects));
    h.get_by_label(both).click();
    h.run_steps(8);
    assert_eq!(h.state().dock_ui.flyout, None);
    h.get_by_label(both).click();
    h.run_steps(8);
    assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Objects), "and opens it again");
    h.get_by_label(both).click();
    h.run_steps(8);
    // Dragged out over the canvas: both, still together.
    let from = h.get_by_label(both).rect().center();
    drag(&mut h, from, Pos2::new(700.0, 500.0));
    let dock = &h.state().dock;
    assert_eq!(dock.place_of(PanelId::Objects), Place::Float);
    assert_eq!(dock.place_of(PanelId::Sequence), Place::Float);
    assert_eq!(dock.lead_of(PanelId::Objects), dock.lead_of(PanelId::Sequence));
    // Apart in the strip: one each.
    let mut h = harness();
    h.state_mut().dock.iconic = [false, true];
    h.state_mut().dock.separate(PanelId::Sequence);
    h.run_steps(4);
    assert!(h.query_by_label(both).is_none());
    assert!(h.query_by_label("Layers").is_some() && h.query_by_label("Sequence").is_some());
}

#[test]
fn reopening_a_panel_expands_its_group_and_brings_it_forward() {
    use crate::commands::Action;

    let mut h = harness();
    let layers = PanelId::Objects;
    let sequence = PanelId::Sequence;

    for (opened, other) in [(sequence, layers), (layers, sequence)] {
        let studio = h.state_mut();
        studio.dock.active[layers.index()] = Some(other);
        studio.run_action(Action::Panel(opened));
        assert!(!studio.dock.visible(opened));
        studio.dock.collapsed[layers.index()] = true;
        h.run_steps(3);

        h.state_mut().run_action(Action::Panel(opened));
        h.run_steps(3);

        let dock = &h.state().dock;
        assert!(dock.visible(opened) && dock.visible(other));
        assert!(
            !dock.collapsed(layers),
            "reopening {opened:?} left its group collapsed"
        );
        assert_eq!(dock.active[layers.index()], Some(opened));
    }
}

#[test]
fn docks_collapse_to_icons_with_flyouts() {
    let mut h = harness();
    // Collapse to Icons is also available through each panel's menu.
    assert_eq!(h.query_all_by_label("Collapse to Icons").count(), 0);
    h.get_by_label("Stitch menu").click();
    h.run_steps(2);
    h.get_by_label("Collapse to Icons").click();
    h.run_steps(2);
    assert!(h.state().dock.iconic[1] && !h.state().dock.iconic[0]);
    h.state_mut().run_action(crate::commands::Action::IconicPanels);
    h.run_steps(2);
    assert!(!h.state().dock.iconic[1], "the Window menu's, back");
    h.state_mut()
        .run_action(crate::commands::Action::IconicPanels);
    h.run_steps(2);
    assert!(h.state().dock.iconic[1]);
    assert!(h.query_by_label("Stitch panel").is_none(), "only icons now");
    panel_button(&h, "Stitch").click();
    h.run_steps(2);
    assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Stitch));
    h.get_by_label("Stitch panel"); // flown out beside the strip
    // Its menu, flown out: Expand Panels.
    h.get_by_label("Stitch menu").click();
    h.run_steps(2);
    assert!(h.query_by_label("Collapse to Icons").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().dock_ui.flyout, None);
    h.get_by_label("Expand Panels").click();
    h.run_steps(2);
    assert!(!h.state().dock.iconic[1]);
}

/// The Agent flown out beside its strip stays while a sign-in waits:
/// coming back from the browser is a click in the window, and the field
/// for the sign-in page's code is in it.
#[cfg(unix)]
#[test]
fn the_agent_stays_out_while_signing_in() {
    let mut h = harness();
    // (In the right dock, with the others: a dock of its own doesn't
    // collapse to icons.)
    h.state_mut().dock.move_panel(PanelId::Agent, Place::Right, None);
    h.state_mut().dock.iconic = [false, true];
    h.run_steps(4);
    // (Its icon in the strip, not the tool strip's Agent button.)
    h.query_all_by_label("Agent")
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
        .click();
    h.run_steps(8);
    assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Agent));
    let ctx = h.ctx.clone();
    h.state_mut()
        .agent
        .setup
        .waiting_stand_in(crate::agent::AgentKind::Antigravity, &ctx);
    let elsewhere = Pos2::new(700.0, 500.0);
    press_at(&mut h, elsewhere);
    assert_eq!(h.state().dock_ui.flyout, Some(PanelId::Agent), "still out");
    // Done waiting, a click elsewhere puts it away as usual.
    h.state_mut().agent.setup.cancel();
    press_at(&mut h, elsewhere);
    assert_eq!(h.state().dock_ui.flyout, None);
}

#[test]
fn the_dock_header_collapses_to_icons_and_the_toolbar_recovers_hidden_panels() {
    let mut h = harness();
    use egui_kittest::kittest::NodeT;
    let left = h.get_by_label("Show or Hide Layers").rect().center();
    assert!(h.get_by_label("Agent panel").rect().contains(left), "{left:?}");
    h.get_by_label("Show or Hide Layers").click();
    h.run_steps(3);
    assert!(!h.state().dock.left, "the Agent alone closes");
    h.get_by_label("Show or Hide Layers").click();
    h.run_steps(3);
    assert!(h.state().dock.left);
    let at = h.get_by_label("Show or Hide Panels").rect().center();
    assert!(at.x > h.state().ws.canvas_rect.right(), "{at:?}");
    h.hover_at(at);
    h.run_steps(8);
    let labels: Vec<_> = h.query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value()).collect();
    assert!(labels.iter().any(|v| v == "Collapse to icons"));
    assert!(!labels.iter().any(|v| v == "Show or Hide Panels"));
    let right = |h: &Harness<'_, Studio>| (h.state().dock.right, h.state().dock.iconic[1]);
    assert_eq!(right(&h), (true, false));
    h.get_by_label("Show or Hide Panels").click();
    h.run_steps(2);
    assert_eq!(right(&h), (true, true), "the strip of icons, not gone");
    assert!(h.query_by_label("Stitch panel").is_none());
    h.get_by_label("Expand Panels").click();
    h.run_steps(2);
    assert_eq!(right(&h), (true, false), "the panels again");
    // Hidden outright (Window › Panels): the button brings them back.
    h.state_mut().run_action(crate::commands::Action::ToggleRightDock);
    h.run_steps(2);
    assert_eq!(right(&h).0, false);
    h.get_by_label("Show or Hide Panels").click();
    h.run_steps(2);
    assert_eq!(right(&h), (true, false));
    h.get_by_label("Stitch panel");
}

#[test]
fn panels_drag_between_docks_and_out_to_float() {
    let mut h = harness();
    // Threads, dragged by its header onto the canvas, floats.
    let header = h.get_by_label("Threads panel").rect();
    let canvas = h.state().ws.canvas_rect.center();
    drag(&mut h, header.center(), canvas);
    assert_eq!(
        h.state().dock.place_of(PanelId::Threads),
        Place::Float,
        "floated"
    );
    h.get_by_label("Threads panel");
    // Document, dragged into the left dock above the Agent.
    h.state_mut().dock.reveal(PanelId::Agent);
    h.run_steps(3);
    let header = h.get_by_label("Document panel").rect();
    let agent = h.get_by_label("Agent panel").rect();
    // (Its top edge: on the header itself it would join the Agent as a tab.)
    drag(
        &mut h,
        header.center(),
        agent.left_top() + Vec2::new(60.0, 3.0),
    );
    assert_eq!(h.state().dock.place_of(PanelId::Document), Place::Left);
    let left = h.state().panels_in(Place::Left);
    let d = left.iter().position(|&p| p == PanelId::Document).unwrap();
    let i = left.iter().position(|&p| p == PanelId::Agent).unwrap();
    assert!(d < i, "{left:?}");
    // The Agent stays at the bottom, the Document above it.
    h.run_steps(30);
    let doc = h.get_by_label("Document panel").rect();
    let agent = h.get_by_label("Agent panel").rect();
    assert!(doc.top() < agent.top(), "{doc:?} {agent:?}");
    // The floating one docks again from its menu.
    h.get_by_label("Threads menu").click();
    h.run_steps(2);
    h.get_by_label("Dock Right").click();
    h.run_steps(2);
    assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Right);
    // Reset puts everything back.
    h.state_mut()
        .run_action(crate::commands::Action::ResetPanels);
    h.run_steps(2);
    assert_eq!(h.state().dock.place_of(PanelId::Document), Place::Right);
}

/// A floating panel moves anywhere over the canvas, even where its
/// empty dock would be, without docking; at the window's edge the dock
/// opens for it to drop into.
#[test]
fn a_new_agent_panel_floats_in_the_canvass_lower_left() {
    let mut h = harness();
    let s = h.state_mut();
    s.dock.place[PanelId::Agent.index()] = Place::Float;
    s.dock.float_at[PanelId::Agent.index()] = IN_THE_CORNER;
    s.dock.hidden[PanelId::Agent.index()] = false;
    h.run_steps(3);
    let whole = |h: &Harness<'_, Studio>| {
        let id = egui::Id::unique(("float-panel", PanelId::Agent.index()));
        h.ctx.memory(|m| m.area_rect(id)).unwrap()
    };
    let panel = whole(&h);
    let canvas = h.state().ws.canvas_rect;
    let gap = theme::space::M;
    // (The frame reaches a little past the panel's own rect.)
    assert!((panel.left() - (canvas.left() + gap)).abs() < 4.0, "{panel:?} {canvas:?}");
    assert!((panel.bottom() - (canvas.bottom() - gap)).abs() < 4.0, "{panel:?} {canvas:?}");
    // Moved, it stays where it was put.
    let from = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
    drag(&mut h, from, from + Vec2::new(200.0, -100.0));
    assert!(h.state().dock.float_at[PanelId::Agent.index()].is_finite());
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
    let moved = whole(&h);
    assert!((moved.left() - (panel.left() + 200.0)).abs() < 4.0, "{moved:?}");
    // Collapsed, it shrinks down to its header: its bottom stays put.
    h.state_mut().dock.collapsed[PanelId::Agent.index()] = true;
    h.run_steps(3);
    let collapsed = whole(&h);
    assert!(collapsed.height() < 60.0, "{collapsed:?}");
    assert!((collapsed.bottom() - moved.bottom()).abs() < 4.0, "{collapsed:?} {moved:?}");
    // Its top edge drags it taller; its bottom stays put.
    h.state_mut().dock.collapsed[PanelId::Agent.index()] = false;
    h.run_steps(3);
    let before = whole(&h);
    let edge = Pos2::new(before.center().x, before.top() + 1.0);
    drag(&mut h, edge, edge - Vec2::new(0.0, 100.0));
    let taller = whole(&h);
    assert!((taller.height() - before.height() - 100.0).abs() < 6.0, "{before:?} {taller:?}");
    assert!((taller.bottom() - before.bottom()).abs() < 2.0, "{before:?} {taller:?}");
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not moved");
    // Dragged down low and expanded: it stops at the canvas's bottom,
    // not over the bar under it.
    let from = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
    drag(&mut h, from, from + Vec2::new(0.0, 600.0));
    h.state_mut().dock.collapsed[PanelId::Agent.index()] = false;
    h.run_steps(3);
    let low = whole(&h);
    assert!(low.bottom() <= h.state().ws.canvas_rect.bottom() + 1.0, "{low:?}");
}

#[test]
fn the_left_dock_button_shows_only_with_something_in_the_dock() {
    let mut h = harness();
    h.state_mut().dock.hidden[PanelId::Agent.index()] = false;
    h.run_steps(2);
    assert!(h.query_by_label("Show or Hide Layers").is_some(), "the Agent's docked");
    h.state_mut().dock.move_panel(PanelId::Agent, Place::Float, None);
    h.run_steps(2);
    assert!(h.query_by_label("Show or Hide Layers").is_none(), "floating: nothing to show");
}

#[test]
fn an_empty_dock_opens_only_at_the_windows_edge() {
    let mut h = harness();
    // The Agent, alone in the left dock, floated: that dock is empty.
    let header = h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0);
    let canvas = h.state().ws.canvas_rect.center();
    drag(&mut h, header, canvas);
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
    assert!(h.state().panels_in(Place::Left).is_empty());
    // Over where the dock was: it stays floating.
    let grab = |h: &Harness<'_, Studio>| {
        h.get_by_label("Agent panel").rect().left_top() + Vec2::new(120.0, 12.0)
    };
    let from = grab(&h);
    let near = Pos2::new(crate::chrome::Bars::STANDARD.tools + 150.0, from.y);
    drag(&mut h, from, near);
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not docked");
    assert!(!h.state().dock_shown(Place::Left));
    // Over the right dock, which has panels: still floating.
    // Over the right dock, its right edge just inside the window.
    let from = grab(&h);
    let w = h.get_by_label("Agent panel").rect().width();
    let window = h.ctx.content_rect().right();
    // (Low down, in a panel's body: on a header it would join as a tab.)
    let header = h.get_by_label("Document panel").rect();
    let to = Pos2::new(window - 10.0 - w + 120.0, header.bottom() + 120.0);
    drag(&mut h, from, to);
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float, "not docked right");
    // Past the window's right side: that dock is offered.
    let from = grab(&h);
    drag(&mut h, from, to + Vec2::new(60.0, 0.0));
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Right, "docked right");
    // Back out to float, for the left side.
    let from = grab(&h);
    let canvas = h.state().ws.canvas_rect.center();
    drag(&mut h, from, canvas);
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Float);
    // Its left edge over the tool strip, the pointer still well inside
    // the canvas: into the dock.
    let from = grab(&h);
    let over = Pos2::new(crate::chrome::Bars::STANDARD.tools + 120.0 - 20.0, 300.0);
    drag(&mut h, from, over);
    assert_eq!(h.state().dock.place_of(PanelId::Agent), Place::Left, "docked");
}

#[test]
fn panels_combine_into_tabs_and_come_apart() {
    let mut h = harness();
    // Threads dropped on the Stitch panel's header joins it as a tab.
    let threads = h.get_by_label("Threads panel").rect();
    let stitch = h.get_by_label("Stitch panel").rect();
    drag(
        &mut h,
        threads.center(),
        stitch.center() + Vec2::new(0.0, 4.0),
    );
    assert_eq!(h.state().dock.lead_of(PanelId::Threads), PanelId::Stitch);
    assert_eq!(
        h.state().dock.active[PanelId::Stitch.index()],
        Some(PanelId::Threads)
    );
    assert!(
        !h.state()
            .panels_in(Place::Right)
            .contains(&PanelId::Threads)
    );
    // Two tabs, Threads in front; click Stitch's tab to switch.
    assert!(h.query_by_label("Threads tab").is_some());
    h.get_by_label("Stitch tab").click();
    h.run_steps(2);
    assert_eq!(
        h.state().dock.active[PanelId::Stitch.index()],
        Some(PanelId::Stitch)
    );
    // Dragging the group's header moves both; to the left dock.
    let header = h.get_by_label("Stitch panel").rect();
    let agent = h.get_by_label("Agent panel").rect();
    drag(
        &mut h,
        header.right_center() - Vec2::new(60.0, 0.0),
        agent.left_top() + Vec2::new(60.0, 3.0),
    );
    assert_eq!(h.state().dock.place_of(PanelId::Stitch), Place::Left);
    assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Left);
    // Dragging a tab out takes just that panel, here onto the canvas.
    let tab = h.get_by_label("Threads tab").rect();
    let canvas = h.state().ws.canvas_rect.center();
    drag(&mut h, tab.center(), canvas);
    assert_eq!(h.state().dock.lead_of(PanelId::Threads), PanelId::Threads);
    assert_eq!(h.state().dock.place_of(PanelId::Threads), Place::Float);
    assert_eq!(h.state().dock.place_of(PanelId::Stitch), Place::Left);
    assert!(
        h.query_by_label("Stitch tab").is_none(),
        "a group of one is a plain panel"
    );
}

#[test]
fn a_layout_from_before_the_agent_panel_moves_objects_right() {
    let file =
        std::env::temp_dir().join(format!("zigzag-old-panels-{}.json", std::process::id()));
    std::fs::write(
        &file,
        r#"{"left":true,"right":true,"panels":{"Objects":{"place":"left"},"Issues":{"place":"left"},"Stitch":{"place":"right"}},"order":["Objects","Issues","Stitch","Transform"]}"#,
    )
    .unwrap();
    let d = DockState::load_from(Some(file.clone()));
    assert_eq!(d.place_of(PanelId::Objects), Place::Right);
    assert_eq!(d.order[0], PanelId::Objects);
    assert_eq!(d.place_of(PanelId::Agent), Place::Left);
    assert!(d.visible(PanelId::Agent) || cfg!(test));
    // Saved again, it's a layout with the Agent: left as it is.
    let mut d = d;
    d.move_panel(PanelId::Objects, Place::Left, None);
    d.save();
    let e = DockState::load_from(Some(file.clone()));
    assert_eq!(e.place_of(PanelId::Objects), Place::Left);
    // The panel is called Layers now, and layouts still know it by the
    // name they were saved with.
    assert_eq!(PanelId::Objects.title(), "Layers");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(
        saved.contains("\"Objects\"") && !saved.contains("Layers"),
        "{saved}"
    );
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_docked_panels_bottom_edge_sets_its_height_and_a_double_click_fits_it_again() {
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1040.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(Some(path), None),
        );
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.state_mut().select_index(Some(0));
    h.run_steps(8);
    // (Each panel's edge is at its foot: where one is says how tall
    // the panels above it are.)
    let edge = |h: &Harness<'_, Studio>, panel: &str| {
        let r = h.get_by_label(&format!("{panel} panel height")).rect();
        Pos2::new(r.center().x, r.bottom() - 2.0)
    };
    let (layers, stitch) = (edge(&h, "Layers"), edge(&h, "Stitch"));
    assert_eq!(h.state().dock.heights, [None; N], "as tall as what's in them");
    // The Layers list, dragged taller: the panels below move down.
    drag(&mut h, layers, layers + Vec2::new(0.0, 80.0));
    assert!((edge(&h, "Layers").y - layers.y - 80.0).abs() < 1.5);
    assert!((edge(&h, "Stitch").y - stitch.y - 80.0).abs() < 1.5);
    assert!(h.state().dock.heights[PanelId::Objects.index()].is_some());
    // And shorter than its rows: it scrolls, down to a least height.
    let at = edge(&h, "Layers");
    drag(&mut h, at, at - Vec2::new(0.0, 2000.0));
    assert_eq!(
        h.state().dock.heights[PanelId::Objects.index()],
        Some(PANEL_MIN_H)
    );
    // A panel of settings, dragged shorter, scrolls in what it's given…
    let (top, at) = (edge(&h, "Stitch").y, edge(&h, "Transform"));
    let whole = at.y - top;
    drag(&mut h, at, at - Vec2::new(0.0, 60.0));
    assert!((edge(&h, "Transform").y - top - (whole - 60.0)).abs() < 1.5);
    // …and dragged longer, is no taller than what's in it.
    let at = edge(&h, "Transform");
    drag(&mut h, at, at + Vec2::new(0.0, 600.0));
    assert!((edge(&h, "Transform").y - top - whole).abs() < 1.5);
    // The Stitch panel is held at one height, and takes any: shorter,
    // and taller than what's in it.
    let (top, at) = (edge(&h, "Layers").y, edge(&h, "Stitch"));
    let whole = at.y - top;
    drag(&mut h, at, at - Vec2::new(0.0, 120.0));
    assert!((edge(&h, "Stitch").y - top - (whole - 120.0)).abs() < 1.5);
    let at = edge(&h, "Stitch");
    drag(&mut h, at, at + Vec2::new(0.0, 300.0));
    assert!((edge(&h, "Stitch").y - top - (whole + 180.0)).abs() < 1.5);
    // A double click on an edge: as tall as what's in it again.
    let at = edge(&h, "Layers");
    h.hover_at(at);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(1);
        }
    }
    h.run_steps(3);
    assert_eq!(h.state().dock.heights[PanelId::Objects.index()], None);
    assert!((edge(&h, "Layers").y - layers.y).abs() < 1.5);
}

#[test]
fn a_layout_from_before_the_sequence_panel_has_it_where_layers_is() {
    let file = std::env::temp_dir()
        .join(format!("zigzag-no-sequence-{}.json", std::process::id()));
    std::fs::write(
        &file,
        r#"{"left":true,"right":true,"panels":{"Objects":{"place":"left"},"Agent":{"place":"left"},"Stitch":{"place":"right"}},"order":["Agent","Objects","Stitch","Transform"]}"#,
    )
    .unwrap();
    let d = DockState::load_from(Some(file.clone()));
    let _ = std::fs::remove_file(&file);
    assert_eq!(d.place_of(PanelId::Objects), Place::Left);
    // A tab of Layers, in the dock Layers is in (not the one it would
    // start in): shown, and parted from it, it's there.
    assert_eq!(d.lead_of(PanelId::Sequence), PanelId::Objects);
    assert_eq!(d.place_of(PanelId::Sequence), Place::Left);
}

#[test]
fn the_sequence_tab_is_as_tall_as_the_layers_list_was_made() {
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut s = Studio::with_file(Some(path), Some(0));
    s.dock.move_panel(PanelId::Objects, Place::Right, None);
    s.dock.heights[PanelId::Objects.index()] = Some(243.0);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.run_steps(8);
    let edge = |h: &Harness<'_, Studio>, panel: &str| {
        h.get_by_label(&format!("{panel} panel height")).rect()
    };
    let layers = edge(&h, "Layers");
    // The Sequence tab is the same list as it's sewn: the panel stays
    // the height its edge was dragged to (the panels under it don't
    // move), though the list has a bar more for each color block.
    h.state_mut().dock.active[PanelId::Objects.index()] = Some(PanelId::Sequence);
    h.run_steps(8);
    let sequence = edge(&h, "Sequence");
    assert!(
        (sequence.bottom() - layers.bottom()).abs() < 1.5,
        "{} then {}",
        layers.bottom(),
        sequence.bottom()
    );
}

#[test]
fn a_set_height_holds_low_in_a_dock_and_near_all_of_a_panel_takes_all_of_it() {
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut s = Studio::with_file(Some(path), Some(0));
    // The Layers list under the other panels, past the foot of the
    // window (the dock scrolls to it), and set taller than its rows.
    s.dock.move_panel(PanelId::Objects, Place::Right, None);
    s.dock.heights[PanelId::Objects.index()] = Some(243.0);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 940.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    // (Layers in front, as this is about its list.)
    h.state_mut().dock.active[crate::dock::PanelId::Objects.index()] = Some(crate::dock::PanelId::Objects);
    h.run_steps(8);
    let foot = |h: &Harness<'_, Studio>, panel: &str| {
        h.get_by_label(&format!("{panel} panel height"))
            .rect()
            .bottom()
    };
    let above = *h
        .state()
        .panels_in(Place::Right)
        .iter()
        .rev()
        .nth(1)
        .unwrap();
    let top = foot(&h, above.title());
    assert!(top > 500.0, "low in the dock: {top}");
    assert!(
        (foot(&h, "Layers") - top - HEADER_H - 243.0).abs() < 1.5,
        "{} under {top}",
        foot(&h, "Layers")
    );
    // A panel of settings dragged a little short of all of it: all of
    // it, fitted to what's in it (it doesn't scroll for a few points).
    let panel = h.get_by_label("Transform panel height").rect();
    let at = Pos2::new(panel.center().x, panel.bottom() - 2.0);
    drag(&mut h, at, at - Vec2::new(0.0, 8.0));
    assert_eq!(h.state().dock.heights[PanelId::Transform.index()], None);
    assert!((foot(&h, "Transform") - panel.bottom()).abs() < 1.5);
    // And well short of it: that height, scrolling.
    drag(&mut h, at, at - Vec2::new(0.0, 60.0));
    assert!(h.state().dock.heights[PanelId::Transform.index()].is_some());
    assert!((foot(&h, "Transform") - (panel.bottom() - 60.0)).abs() < 1.5);
    // A height from when there was more in the panel (another
    // selection, another design): no taller than what's in it now.
    h.state_mut().dock.heights[PanelId::Transform.index()] = Some(2000.0);
    h.run_steps(4);
    assert!((foot(&h, "Transform") - panel.bottom()).abs() < 1.5);
}

#[test]
fn the_stitch_panel_is_one_height_whichever_layer_is_selected() {
    use egui_kittest::kittest::NodeT;
    // The badge: a run, a satin and two fills, each with its own
    // settings (a satin's twice as many as a fill's).
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1200.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(Some(path), Some(0)),
        );
    h.run_steps(6);
    let foot = |h: &Harness<'_, Studio>, panel: &str| {
        h.get_by_label(&format!("{panel} panel height"))
            .rect()
            .bottom()
    };
    let kinds: std::collections::HashSet<Kind> = h
        .state()
        .ed.doc
        .shapes
        .iter()
        .filter_map(|s| s.params.kind)
        .collect();
    assert!(kinds.len() >= 2, "{kinds:?}");
    // (A fill first: the panel is as tall as a fill's settings, once
    // it has laid one's out.)
    let fill = (0..h.state().ed.doc.shapes.len())
        .find(|&i| h.state().ed.doc.shapes[i].params.kind.unwrap_or(Kind::Fill) == Kind::Fill)
        .expect("a fill");
    h.state_mut().select_index(Some(fill));
    h.run_steps(6);
    // All of a fill's settings are in it: nothing to scroll.
    let k = PanelId::Stitch.index();
    let all = h.state().dock_ui.natural[k];
    let held = h.state().dock_ui.stitch_fill_h[h.state().stitch_rows_shown()].expect("measured");
    assert!(all + PANEL_EDGE <= held && held < all + PANEL_EDGE + 2.5, "{all} in {held}");
    let (stitch, under) = (foot(&h, "Stitch"), foot(&h, "Transform"));
    for i in 0..h.state().ed.doc.shapes.len() {
        h.state_mut().select_index(Some(i));
        h.run_steps(4);
        assert!((foot(&h, "Stitch") - stitch).abs() < 0.5, "layer {i}: {} was {stitch}", foot(&h, "Stitch"));
        assert!((foot(&h, "Transform") - under).abs() < 0.5, "layer {i}: {} was {under}", foot(&h, "Transform"));
    }
    // The height it's given is the one it keeps, for every layer.
    // (Given here, not dragged: a drag near all of what's in it for
    // the layer selected takes that, which is another test's.)
    h.state_mut().dock.heights[PanelId::Stitch.index()] = Some(held - 100.0);
    for i in 0..h.state().ed.doc.shapes.len() {
        h.state_mut().select_index(Some(i));
        h.run_steps(4);
        assert!((foot(&h, "Stitch") - (stitch - 100.0)).abs() < 0.5, "layer {i}");
    }
    // A double click on its edge: the height it began with.
    h.state_mut().dock.heights[PanelId::Stitch.index()] = None;
    h.run_steps(4);
    assert!((foot(&h, "Stitch") - stitch).abs() < 0.5);
    // Several stitch types: only as tall as the types and the Sewing
    // under them, nothing cut off or left empty, and back to its height
    // for one of them. (And
    // whatever height it's been given, unless that's shorter.)
    let other = (0..h.state().ed.doc.shapes.len())
        .find(|&i| h.state().ed.doc.shapes[i].params.kind.unwrap_or(Kind::Fill) != Kind::Fill)
        .expect("another type");
    let edge = |h: &Harness<'_, Studio>| {
        let r = h.get_by_label("Stitch panel height").rect();
        Pos2::new(r.center().x, r.bottom() - 2.0)
    };
    let mut fitted = None;
    for given in [None, Some(held + 150.0), Some(held), Some(150.0)] {
        h.state_mut().dock.heights[k] = given;
        h.state_mut().set_selection(&[fill, other]);
        h.run_steps(8);
        let now = foot(&h, "Stitch");
        let want = *fitted.get_or_insert(now);
        if given == Some(150.0) {
            assert!(now < want - 50.0, "as short as it was made: {now}, {want}");
            continue;
        }
        assert!((now - want).abs() < 1.5, "{given:?}: {now}, {want}");
        assert!(now < stitch - 80.0, "{given:?}: {now}, {stitch}");
        let types = h
            .query_all_by_label("Multiple")
            .map(|n| n.rect())
            .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
            .expect("what says so");
        let last = h
            .query_all_by_role(egui::accesskit::Role::ComboBox)
            .filter(|n| n.accesskit_node().label().as_deref() == Some("Sewing"))
            .map(|n| n.rect())
            .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
            .expect("their Sewing");
        assert!(last.top() > types.bottom(), "{types:?}, {last:?}");
        assert!(now > last.bottom() && now < last.bottom() + 30.0, "{now}: {last:?}");
        // Its edge dragged longer keeps what it's been given.
        let at = edge(&h);
        drag(&mut h, at, at + Vec2::new(0.0, 60.0));
        assert_eq!(h.state().dock.heights[k], given);
        h.state_mut().set_selection(&[fill]);
        h.run_steps(8);
        let want = stitch + given.map_or(0.0, |g| g - held);
        assert!((foot(&h, "Stitch") - want).abs() < 1.5, "{given:?}: {}", foot(&h, "Stitch"));
        let now = h.state().dock_ui.stitch_fill_h[h.state().stitch_rows_shown()];
        assert_eq!(now, Some(held), "a fill's is still a fill's");
    }
    // Made too short for them, and dragged long again: fitted.
    let at = edge(&h);
    drag(&mut h, at, at + Vec2::new(0.0, 400.0));
    assert_eq!(h.state().dock.heights[k], None);
    // The same type, it's the one height again. (Any can be a run.)
    h.state_mut().set_kind_selected(Kind::Run);
    h.run_steps(8);
    assert!((foot(&h, "Stitch") - stitch).abs() < 1.5, "{}", foot(&h, "Stitch"));
    // With nothing selected it's only as tall as its one line.
    h.state_mut().set_selection(&[]);
    h.run_steps(6);
    assert!(foot(&h, "Stitch") < stitch - 200.0);
}

#[test]
fn panel_layout_is_remembered() {
    let file = std::env::temp_dir().join(format!("zigzag-panels-{}.json", std::process::id()));
    let mut d = DockState::load_from(Some(file.clone()));
    assert!(d.visible(PanelId::Lettering) && d.left);
    d.toggle(PanelId::Lettering);
    d.collapsed[PanelId::Document.index()] = true;
    d.left = false;
    d.move_panel(PanelId::Threads, Place::Float, None);
    d.float_at[PanelId::Threads.index()] = Pos2::new(500.0, 200.0);
    d.move_panel(PanelId::Document, Place::Left, Some(PanelId::Objects));
    d.iconic = [false, true];
    d.left = false;
    d.join_tab(PanelId::Transform, PanelId::Stitch);
    assert!(!d.layers_sewing_order);
    d.layers_sewing_order = true;
    assert!((d.sequence_commands, d.layers_commands) == (false, false));
    (d.sequence_commands, d.layers_commands) = (true, false);
    d.heights[PanelId::Objects.index()] = Some(240.0);
    d.save();
    let e = DockState::load_from(Some(file.clone()));
    assert!(e.layers_sewing_order);
    assert!((e.sequence_commands, e.layers_commands) == (true, false));
    assert_eq!(e.heights[PanelId::Objects.index()], Some(240.0));
    assert_eq!(e.heights[PanelId::Stitch.index()], None, "and the rest fit");
    assert_eq!(e.place_of(PanelId::Threads), Place::Float);
    assert_eq!(
        e.float_at[PanelId::Threads.index()],
        Pos2::new(500.0, 200.0)
    );
    assert_eq!(e.place_of(PanelId::Document), Place::Left);
    let at = |p: PanelId| e.order.iter().position(|&q| q == p).unwrap();
    assert!(
        at(PanelId::Document) < at(PanelId::Objects),
        "{:?}",
        e.order
    );
    assert_eq!(e.iconic, [false, true]);
    assert!(!e.visible(PanelId::Lettering));
    assert!(e.collapsed(PanelId::Document));
    assert!(!e.left && e.right);
    assert_eq!(
        e.lead_of(PanelId::Transform),
        PanelId::Stitch,
        "tab groups too"
    );
    assert_eq!(e.active[PanelId::Stitch.index()], Some(PanelId::Transform));
    let _ = std::fs::remove_file(file);
}

/// A finger drags `by` from `from`, in steps.
fn finger_drag(h: &mut Harness<'_, Studio>, from: Pos2, by: Vec2) {
    use egui::TouchPhase;
    finger(h, TouchPhase::Start, from);
    for k in 1..=6 {
        finger(h, TouchPhase::Move, from + by * (k as f32 / 6.0));
    }
    finger(h, TouchPhase::End, from + by);
    h.run_steps(2);
}

#[test]
fn a_finger_takes_hold_of_a_docks_edge_a_little_off_it() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 820.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.state_mut().dock.toggle(PanelId::Agent);
    h.state_mut().ws.view_tools.rulers = true;
    h.run_steps(2);
    let mid = h.state().ws.canvas_rect.center().y;
    // A touch anywhere: from then on it's a touch screen.
    let c = h.state().ws.canvas_rect.center();
    finger_drag(&mut h, c, Vec2::ZERO);
    assert!(touch_screen(&h.ctx));
    // 9 points in from each dock's edge: past egui's 3 for a mouse,
    // inside a finger's 12. (Not out over the canvas, which takes the
    // touches there: it's on top.)
    let canvas = h.state().ws.canvas_rect;
    finger_drag(
        &mut h,
        Pos2::new(canvas.right() + 9.0, mid),
        Vec2::new(-60.0, 0.0),
    );
    // (As with a mouse, the edge goes to where the finger is.)
    let wider = h.state().ws.canvas_rect;
    assert_eq!(
        wider.right(),
        canvas.right() + 9.0 - 60.0,
        "the right dock is wider: {canvas:?} → {wider:?}"
    );
    finger_drag(
        &mut h,
        // The dock now ends at the outside of the left ruler.
        Pos2::new(wider.left() - crate::rulers::STRIP - 9.0, mid),
        Vec2::new(60.0, 0.0),
    );
    let both = h.state().ws.canvas_rect;
    assert_eq!(
        both.left(),
        wider.left() - 9.0 + 60.0,
        "the left dock is wider: {wider:?} → {both:?}"
    );
    assert_eq!(h.state().ed.doc.shapes.len(), 0, "nothing drawn");
}

#[test]
fn a_mouse_keeps_egui_s_narrow_edge() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 820.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.run_steps(2);
    assert!(!touch_screen(&h.ctx), "no grabbers with a mouse");
    let canvas = h.state().ws.canvas_rect;
    let from = Pos2::new(canvas.right() + 9.0, canvas.center().y);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    h.hover_at(from - Vec2::new(60.0, 0.0));
    h.run_steps(1);
    h.drop_at(from - Vec2::new(60.0, 0.0));
    h.run_steps(2);
    assert_eq!(h.state().ws.canvas_rect, canvas, "9 points off isn't the edge");
}

#[test]
fn every_panel_fits_the_right_dock_at_its_narrowest() {
    use egui_kittest::kittest::NodeT;
    // Each panel alone, with nothing selected and with a fill and a
    // satin selected: nothing in it reaches past the dock's margin.
    // (A dock doesn't widen for what's in it: what didn't fit would be
    // cut off at its edge.)
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    let size = Vec2::new(1180.0, 820.0);
    // (And text, whose settings are the Lettering panel's.)
    let mut texts = Studio::with_file(None, None);
    let r = texts.run_mcp_call("add_text", &serde_json::json!({ "text": "CAMP", "size_mm": 15.0 }));
    assert!(!r.is_error);
    let texts = texts.ed.doc.clone();
    for (text, sel) in [(false, None), (false, Some(0)), (false, Some(2)), (false, Some(3)), (true, Some(0))] {
        for only in ALL {
            let mut s = Studio::with_file((!text).then(|| badge.clone()), sel);
            s.prefs.advanced = true;
            if text {
                s.set_document(texts.clone());
                s.set_selection(&[0]);
            }
            for p in ALL {
                s.dock.hidden[p.index()] = p != only;
            }
            let mut h = Harness::builder()
                .with_size(size)
                .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
            h.run_steps(3);
            // The dock's edge, dragged as far right as it goes.
            let edge = Pos2::new(h.state().ws.canvas_rect.max.x + 1.0, 400.0);
            let to = edge + Vec2::new(200.0, 0.0);
            h.hover_at(edge);
            h.run_steps(1);
            h.drag_at(edge);
            h.run_steps(1);
            h.hover_at(to);
            h.run_steps(1);
            h.drop_at(to);
            h.run_steps(3);
            let dock = h.state().ws.canvas_rect.max.x;
            // (Nothing to show: no dock.)
            if size.x - dock < 100.0 {
                continue;
            }
            let most = crate::app::RIGHT_DOCK_NARROWEST + 20.0;
            assert!(size.x - dock < most, "at its narrowest: {}", size.x - dock);
            for n in h.root().query_all(egui_kittest::kittest::by()) {
                let node = n.accesskit_node();
                let Some(b) = node.bounding_box() else {
                    continue;
                };
                // (A panel's scroll bar is in the margin, where it's meant
                // to be.)
                if (b.x0 as f32) < dock
                    || b.y0 < 60.0
                    || b.y0 > 780.0
                    || node.role() == egui::accesskit::Role::ScrollBar
                {
                    continue;
                }
                assert!(
                    b.x1 as f32 <= size.x - 12.0,
                    "{only:?} (selected {sel:?}): {:?} {:?} reaches {:.0}, past the dock's margin",
                    node.role(),
                    node.label(),
                    b.x1
                );
            }
        }
    }
}

#[test]
fn a_panel_opened_in_a_flyout_shows_all_of_itself() {
    use egui_kittest::kittest::NodeT;
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    let flyout = |h: &Harness<'_, Studio>| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::unique("panel-flyout")))
            .expect("the flyout is open")
    };
    let open = |collapsed: bool| {
        // The right dock as icons, a fill selected (the Stitch panel's
        // settings are long).
        let mut s = Studio::with_file(Some(badge.clone()), Some(3));
        s.dock.iconic = [false, true];
        s.dock.collapsed[PanelId::Stitch.index()] = collapsed;
        let mut h = Harness::builder()
            .with_size(Vec2::new(1180.0, 820.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
        h.run_steps(3);
        panel_button(&h, "Stitch").click();
        h.run_steps(30);
        h
    };
    let full = flyout(&open(false));
    let mut h = open(true);
    let shut = flyout(&h);
    assert!(shut.height() < 40.0, "just its header: {shut:?}");
    // Opened in the flyout: as tall as it is opened in the first place.
    h.get_by_label("Stitch panel").click();
    h.run_steps(30);
    let opened = flyout(&h);
    assert!(full.height() > 200.0, "{full:?}");
    assert_eq!(opened, full, "all of the panel, not a scroll of it");
    let header = h
        .get_by_label("Stitch panel")
        .accesskit_node()
        .bounding_box()
        .unwrap();
    assert!(
        (header.x1 - header.x0) as f32 >= opened.width() - 2.0,
        "the header as wide as the flyout: {header:?} in {opened:?}"
    );
    // And back.
    h.get_by_label("Stitch panel").click();
    h.run_steps(30);
    assert_eq!(flyout(&h), shut);
}

#[test]
fn reset_panels_puts_the_docks_back_to_the_widths_they_start_at() {
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(None, None),
        );
    h.run_steps(3);
    // (The dock starts 8 points past where the canvas ends.)
    let width = |h: &Harness<'_, Studio>| 1400.0 - (h.state().ws.canvas_rect.max.x + 8.0);
    assert!((width(&h) - crate::app::RIGHT_DOCK_START).abs() < 1.5, "{}", width(&h));
    // Its edge dragged: wider, and it stays so.
    // (Beside the Layers list, clear of the foot of any panel: there
    // the few points of a panel's own edge, for its height, are on top.)
    let edge = Pos2::new(h.state().ws.canvas_rect.max.x + 8.0, 150.0);
    drag(&mut h, edge, edge - Vec2::new(60.0, 0.0));
    assert!(width(&h) > crate::app::RIGHT_DOCK_START + 40.0, "{}", width(&h));
    h.state_mut().run_action(crate::commands::Action::ResetPanels);
    h.run_steps(3);
    assert!((width(&h) - crate::app::RIGHT_DOCK_START).abs() < 1.5, "{}", width(&h));
}

#[test]
fn a_window_s_panel_scrolls_under_its_header() {
    use egui_kittest::kittest::NodeT;
    // A short window: the Stitch panel's settings, in a flyout, are
    // taller than the room for them.
    let badge = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/badge.svg");
    let mut s = Studio::with_file(Some(badge), Some(2));
    s.prefs.advanced = true;
    s.dock.iconic = [false, true];
    let mut h = Harness::builder()
        .with_size(Vec2::new(1180.0, 600.0))
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.run_steps(3);
    panel_button(&h, "Stitch").click();
    h.run_steps(4);
    let at = |h: &Harness<'_, Studio>, label: &str| {
        h.get_by_label(label)
            .accesskit_node()
            .bounding_box()
            .unwrap()
    };
    let flyout = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("panel-flyout")))
        .unwrap();
    let header = at(&h, "Stitch panel");
    let last = at(&h, "Reset to Defaults");
    assert!(
        last.y0 as f32 > flyout.bottom(),
        "the settings run on past the flyout: {last:?} {flyout:?}"
    );
    // Scrolled to the end: the header is where it was, the end in sight.
    h.get_by_label("Reset to Defaults").scroll_to_me();
    h.run_steps(4);
    assert_eq!(at(&h, "Stitch panel"), header, "the header stays put");
    let last = at(&h, "Reset to Defaults");
    assert!(
        (last.y1 as f32) <= flyout.bottom() && last.y0 > header.y1,
        "the end shows under the header: {last:?} {flyout:?}"
    );
}

/// Text selected, Lettering's above the other panels but for Layers at
/// the top, which doesn't move: as panels, and as icons.
#[test]
fn lettering_opens_under_layers() {
    use PanelId::{Lettering, Objects, Sequence, Stitch};
    let mut h = harness();
    let spec = zigzag::document::TextSpec { text: "HI".into(), ..Default::default() };
    let text = h.state_mut().add_lettering(&spec, (0.0, 0.0)).unwrap();
    h.state_mut().set_selection(&[]);
    h.run_steps(4);
    let top = |h: &Harness<'_, Studio>, n: usize| -> Vec<PanelId> {
        h.state().panels_in(Place::Right).into_iter().take(n).collect()
    };
    assert_eq!(top(&h, 2), [Objects, Stitch]);
    // (By the group's height handle: Layers and its tab have one.)
    let foot = |h: &Harness<'_, Studio>, title: &str| {
        h.get_by_label(&format!("{title} panel height")).rect().bottom()
    };
    // (Sequence is the tab in front, at first.)
    let tab = |h: &Harness<'_, Studio>| h.get_by_label("Sequence panel").rect().top();
    let layers = tab(&h);
    h.state_mut().set_selection(&[text]);
    h.run_steps(8);
    assert_eq!(top(&h, 3), [Objects, Lettering, Stitch]);
    assert_eq!(tab(&h), layers, "it didn't move");
    let feet = ["Sequence", "Lettering", "Stitch"].map(|p| foot(&h, p));
    assert!(feet[0] < feet[1] && feet[1] < feet[2], "{feet:?}");
    assert_eq!(
        h.state().panels_flat_in(Place::Right)[..3],
        [Objects, Sequence, Lettering],
        "the icons too"
    );
    // Layers as Sequence's tab is there as well.
    let dock = &mut h.state_mut().dock;
    dock.tab_of[Sequence.index()] = None;
    dock.tab_of[Objects.index()] = Some(Sequence);
    dock.order = vec![Sequence];
    dock.order.extend(ALL.into_iter().filter(|&p| p != Sequence));
    assert_eq!(top(&h, 3), [Sequence, Lettering, Stitch]);
    // With Layers not at the top, or not there, Lettering's first.
    let dock = &mut h.state_mut().dock;
    dock.tab_of = [None; N];
    dock.tab_of[Sequence.index()] = Some(Objects);
    dock.order = vec![Stitch];
    dock.order.extend(ALL.into_iter().filter(|&p| p != Stitch));
    assert_eq!(top(&h, 3), [Lettering, Stitch, Objects]);
    let dock = &mut h.state_mut().dock;
    dock.order = ALL.to_vec();
    dock.hidden[Objects.index()] = true;
    dock.hidden[Sequence.index()] = true;
    assert_eq!(top(&h, 2), [Lettering, Stitch]);
    // Put above Layers, it stays there.
    let dock = &mut h.state_mut().dock;
    dock.hidden[Objects.index()] = false;
    dock.order = vec![Lettering];
    dock.order.extend(ALL.into_iter().filter(|&p| p != Lettering));
    assert_eq!(top(&h, 2), [Lettering, Objects]);
}

/// Reset Panels brings the others back, and leaves the Agent panel
/// open or closed, as it was.
#[test]
fn reset_panels_leaves_the_agent_open_or_closed() {
    for hidden in [true, false] {
        let mut d = DockState::default();
        d.hidden[PanelId::Agent.index()] = hidden;
        d.hidden[PanelId::Stitch.index()] = true;
        d.place[PanelId::Agent.index()] = Place::Right;
        d.reset_layout();
        assert_eq!(d.hidden[PanelId::Agent.index()], hidden);
        assert_eq!(d.place_of(PanelId::Agent), default_place(PanelId::Agent));
        assert!(!d.hidden[PanelId::Stitch.index()]);
    }
}
