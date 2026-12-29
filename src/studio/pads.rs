//! 3D satin, in the Stitch panel's Satin: how many smaller satins are sewn
//! under it to raise it, how big each is against the one above, and what
//! they look like from the side.

use crate::app::{Mixed, Setting};
use crate::dock::set_row;
use crate::theme::{self, Form, pal_ui};
use crate::units;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use zigzag::params::{PAD_ANGLE, PAD_STEP, Params, defaults};
use zigzag::stitch::satin::PAD_LEAST;
use zigzag::{i18n::tr, tr};

const PREVIEW: f32 = 60.0;
/// The cloth under the layers, in the picture.
const GROUND: f32 = 7.0;
/// How thick a layer is drawn: thicker than it is, to show the order.
const THICK: f32 = 10.0;
const LINEN: Color32 = Color32::from_rgb(235, 230, 219);
const CLOTH: Color32 = Color32::from_rgb(201, 171, 128);
const TOP: Color32 = Color32::from_rgb(74, 70, 68);
/// The padding, from the one right under the top down.
const PADDING: [Color32; 3] =
    [Color32::from_rgb(122, 74, 32), Color32::from_rgb(176, 106, 42), Color32::from_rgb(217, 154, 85)];

/// The rows. `fit`: how many layers there's room for, when that's known;
/// `outlines`: whether they're outlined on the canvas; `id`: of the objects
/// they're for.
pub(crate) fn rows(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    fit: Option<u8>,
    outlines: &mut bool,
    id: egui::Id,
) {
    // (Off, they take no room here: Stitch › 3D Layers turns them on.)
    let several = mixed.has(Setting::Pads) && mixed.was_set() != Some(Setting::Pads);
    let shown = pr.satin_pads() > 0 || several;
    let was = fm.ui.data_mut(|d| d.get_temp_mut_or(id.with("shown"), shown).to_owned());
    fm.ui.data_mut(|d| d.insert_temp(id.with("shown"), shown));
    if !shown {
        return;
    }
    let opened = !was;
    fm.row(tr("3D layers"), |ui, _| {
        let mut now = pr.satin_pads();
        let options = [(0, tr("Off")), (1, "1"), (2, "2"), (3, "3")];
        let tips = [
            tr("The satin is sewn flat"),
            tr("A smaller satin is sewn under it, to raise it"),
            tr("Two smaller satins are sewn under it, to raise it more"),
            tr("Three smaller satins are sewn under it: a lot of thread, for a wide satin"),
        ];
        let chosen = theme::segmented_tips_of(ui, "satin-pads", &mut now, &options, &tips, mixed.has(Setting::Pads));
        mixed.set(Setting::Pads, chosen);
        if chosen {
            pr.pads = (now > 0).then_some(now);
        }
    });
    let pads = pr.satin_pads();
    if pads == 0 || (mixed.has(Setting::Pads) && mixed.was_set() != Some(Setting::Pads)) {
        return;
    }
    // (While its stitches are worked out, as many as did before: the
    // picture doesn't come and go as the step is dragged.)
    let fit = match fit {
        Some(n) => {
            fm.ui.data_mut(|d| d.insert_temp(id, n));
            Some(n)
        }
        None => fm.ui.data(|d| d.get_temp(id)),
    };
    let sewn = fit.map_or(pads, |n| n.min(pads));
    let step = pr.pad_step_pct() / 100.0;
    let left = fm.ui.max_rect().left();
    fm.wide(|ui| {
        // (Under the labels too: the whole width of the panel.)
        let (cell, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), PREVIEW), Sense::hover());
        let rect = Rect::from_min_max(Pos2::new(left.min(cell.left()), cell.top()), cell.max);
        if opened {
            // (In a short panel, into view.)
            ui.scroll_to_rect(rect, None);
        }
        side_view(ui, rect, sewn, step);
        let r = ui.interact(rect, id.with("side"), Sense::hover());
        let r = r.on_hover_text(tr("The satin and its padding from the side, drawn thicker than they are"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, sizes(sewn, step)));
    });
    set_row(
        fm,
        mixed,
        Setting::PadStep,
        tr("Step"),
        &mut pr.pad_step,
        defaults::PAD_STEP_PCT,
        PAD_STEP,
        " %",
        1.0,
        tr("How big each layer is, against the one above it"),
    );
    if sewn < pads {
        fm.wide(|ui| {
            let least = format!("{} {}", units::field_text(PAD_LEAST / 10.0), units::current().suffix().trim());
            let said = tr!("{n} of {all} layers fit: the next would be under {width} wide", n = sewn, all = pads, width = least);
            ui.label(egui::RichText::new(said).size(11.0).color(pal_ui(ui).warning));
        });
    }
    set_row(
        fm,
        mixed,
        Setting::PadAngle,
        tr("Angle"),
        &mut pr.pad_angle,
        defaults::PAD_ANGLE_DEG,
        PAD_ANGLE,
        "°",
        1.0,
        tr("How far the layers slant from the satin's stitches, to one side and the other in turn"),
    );
    fm.wide(|ui| {
        ui.checkbox(outlines, tr("Show layer outlines"))
            .on_hover_text(tr("Outlines the layers under the satin on the canvas while it's selected"));
    });
}

/// How big the layers are against the satin, from the top one down.
fn sizes(layers: u8, step: f64) -> String {
    let all: Vec<String> =
        (1..=i32::from(layers)).map(|k| format!("{:.0} %", 100.0 * step.powi(k))).collect();
    tr!("Layers: {sizes} of its size", sizes = all.join(", "))
}

/// The satin over `layers` smaller ones, cut across: each lies over those
/// under it.
fn side_view(ui: &egui::Ui, rect: Rect, layers: u8, step: f64) {
    const STEPS: usize = 48;
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    painter.rect_filled(rect, 5.0, LINEN);
    let base = rect.bottom() - GROUND;
    let ground = Rect::from_min_max(Pos2::new(rect.left(), base), rect.max);
    painter.rect_filled(ground, egui::CornerRadius { sw: 5, se: 5, ..Default::default() }, CLOTH);
    let half = (rect.width() * 0.34).min(100.0);
    let sizes: Vec<f32> = (0..=i32::from(layers)).map(|k| half * step.powi(k) as f32).collect();
    // How high they reach at `x`, from the lowest up to the `k`th from the top.
    let height = |k: usize, x: f32| -> f32 {
        let lifts = sizes[k..].iter().map(|w| (1.0 - (x / w).powi(2)).max(0.0).powf(0.8));
        THICK * lifts.sum::<f32>()
    };
    let middle = rect.center().x;
    for (k, &w) in sizes.iter().enumerate() {
        let color = if k == 0 { TOP } else { PADDING[(k - 1).min(PADDING.len() - 1)] };
        let edge: Vec<Pos2> = (0..=STEPS)
            .map(|i| {
                let x = -w * (std::f32::consts::PI * i as f32 / STEPS as f32).cos();
                Pos2::new(middle + x, base - height(k, x))
            })
            .collect();
        // (In strips: the whole of it isn't convex.)
        let mut mesh = egui::Mesh::default();
        for p in &edge {
            mesh.colored_vertex(*p, color);
            mesh.colored_vertex(Pos2::new(p.x, base), color);
        }
        for i in 0..STEPS as u32 {
            mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
            mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(edge, Stroke::new(1.0, LINEN)));
    }
}

#[cfg(test)]
mod tests;
