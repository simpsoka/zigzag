use super::*;
use super::underlay::combined_underlay_length;
use zigzag::params::{fill_underlay, underlay};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

mod around;
mod compact;
mod docks;
mod fill;
mod issues;
mod layers;
mod pattern;
mod rows;
mod satin;
mod sequence;
mod settings;
mod stitch;
mod storage;
mod thread;
mod transform;

/// The panel's tab or icon called `label`: not the menu of that name,
/// which Windows and Linux have in the window (the Mac's is the
/// system's), above the panels.
fn panel_button<'h>(h: &'h Harness<'_, Studio>, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by_label(label)
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap_or_else(|| panic!("no {label:?}"))
}

fn satin_arrow(h: &Harness<'_, Studio>, label: &str) -> Rect {
    use egui_kittest::kittest::NodeT;
    let label = if label == "Stitch" { "Options" } else { label };
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .find(|n| n.accesskit_node().supports_expand_collapse())
        .unwrap_or_else(|| panic!("no {label} disclosure"))
        .rect()
}

fn toggle_satin_details(h: &mut Harness<'_, Studio>, label: &str) {
    let at = satin_arrow(h, label).center();
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(6);
}

/// A small window in the Compact layout, with only `panel` showing.
fn compact_harness(panel: PanelId, doc: zigzag::document::Document) -> Harness<'static, Studio> {
    let mut s = Studio::with_file(None, None);
    s.prefs.compact = true;
    s.prefs.advanced = true;
    for p in ALL {
        s.dock.hidden[p.index()] = p != panel;
        s.dock.tab_of[p.index()] = None;
    }
    let mut h = Harness::builder()
        .with_size(Vec2::new(968.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), s);
    h.state_mut().set_document(doc);
    h.run_steps(20);
    h
}

/// A filled stroke 14 mm wide along a third of a circle 30 mm in
/// radius, set to Satin.
fn wide_satin_stroke() -> zigzag::document::Document {
    let at = |k: usize, r: f64| {
        let a = (200.0 + 140.0 * k as f64 / 60.0).to_radians();
        format!("{:.3},{:.3}", 50.0 + r * a.cos(), 60.0 + r * a.sin())
    };
    let pts: Vec<String> =
        (0..=60).map(|k| at(k, 37.0)).chain((0..=60).rev().map(|k| at(k, 23.0))).collect();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path id="stroke satin" fill="#c00000" d="M{} Z"/></svg>"##,
        pts.join(" L")
    );
    zigzag::document::Document::from_svg(&svg, "t", None).unwrap()
}

fn three_squares() -> zigzag::document::Document {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#00a000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#0000c0"/>
        </svg>"##;
    zigzag::document::Document::from_svg(svg, "t", None).unwrap()
}

/// [`three_squares`], all in one thread.
fn three_red_squares() -> zigzag::document::Document {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="40mm" viewBox="0 0 100 40">
            <rect id="one" x="5" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="two" x="25" y="5" width="15" height="15" fill="#c00000"/>
            <rect id="three" x="45" y="5" width="15" height="15" fill="#c00000"/>
        </svg>"##;
    zigzag::document::Document::from_svg(svg, "t", None).unwrap()
}

fn layer_row(h: &Harness<'_, Studio>, name: &str) -> Rect {
    use egui_kittest::kittest::{NodeT, Queryable};
    h.query_all_by_label(name)
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ListItem)
        .unwrap()
        .rect()
}

/// Press, let go, at `at`.
fn press_at(h: &mut Harness<'_, Studio>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    // (Not so soon that the next is a double-click.)
    h.run_steps(40);
}

fn harness() -> Harness<'static, Studio> {
    let path =
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/badge.svg"));
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.frame(ui),
            Studio::with_file(Some(path), None),
        );
    // As it starts outside tests: the Agent in the left dock.
    h.state_mut().dock.reveal(PanelId::Agent);
    h.run_steps(3);
    h
}

fn drag(h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for k in 1..=5 {
        h.hover_at(from + (to - from) * (k as f32 / 5.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(3);
}

fn on_bar<S>(h: &egui_kittest::Harness<'_, S>, name: &str, t: f64) -> Pos2 {
    use egui_kittest::kittest::{NodeT, Queryable};
    let r = h
        .query_all_by_label(name)
        .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Slider)
        .unwrap_or_else(|| panic!("no {name}"))
        .rect();
    let inset = r.height() / 2.5 * 0.75;
    Pos2::new(egui::lerp(r.left() + inset..=r.right() - inset, t as f32), r.center().y)
}

/// A finger on a touch screen: the touch, and the pointer it stands for.
fn finger(h: &mut Harness<'_, Studio>, phase: egui::TouchPhase, pos: Pos2) {
    use egui::{Event, TouchDeviceId, TouchId, TouchPhase};
    h.event(Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(0),
        phase,
        pos,
        force: None,
    });
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    match phase {
        TouchPhase::Start => {
            h.event(Event::PointerMoved(pos));
            h.event(button(true));
        }
        TouchPhase::Move => h.event(Event::PointerMoved(pos)),
        TouchPhase::End | TouchPhase::Cancel => {
            h.event(button(false));
            h.event(Event::PointerGone);
        }
    }
    h.run_steps(1);
}
