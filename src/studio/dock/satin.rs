//! The Stitch panel's satin settings: a satin's shape, brush and corners,
//! how its stitches are laid, and what's said of one too wide to sew as one.

use super::{mixed_choice, set_row, stitch_menu};
use crate::app::{Mixed, Setting};
use crate::icons::Icon;
use crate::theme::{self, Form, pal_ui};
use crate::widgets::{satin_corner_icon, satin_style_icon};
use eframe::egui::{self, Color32};
use zigzag::i18n::{tr, trc};
use zigzag::params::{Params, defaults};
use zigzag::tr;

/// See [`Studio::satin_said`].
pub(super) struct SatinSaid {
    pub(super) uid: usize,
    /// It's sewn as a fill, and why. Empty when it isn't.
    pub(super) filled: String,
    /// It's sewn in rows that turn with it: wider than a satin stitch goes.
    pub(super) rows: Option<String>,
    /// Whether it can be drawn in to a satin stitch's width.
    pub(super) narrows: bool,
}

impl SatinSaid {
    pub(super) fn any(&self) -> bool {
        !self.filled.is_empty() || self.rows.is_some()
    }

    /// Say it. Whether Narrow to Satin Width was clicked, the way to a
    /// stitch right across it.
    pub(super) fn show(&self, ui: &mut egui::Ui) -> bool {
        use zigzag::checks::{SAID_FILLED, SAID_ROWS};
        let p = pal_ui(ui);
        if !self.filled.is_empty() {
            theme::callout_brief(ui, (self.uid, SAID_FILLED), p.warning, Icon::Warning, &self.filled);
        }
        let Some(rows) = &self.rows else { return false };
        theme::callout_brief(ui, (self.uid, SAID_ROWS), p.secondary, Icon::Info, rows);
        self.narrows
            && ui
                .add(egui::Button::new(tr("Narrow to Satin Width")).small())
                .on_hover_text(tr!(
                    "Draw it in to {width} where it's wider, so one stitch goes right across it",
                    width = crate::units::fmt_mm(zigzag::stitch::satin::AUTO_MAX_WIDTH / 10.0)
                ))
                .clicked()
    }
}

/// Only filled satins that can switch between a column and a border
/// have a Shape selector. Its details follow the selected shape. `fixed`:
/// it's a column, by its own stitch directions, and the rows are dimmed.
pub(super) fn satin_shape_rows(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    id: egui::Id,
    default_width: f64,
    (show_brushes, fixed, pen): (bool, bool, bool),
) {
    let overlap = !pr.is_border()
        && !mixed.has(Setting::Border)
        && (pr.satin_overlap() || mixed.has(Setting::Overlap));
    let details = if mixed.has(Setting::Border) || overlap {
        None
    } else if pr.is_border() {
        Some(
            pr.width.is_some()
                || pr.satin_position.is_some()
                || pr.satin_brush.unwrap_or_default() != Default::default()
                || mixed.has(Setting::Brush)
                || mixed.has(Setting::BrushAngle)
                || mixed.has(Setting::Width)
                || mixed.has(Setting::Position),
        )
    } else {
        Some(!pr.satin_cut() || mixed.has(Setting::Corners))
    };
    let (_, open) = fm.disclosure_row(tr("Shape"), id, details, None, |ui, _| {
        let width = theme::length_slider_width(ui);
        ui.scope(|ui| {
            ui.set_width(width);
            if fixed {
                ui.disable();
            }
            let mut border = pr.is_border();
            if mixed_choice(mixed, Setting::Border, |many| {
                theme::segmented_of(
                    ui,
                    "satin-shape",
                    &mut border,
                    &[(false, tr("Column")), (true, tr("Border"))],
                    many,
                )
            }) {
                pr.border = border.then_some(true);
            }
        });
    });
    // (Overlapping strokes aren't offered: they leave more letters
    // with seams and satin piled three deep than columns do. An
    // object that has them can be put back.)
    if overlap {
        fm.row(trc("satin", "Columns"), |ui, _| {
            let mut overlap = pr.satin_overlap();
            let r = ui.scope(|ui| {
                mixed_choice(mixed, Setting::Overlap, |many| {
                    theme::segmented_of(
                        ui,
                        "satin-columns",
                        &mut overlap,
                        &[(false, tr("Strokes")), (true, tr("Overlapping"))],
                        many,
                    )
                })
            });
            r.response.on_hover_text(tr("This text is set to overlapping strokes, which are no longer offered: they leave more seams and piled satin than columns. Strokes puts it back."));
            if r.inner {
                pr.overlap = overlap.then_some(true);
            }
        });
    }
    if open {
        fm.details(id, |fm| satin_shape_controls(fm, pr, mixed, default_width, (show_brushes, fixed, pen)));
    }
}

/// A satin line's brush, and the angle a flat or an oval one is held at.
/// (`pen`: it was painted with a pen that said how hard it was pressed, so
/// Pressure is among the brushes.)
pub(super) fn satin_brush_rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, show_menu: bool, pen: bool) {
    fm.row(trc("tool", "Brush"), |ui, lid| {
        use zigzag::editor::tools::brush::brush_name;
        use zigzag::stitch::satin::SatinBrush;
        let many = mixed.has(Setting::Brush);
        let nib = pr.satin_brush.unwrap_or_default();
        let label = if many { theme::MIXED } else { brush_name(nib) };
        let menu = egui::ComboBox::from_id_salt("satin-brush");
        let compact = theme::length_slider_width(ui) < 100.;
        let icon = egui::Atom::paint([16., 16.], move |ui, args| {
            crate::flyout::RowIcon::Brush(nib).paint(ui.painter(), args.rect, args.fallback_text_color);
        });
        let items = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let pen = pen || nib == SatinBrush::Pressure;
            for brush in SatinBrush::ALL.into_iter().filter(|&b| b != SatinBrush::Pressure || pen) {
                let icon = crate::flyout::RowIcon::Brush(brush);
                if crate::flyout::menu_row(
                    ui,
                    icon,
                    brush_name(brush),
                    "",
                    !many && nib == brush,
                    true,
                )
                .clicked()
                {
                    // (Another brush is held its own
                    // way to begin with.)
                    if many || nib != brush {
                        pr.satin_brush_turn = None;
                    }
                    pr.satin_brush = Some(brush);
                    mixed.set(Setting::Brush, true);
                    ui.close();
                }
            }
        };
        let shown = if compact {
            // Fit the nib and arrow. Keep the name for hover and assistive tools.
            ui.spacing_mut().button_padding.x = 5.;
            ui.spacing_mut().icon_width = 10.;
            let menu = if many { menu.selected_text(label) } else { menu.selected_text(icon) };
            let shown = menu.width(40.).show_ui(ui, items);
            theme::name_menu(shown.response.clone(), trc("tool", "Brush"), label);
            shown
        } else {
            ui.spacing_mut().button_padding.x = 6.;
            let menu = if many { menu.selected_text(label) } else { menu.selected_text((icon, label)) };
            stitch_menu(ui, lid, menu, label, items)
        };
        if show_menu {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
        }
    });
    // A flat or an oval brush has an edge to hold: a
    // calligraphy pen's angle.
    let edged = pr.satin_brush.filter(|b| b.axis().is_some() && !mixed.has(Setting::Brush));
    if let Some(brush) = edged {
        let own = brush.angle(0.0).unwrap_or(0.0);
        let was = pr.satin_brush_turn.and_then(|t| brush.angle(t));
        let mut angle = was;
        set_row(
            fm,
            mixed,
            Setting::BrushAngle,
            tr("Angle"),
            &mut angle,
            own,
            0.0..=179.0,
            "°",
            1.0,
            zigzag::editor::tools::brush::angle_tip(),
        );
        if angle != was {
            pr.set_satin_brush_angle(angle);
        }
    }
}

fn satin_shape_controls(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    default_width: f64,
    (show_brushes, fixed, pen): (bool, bool, bool),
) {
    if pr.is_border() {
        satin_brush_rows(fm, pr, mixed, show_brushes, pen);
        satin_dimensions(fm, pr, mixed, default_width, true);
        return;
    }
    // How a filled satin's strokes meet: cut, corners squared, one
    // stroke run on and the other ended against it (the default);
    // or mitred, each stroke a column (its chordal axis), where
    // that sews cleanly (Auto) or everywhere.
    fm.row(tr("Corners"), |ui, _| {
        // (0 Auto, 1 Mitred, 2 Cut.)
        let mut how: u8 = if pr.satin_cut() {
            2
        } else if pr.satin_mitred() {
            1
        } else {
            0
        };
        let r = ui.scope(|ui| {
            if fixed {
                ui.disable();
            }
            mixed_choice(mixed, Setting::Corners, |many| {
                theme::segmented_of(
                    ui,
                    "satin-corners",
                    &mut how,
                    &[
                        (0, tr("Auto")),
                        (1, trc("corners", "Mitred")),
                        (2, trc("corners", "Cut")),
                    ],
                    many,
                )
            })
        });
        r.response.on_hover_text(tr("Mitred: each stroke of a letter is its own column, and where two meet at a corner both end on the line between them. Cut: the shape is cut into columns where its strokes part, corners squared, one stroke running on and the other ending against it. Auto: mitred, unless a corner is too sharp for a mitre to sew cleanly (the point of a V) or a join can't be read clearly, when it's cut. Cut is the default."));
        if r.inner {
            // (Cut, the default, is nothing set.)
            pr.cut = (how != 2).then_some(false);
            pr.mitred = (how == 1).then_some(true);
        }
    });
}

pub(super) fn satin_dimensions(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    default_width: f64,
    on_its_line: bool,
) {
    set_row(
        fm,
        mixed,
        Setting::Width,
        tr("Width"),
        &mut pr.width,
        default_width,
        0.6..=10.0,
        " mm",
        0.1,
        "",
    );
    if on_its_line {
        set_row(
            fm,
            mixed,
            Setting::Position,
            tr("Position"),
            &mut pr.satin_position,
            zigzag::params::defaults::SATIN_POSITION_PCT,
            0.0..=100.0,
            " %",
            1.0,
            tr("Where the satin sits on the edge: 0 all outside, 50 centered, 100 all inside. On an open line, 100 is left of the way it was drawn"),
        );
    }
}

#[derive(Default)]
pub(super) struct SatinControls {
    pub(super) on_line: bool,
    // Different nonzero amounts still share the Random mode.
    pub(super) mixed_edges: bool,
    pub(super) chosen_edge: Option<bool>,
    pub(super) preview: Option<Setting>,
    pub(super) show_brushes: bool,
    /// Painted with a pen that says how hard it's pressed.
    pub(super) pen: bool,
    pub(super) show_styles: bool,
    pub(super) show_corners: bool,
}

pub(super) fn satin_stitch_rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, id: egui::Id, satin: &mut SatinControls) {
    let changed = pr.short_stitches_on() != defaults::SHORT_STITCHES
        || pr.satin_even() != defaults::SATIN_EVEN
        || pr.satin_lean() != 0.0
        || pr.satin_split() != Some(defaults::SATIN_SPLIT)
        || pr.satin_split_random() != 0.0
        || pr.satin_edges() != [0.; 2]
        || (satin.on_line
            && (pr.satin_corner.is_some_and(|c| c != zigzag::stitch::satin::SatinCorner::Auto)
                || mixed.has(Setting::CornerStyle)))
        || [
            Setting::ShortStitches,
            Setting::Even,
            Setting::Lean,
            Setting::Split,
            Setting::SplitRandom,
            Setting::EdgeA,
            Setting::EdgeB,
        ]
        .into_iter()
        .any(|s| mixed.has(s));
    if !fm.rare(changed || pr.style.is_some() || mixed.has(Setting::Style)) {
        return;
    }
    let (_, open) = fm.disclosure_row(tr("Stitch"), id, Some(changed), Some(tr("Options")), |ui, lid| {
        use zigzag::stitch::satin::SatinStyle;
        let choices = [
            (SatinStyle::Plain, tr("Satin")),
            (SatinStyle::SStitch, tr("S-stitch")),
            (SatinStyle::Zigzag, tr("Zig-zag")),
        ];
        let many = mixed.has(Setting::Style);
        let current = pr.satin_style();
        let label = choices.iter().find(|(v, _)| !many && *v == current)
            .map_or(theme::MIXED, |(_, name)| *name);
        // Keep the menu arrow visible even in Compact. The ellipsis
        // opens the settings shared by all three styles.
        let menu = egui::ComboBox::from_id_salt("satin-stitch");
        let width = theme::length_slider_width(ui);
        let icon = satin_style_icon(current);
        let items = |ui: &mut egui::Ui| {
            ui.spacing_mut().icon_spacing = 8.;
            ui.spacing_mut().interact_size.y = 26.;
            for (style, name) in choices {
                let selected = !many && current == style;
                if ui.selectable_label(selected, (satin_style_icon(style), name)).clicked() && !selected {
                    mixed.set(Setting::Style, true);
                    pr.style = (style != SatinStyle::Plain).then_some(style);
                }
            }
        };
        let shown = if width < 100. {
            // Fit the icon and arrow, as the Brush menu above does.
            // Hovering names it.
            let left = ui.cursor().left();
            let mut shown = ui.scope(|ui| {
                ui.spacing_mut().button_padding.x = 5.;
                ui.spacing_mut().icon_width = 10.;
                let menu = if many { menu.selected_text(label) } else { menu.selected_text(icon) };
                menu.width(40.).show_ui(ui, items)
            }).inner;
            shown.response = shown.response.labelled_by(lid).on_hover_text(label);
            // The options button stays in line with the other rows'.
            ui.add_space((left + width - shown.response.rect.right()).max(0.));
            shown
        } else {
            ui.spacing_mut().button_padding.x = 6.;
            ui.spacing_mut().icon_spacing = 6.;
            let font = egui::TextStyle::Button.resolve(ui.style());
            let name = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER).size().x;
            // (A long name, as some translations are, takes the icon's
            // place rather than being cut short.)
            let fits = name <= width - 2. * 6. - 16. - 2. * 6. - ui.spacing().icon_width;
            let menu = if fits && !many { menu.selected_text((icon, label)) } else { menu.selected_text(label) };
            stitch_menu(ui, lid, menu, label, items)
        };
        shown.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Stitch"));
            info.current_text_value = Some(label.to_owned());
            info
        });
        if satin.show_styles {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
        }
    });
    // In a short dock the Edge selector can land just below the fold.
    // Reveal newly opened rows once, leaving subsequent scrolling alone.
    let amounts = open && !satin.mixed_edges && pr.satin_edges() != [0.; 2];
    let depth = u8::from(open) + u8::from(amounts);
    let previous = fm.ui.data_mut(|d| {
        std::mem::replace(d.get_temp_mut_or_default(id.with("depth")), depth)
    });
    if open {
        fm.details(id, |fm| satin_stitch_controls(fm, pr, mixed, satin));
        if depth > previous && fm.ui.cursor().top() > fm.ui.clip_rect().bottom() {
            fm.ui.scroll_to_cursor(None);
        }
    }
}

fn satin_corner_row(fm: &mut Form, pr: &mut Params, mixed: &Mixed, show_menu: bool) {
    use zigzag::stitch::satin::SatinCorner;
    fm.row(tr("Corner"), |ui, lid| {
        let many = mixed.has(Setting::CornerStyle);
        let now = pr.satin_corner.unwrap_or_default();
        let choice = |c, side| {
            let name = match c {
                SatinCorner::Auto => tr("Auto"),
                SatinCorner::HandSewn => tr("Hand sewn"),
                SatinCorner::Mitered => trc("corners", "Mitred"),
                SatinCorner::Capped => tr("Capped"),
            };
            (satin_corner_icon(c, side), name)
        };
        let narrow = theme::narrow(ui);
        ui.spacing_mut().icon_spacing = if narrow { 6. } else { 8. };
        let menu = egui::ComboBox::from_id_salt("satin-corner");
        let menu = if many {
            menu.selected_text(theme::MIXED)
        } else {
            let (icon, name) = choice(now, 14.);
            let text = egui::RichText::new(name);
            menu.selected_text((icon, if narrow { text.size(11.) } else { text }))
        };
        // (As wide as the Stitch menu and the sliders, not the panel.)
        let tip = tr("How the satin turns a sharp corner. Auto: the stitches fan round it. Hand sewn: one column runs on past it and the next starts against it. Mitred: the columns meet on a diagonal. Capped: a cap covers the corner.");
        let shown = stitch_menu(ui, lid, menu, tip, |ui| {
            ui.spacing_mut().icon_spacing = 8.;
            ui.spacing_mut().interact_size.y = 26.;
            for c in SatinCorner::ALL {
                if ui.selectable_label(!many && c == now, choice(c, 16.)).clicked() {
                    pr.satin_corner = (c != SatinCorner::Auto).then_some(c);
                    mixed.set(Setting::CornerStyle, true);
                    ui.close();
                }
            }
        });
        if show_menu {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
        }
    });
}

fn satin_stitch_controls(fm: &mut Form, pr: &mut Params, mixed: &Mixed, satin: &mut SatinControls) {
    fm.row(tr("Curves"), |ui, _| {
        let mut short = pr.short_stitches_on();
        let many = mixed.has(Setting::ShortStitches);
        if theme::check_of(ui, &mut short, tr("Short stitches"), many)
            .on_hover_text(tr(
                "Shortens every other stitch on the inside of tight curves",
            ))
            .changed()
        {
            mixed.set(Setting::ShortStitches, true);
            pr.short_stitches = Some(short);
        }
    });

    // (Not "Zigzag", as it's of the stitches on top, and
    // that's an underlay.)
    fm.row(tr("Stitches"), |ui, _| {
        let mut even = pr.satin_even();
        if theme::check_of(ui, &mut even, tr("Even"), mixed.has(Setting::Even))
            .on_hover_text(tr("Each step along the column is shared between the stitch over and the stitch back, so both slant the same. Off: one stitch goes straight across and the next takes the whole step."))
            .changed()
        {
            mixed.set(Setting::Even, true);
            pr.even = (even != defaults::SATIN_EVEN).then_some(even);
        }
    });

    fm.row(tr("Lean"), |ui, lid| {
        let mut v = pr.satin_lean();
        let many = mixed.has(Setting::Lean);
        let (r, typed) = theme::number_of(ui, &mut v, many, "°", |d| {
            d.range(-zigzag::params::MAX_LEAN..=zigzag::params::MAX_LEAN)
                .speed(0.5)
                .fixed_decimals(0)
        });
        mixed.set(Setting::Lean, typed);
        let r = r.labelled_by(lid).on_hover_text(tr("How far the stitches lean from square across the column. A few degrees stops them sinking between a knit's rows; more shows a slant, like a leaf's veins."));
        if r.changed() || (many && typed) {
            pr.lean = (v != 0.0).then_some(v);
        }
    });

    fm.row(tr("Auto split"), |ui, lid| {
        // Align the unlabeled checkbox with Short stitches and Even.
        ui.spacing_mut().icon_spacing = ui.spacing().interact_size.y - ui.spacing().icon_width;
        if !theme::narrow(ui) {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.spacing_mut().button_padding.x = 6.;
        }
        let mut on = pr.satin_split().is_some();
        let many = mixed.has(Setting::Split);
        if theme::check_of(ui, &mut on, "", many)
            .labelled_by(lid)
            .on_hover_text(tr(
                "Split stitches longer than this so wide columns don't snag",
            ))
            .changed()
        {
            mixed.set(Setting::Split, true);
            pr.split = Some(if on { defaults::SATIN_SPLIT } else { 0.0 });
        }
        // (Mixed, there's a length to set for them all,
        // whichever of them split.)
        let split = pr.satin_split().or(many.then_some(defaults::SATIN_SPLIT));
        if let Some(mut v) = split {
            let (r, typed) = theme::length_of(ui, &mut v, many, 3.0..=12.0, 0.1);
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Split length"))
            });
            mixed.set(Setting::Split, typed);
            if r.changed() || (many && typed) {
                pr.split = Some(v);
            }
        }
        if pr.satin_split().is_some() || mixed.has(Setting::Split) || mixed.has(Setting::SplitRandom) {
            let label = tr("Vary split");
            let tip = tr("Vary where long stitches are split");
            let many = mixed.has(Setting::SplitRandom);
            let shown = pr.satin_split_random_pct();
            let mut v = shown;
            // Reserve the width of 100% so dragging never moves the track.
            let narrow = theme::narrow(ui);
            let font = ui.style().drag_value_text_style.resolve(ui.style());
            let digits = ui.painter().layout_no_wrap("100%".into(), font, Color32::WHITE);
            let room = ui.available_width() - digits.size().x.ceil();
            let track_w = room - 2. * ui.spacing().button_padding.x - ui.spacing().item_spacing.x;
            let track = !theme::compact(ui.ctx()) && !narrow && track_w >= 32.;
            let (slid, back) = if track {
                ui.spacing_mut().slider_width = track_w.min(68.);
                let (r, reset) = theme::slider_home(ui, &mut v, many, 0.0..=100.0, 1., 0.);
                let moved = theme::slid(&r);
                r.accessible_name(label).on_hover_text(tip);
                (moved, reset)
            } else {
                // Leave a clear gap between the two underlined values.
                if narrow {
                    ui.add_space(room.clamp(0., 6.));
                }
                (false, false)
            };
            if !slid {
                v = shown;
            }
            let (field, typed) = theme::number_of(ui, &mut v, many, "%", |d| {
                d.range(0.0..=100.0).speed(1.).fixed_decimals(0)
            });
            let changed = field.changed() || typed || slid;
            let name = if track { format!("{label} (%)") } else { label.to_owned() };
            field.accessible_name(name).on_hover_text(tip);
            mixed.set(Setting::SplitRandom, changed || back);
            if back {
                pr.split_random = mixed.unset(0.);
            } else if changed && (many || v != shown) {
                pr.split_random = Some(v);
            }
        }
    });
    if satin.on_line {
        satin_corner_row(fm, pr, mixed, satin.show_corners);
    }
    // Edge texture applies even when no stitches are split.
    // Keep the last slider under the pointer when it reaches zero.
    let held = fm.ui.make_persistent_id("satin-edge-held");
    let editing = fm.ui.data_mut(|d| d.remove_temp::<bool>(held)).unwrap_or(false);
    let mut random = editing || pr.satin_edges() != [0.; 2];
    fm.row(tr("Edge"), |ui, _| {
        if theme::segmented_of(ui, "satin-edge", &mut random,
            &[(false, tr("Straight")), (true, tr("Random"))], satin.mixed_edges)
        {
            satin.chosen_edge = Some(random);
        }
    });
    if !random || satin.mixed_edges || satin.chosen_edge.is_some() {
        return;
    }
    let tip = tr("Random variation as a percentage of satin width, up to 2 mm.");
    for (setting, label, value) in [
        (Setting::EdgeA, tr("Vary edge A"), &mut pr.edge_a),
        (Setting::EdgeB, tr("Vary edge B"), &mut pr.edge_b),
    ] {
        fm.fit_narrow_label(label);
        if set_row(fm, mixed, setting, label, value, 0., 0.0..=40., "%", 1., tip) {
            satin.preview = Some(setting);
        }
    }
    if pr.satin_edges() == [0.; 2] && fm.ui.ctx().egui_is_using_pointer() {
        fm.ui.data_mut(|d| d.insert_temp(held, true));
    }
}
