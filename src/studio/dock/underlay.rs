//! The Stitch panel's underlay settings, for satins and fills.

use super::{set_row, stitch_menu};
use crate::app::{Mixed, Setting};
use crate::theme::{self, Form};
use eframe::egui;
use zigzag::i18n::{tr, trc};
use zigzag::params::{Params, defaults, fill_underlay, underlay};
use zigzag::tr;

/// What a menu of checkboxes says is on: their names, or none.
fn listed<'a>(on: impl Iterator<Item = &'a str>) -> String {
    let on: Vec<&str> = on.collect();
    if on.is_empty() { tr("None").to_string() } else { on.join(", ") }
}

/// Keep the selector and its details together, including when a custom
/// inset or gap brings the whole group above More in a compact panel.
pub(super) fn underlay_rows(
    fm: &mut Form,
    mixed: &Mixed,
    pr: &mut Params,
    f: &zigzag::params::Fabric,
    details_id: egui::Id,
    satin_width: Option<f64>,
) {
    use zigzag::params::{
        MAX_UNDERLAY_ANGLE_DEG, MAX_UNDERLAY_INSET_MM, MAX_UNDERLAY_LEN_MM,
        MAX_UNDERLAY_SPACING_MM, MIN_UNDERLAY_ANGLE_DEG, MIN_UNDERLAY_LEN_MM,
        MIN_UNDERLAY_SPACING_MM,
    };
    let many = mixed.has(Setting::Underlay);
    let (now, auto, inset, gap, len, angle, len_default) = if let Some(width) = satin_width {
        let now = pr.satin_underlay_for(f, width);
        (
            now,
            pr.satin_underlay.is_none() && pr.underlay_on(),
            now & (underlay::CONTOUR | underlay::ZIGZAG) != 0,
            now & underlay::ZIGZAG != 0,
            now & (underlay::CENTER | underlay::CONTOUR) != 0,
            false,
            defaults::SATIN_UNDERLAY_LEN_MM,
        )
    } else {
        let now = pr.fill_underlay_asked(f);
        let sewn = pr.fill_underlay_for(f);
        let has_rows = sewn & fill_underlay::ROWS != 0;
        (
            now,
            pr.fill_underlay.is_none() && pr.underlay_on(),
            sewn != 0,
            has_rows,
            sewn != 0,
            has_rows,
            if has_rows { defaults::FILL_UNDERLAY_LEN_MM } else { defaults::FILL_WALK_LEN_MM },
        )
    };
    let inset = inset || mixed.has(Setting::UnderlayInset);
    let len = len || mixed.has(Setting::UnderlayLen);
    let angle = angle || (satin_width.is_none() && mixed.has(Setting::UnderlayAngle));
    let changed = (inset && (pr.underlay_inset.is_some() || mixed.has(Setting::UnderlayInset)))
        || (gap && (pr.underlay_spacing.is_some() || mixed.has(Setting::UnderlaySpacing)))
        || (len && (pr.underlay_len.is_some() || mixed.has(Setting::UnderlayLen)))
        || (angle && (pr.underlay_angle.is_some() || mixed.has(Setting::UnderlayAngle)));
    if !fm.advanced(!auto || many || changed) {
        return;
    }
    let details = (inset || gap || len || angle).then_some(changed);
    let (picked, open) = fm.disclosure_row(tr("Underlay"), details_id, details, None, |ui, lid| {
        if satin_width.is_some() {
            let parts = &[
                (
                    underlay::CENTER,
                    trc("underlay", "Center"),
                    tr("A run down the middle: anchors narrow columns"),
                ),
                (
                    underlay::CONTOUR,
                    tr("Contour"),
                    tr("Runs just inside both edges: crisp edges on wide columns"),
                ),
                (
                    underlay::ZIGZAG,
                    tr("Zigzag"),
                    tr("Sparse zigzag: lifts and supports wide columns"),
                ),
            ];
            let tip = tr!(
                "None under {width} on this fabric, center walk to {limit}, contour + zigzag above",
                width = crate::units::fmt_mm(f.satin_underlay_from),
                limit = crate::units::fmt_mm(4.0)
            );
            underlay_menu(ui, lid, "satin-underlay", parts, now, auto, &tip, many)
        } else {
            let parts = &[
                (
                    fill_underlay::WALK,
                    tr("Edge walk"),
                    tr("A run just inside the edge: keeps the edges from curling"),
                ),
                (
                    fill_underlay::ROWS,
                    trc("underlay", "Rows"),
                    tr("Sparse rows across the fill's: hold the cloth flat under it"),
                ),
            ];
            let tip = if f.fill_edge_walk {
                tr("What this fabric needs: an edge walk and rows")
            } else {
                tr("What this fabric needs: rows")
            };
            underlay_menu(ui, lid, "fill-underlay", parts, now, auto, tip, many)
        }
    });
    if let Some(set) = picked {
        if satin_width.is_some() {
            pr.satin_underlay = set;
        } else {
            pr.fill_underlay = set;
        }
        pr.underlay = None;
        mixed.set(Setting::Underlay, true);
    }
    if open {
        fm.details(details_id, |fm| {
            if inset {
                set_row(
                    fm, mixed, Setting::UnderlayInset, tr("Inset"), &mut pr.underlay_inset,
                    defaults::UNDERLAY_INSET_MM, 0.0..=MAX_UNDERLAY_INSET_MM, " mm", 0.05,
                    tr("How far inside the edge the underlay runs; 0 puts it on the edge"),
                );
            }
            if gap {
                let (label, default) = if satin_width.is_some() {
                    (tr("Zigzag gap"), defaults::ZIGZAG_SPACING_MM)
                } else {
                    (tr("Row gap"), f.fill_underlay_spacing)
                };
                set_row(
                    fm, mixed, Setting::UnderlaySpacing, label, &mut pr.underlay_spacing, default,
                    MIN_UNDERLAY_SPACING_MM..=MAX_UNDERLAY_SPACING_MM, " mm", 0.1,
                    tr("Smaller gaps make the underlay denser without changing the top stitches"),
                );
            }
            if len && satin_width.is_none() && now == (fill_underlay::WALK | fill_underlay::ROWS) {
                combined_underlay_length(fm, mixed, &mut pr.underlay_len);
            } else if len {
                set_row(
                    fm, mixed, Setting::UnderlayLen, tr("Length"), &mut pr.underlay_len, len_default,
                    MIN_UNDERLAY_LEN_MM..=MAX_UNDERLAY_LEN_MM, " mm", 0.1,
                    tr("Stitch length of the underlay passes"),
                );
            }
            if angle {
                set_row(
                    fm, mixed, Setting::UnderlayAngle, tr("Angle"), &mut pr.underlay_angle,
                    defaults::UNDERLAY_ANGLE_DEG,
                    MIN_UNDERLAY_ANGLE_DEG..=MAX_UNDERLAY_ANGLE_DEG, "°", 1.0,
                    tr("Angle of the underlay rows relative to the top fill; 90° runs across it"),
                );
            }
        });
    }
}

/// The walk and rows have different defaults. Show Auto until one
/// length is set for both, including an explicit 2 or 3 mm.
pub(super) fn combined_underlay_length(fm: &mut Form, mixed: &Mixed, length: &mut Option<f64>) {
    use zigzag::params::{MAX_UNDERLAY_LEN_MM, MIN_UNDERLAY_LEN_MM};
    fm.row(tr("Length"), |ui, lid| {
        let many = mixed.has(Setting::UnderlayLen);
        let placeholder = if many { Some(theme::MIXED) } else { length.is_none().then(|| tr("Auto")) };
        let range = MIN_UNDERLAY_LEN_MM..=MAX_UNDERLAY_LEN_MM;
        let shown = length.unwrap_or(defaults::FILL_UNDERLAY_LEN_MM);
        let mut v = shown;
        ui.spacing_mut().slider_width = theme::length_slider_width(ui);
        // An off-track home allows double-click to reset without catching
        // the handle at either pass's usual length.
        let (r, reset) = theme::slider_home(ui, &mut v, placeholder.is_some(), range.clone(), 0.1, 0.);
        let slid = theme::slid(&r);
        r.labelled_by(lid).on_hover_text(format!(
            "{}\n{} · {}  {} · {}  {}",
            tr("Stitch length of the underlay passes"), tr("Auto"),
            tr("Edge walk"), theme::length_said(defaults::FILL_WALK_LEN_MM, 0.1),
            trc("underlay", "Rows"), theme::length_said(defaults::FILL_UNDERLAY_LEN_MM, 0.1),
        ));
        if !slid || reset {
            v = shown;
        }
        let (_, typed) = theme::length_field(ui, &mut v, placeholder, range, 0.1);
        if reset || slid || typed {
            *length = (!reset).then_some(v);
            mixed.set(Setting::UnderlayLen, true);
        }
    });
}

/// The parts picked, or Automatic. No outer value means no edit.
#[allow(clippy::too_many_arguments)]
fn underlay_menu(
    ui: &mut egui::Ui,
    lid: egui::Id,
    id: &str,
    parts: &[(u8, &str, &str)],
    now: u8,
    auto: bool,
    tip: &str,
    many: bool,
) -> Option<Option<u8>> {
    let automatic = |ui: &mut egui::Ui| {
        let mut on = auto;
        theme::check_of(ui, &mut on, tr("Automatic"), many)
            .on_hover_text(tip)
            .changed()
            .then(|| (!on).then_some(now))
    };
    let each = |ui: &mut egui::Ui| {
        let mut picked = None;
        for &(bit, name, tip) in parts {
            let mut on = now & bit != 0;
            if theme::check_of(ui, &mut on, name, many).on_hover_text(tip).changed() {
                // (Mixed, it's the one part that's clicked: the first
                // object's others aren't shown.)
                let others = if many { 0 } else { now };
                picked = Some(Some(if on { others | bit } else { others & !bit }));
            }
        }
        picked
    };
    let said = if many {
        theme::MIXED.to_string()
    } else if auto {
        tr("Automatic").to_string()
    } else {
        listed(parts.iter().filter(|x| now & x.0 != 0).map(|x| x.1))
    };
    let menu = egui::ComboBox::from_id_salt(id)
        .selected_text(&said)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    stitch_menu(ui, lid, menu, &said, |ui| automatic(ui).or(each(ui))).inner.flatten()
}
