//! Panels, Illustrator-style. Each panel lives in the left dock, the right
//! dock, or floats over the canvas; drag a panel by its header to move it
//! (between panels, to the other dock, or out onto the canvas). A dock can
//! collapse to a strip of icons (» at its top): click an icon and the panel
//! flies out beside the strip. Panels can also be collapsed, hidden, and
//! shown again from the Window menu. The layout is remembered.

use crate::app::{Mixed, RenameOf, Setting, Studio, Tool};
use zigzag::stitch::motif::WarningAt;
pub(crate) use zigzag::editor::sequence::{BlockPin, SeqRun};
use crate::commands::Flag;
use crate::icons::{self, Icon};
use crate::theme::{self, Advanced, Form, ShowValue as _, caption, form_for, icon_button, pal_ui, value_row};
use crate::widgets::*;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use zigzag::checks::Level;
use zigzag::design;
use zigzag::params::{FABRICS, Join, Kind, Params, defaults, fill_underlay, underlay};
use zigzag::i18n::{tr, trc};
use zigzag::svg::Geometry;
use zigzag::{tr, trn};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelId {
    Objects,
    Stitch,
    Transform,
    Lettering,
    Threads,
    Document,
    /// The in-app agent (Claude Code or Codex): its conversation and prompt.
    Agent,
    /// The Layers list as it's sewn: color blocks in the sewing order and
    /// the objects each sews (Tajima's Sequence View, Wilcom's
    /// Color-Object List). A tab beside Layers until it's dragged away.
    Sequence,
}

/// How many panels there are.
pub const N: usize = 8;

pub use zigzag::editor::sequence::PlannedAfter;

/// What the thread does between two objects, for showing on the canvas
/// (design units): cut (where), or sewn on (the way it goes).
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Cut(zigzag::geom::P),
    Way(Vec<zigzag::geom::P>),
}

/// A color block's bar in the Sequence panel.
#[derive(Clone, Copy)]
struct Bar {
    /// The machine's color blocks it sews, counted from 1: the first and
    /// the last (the same, but for an object that sews several threads).
    /// None: nothing in it sews.
    at: Option<(usize, usize)>,
    /// Its thread (the first, of several).
    color: Option<[u8; 3]>,
    /// The machine stops before it: the same thread as the block before.
    stop: bool,
    /// Hidden, all of it: named for its thread still, struck through.
    hid: bool,
    /// Where a layer dropped above it and below it goes: before which
    /// object (its first, and the first of the bar after it).
    first: usize,
    after: usize,
}

enum ObjRow {
    Group {
        id: String,
        depth: usize,
        members: Vec<usize>,
        /// The ones listed under this row. All of them, unless other
        /// objects come between the group's in the order listed: then the
        /// group has a row for each run of its own, and this is that run.
        part: Vec<usize>,
        /// Its layers are listed under it.
        open: bool,
        /// The group it's in (none: it's at the top).
        within: Option<String>,
        /// In the Sequence panel, a color block's bar rather than a
        /// group's row: its number in the sewing order, its thread (none
        /// while nothing in it sews), and where a layer dropped above it
        /// and below it goes: before which object (its first, and the
        /// first of the block after it; as many as there are objects:
        /// last of all).
        block: Option<Bar>,
    },
    Item {
        i: usize,
        depth: usize,
        /// The group it's in (none: it's at the top).
        within: Option<String>,
        /// In the Sequence panel, where a layer dropped on the row's top
        /// half and on its bottom half goes: before which object (this
        /// one, and the one listed after it). The rows are in the order
        /// sewn, which among layers of one thread needn't be the
        /// document's.
        drop: Option<(usize, usize)>,
    },
    /// A letter of a text whose row is open, listed under it in the order
    /// sewn: not an object (it can't be selected or moved), a place to
    /// see and say what the thread does on leaving it for the next.
    Letter {
        /// The text.
        i: usize,
        depth: usize,
        visit: LetterVisit,
    },
}

/// One stretch of a text's sewing that's in one letter: which glyph (its
/// place in the text), what to call it, and how the thread leaves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LetterVisit {
    pub glyph: usize,
    pub label: String,
    pub after: LetterAfter,
}

/// How the plan has the thread leave a letter for the next one sewn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LetterAfter {
    Cut,
    Sewn,
    Jump,
    /// The last of the text sewn: what follows is the text's to say.
    End,
}

pub const ALL: [PanelId; N] = [
    PanelId::Objects,
    PanelId::Stitch,
    PanelId::Transform,
    PanelId::Lettering,
    PanelId::Threads,
    PanelId::Document,
    PanelId::Agent,
    PanelId::Sequence,
];

/// Where a panel lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Left,
    Right,
    Float,
}

impl Place {
    fn key(self) -> &'static str {
        match self {
            Place::Left => "left",
            Place::Right => "right",
            Place::Float => "float",
        }
    }
    fn side(self) -> usize {
        match self {
            Place::Left => 0,
            _ => 1,
        }
    }
}

/// Width of a dock collapsed to icons, and of floating and flyout panels.
pub const ICON_STRIP_W: f32 = 40.0;

/// Padding round the issues list's title and each of its issues.
pub const ISSUE_PAD: egui::Margin = egui::Margin {
    left: 14,
    right: 14,
    top: 10,
    bottom: 10,
};

/// A line across the whole width (between a list's items).
pub fn divider(ui: &mut egui::Ui) {
    let p = pal_ui(ui);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, p.separator));
}
pub const FLOAT_W: f32 = 300.0;

/// The name of a layer or a group being typed, as a field in `field`
/// (where its name was). Just opened (`fresh`): it's given the keyboard,
/// the whole name selected, so typing replaces it. When it's done with,
/// whether the name typed is kept: Enter, or a click somewhere else, keeps
/// it; Escape leaves the old one.
fn name_field(ui: &mut egui::Ui, field: Rect, text: &mut String, fresh: &mut bool) -> Option<bool> {
    let out = ui
        .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            egui::TextEdit::singleline(text)
                .font(egui::FontId::proportional(13.0))
                .desired_width(field.width())
                .margin(egui::Margin::symmetric(4, 2))
                .show(ui)
        })
        .inner;
    out.response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Layer name")));
    if *fresh {
        *fresh = false;
        out.response.request_focus();
        let mut state = out.state;
        let end = egui::text::CCursor::new(text.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
        state.store(ui.ctx(), out.response.id);
        None
    } else if out.response.lost_focus() {
        Some(!ui.input(|i| i.key_pressed(egui::Key::Escape)))
    } else {
        None
    }
}

/// A shape put around a design, first in its Stitch panel: how far it
/// reaches past the design (`around`, design units, one for each object),
/// and for one linked to it (`gaps`, likewise) whether the design is cut
/// out of it and with how much room. What's moved goes in `distance` and
/// `gap_to`, in mm: shown until it's let go. An `applique` made by Add
/// Appliqué Around has the appliqué's rows: always filled. A
/// `background`'s (its edge margin, design units) are its Edge margin and
/// Gap, chosen in `margin_to` (mm) and `gap_to`.
#[allow(clippy::too_many_arguments)]
fn around_rows(
    fm: &mut Form,
    applique: bool,
    around: &[f64],
    gaps: &[Option<f64>],
    drawn: Option<&str>,
    background: Option<f64>,
    distance: &mut Option<f64>,
    gap_to: &mut Option<Option<f64>>,
    margin_to: &mut Option<f64>,
) {
    use zigzag::editor::tools::around::{GAP_MM, GAP_SLIDER_MM, RANGE_MM, SHAPE_MM, SHAPE_RANGE_MM, USUAL_MM};
    let Some(&first) = around.first() else {
        return;
    };
    if !fm.basic() {
        return;
    }
    let mm_of = |units: f64| (units * 10.0).round() / 100.0;
    // (A slider's steps can come out a hair off what it was given, 0.3 as
    // 0.30000000000000004: that's no change, or the shape would be redrawn
    // on every frame.)
    let moved = |to: Option<f64>, was: f64| to.is_some_and(|to| ((to * 100.0).round() / 100.0 - was).abs() > 1e-9);
    let (usual, range, tip) = if applique {
        (USUAL_MM, RANGE_MM, tr("How far the fabric reaches past the design"))
    } else {
        (SHAPE_MM, SHAPE_RANGE_MM, tr("How far it reaches past the objects it's around"))
    };
    // (A heading and a line under them: these are the shape's, not its
    // stitches'.)
    fm.wide(|ui| {
        // (A drawn one names what it goes around: it has no Distance to
        // show it's linked.)
        let title = match drawn {
            _ if background.is_some() => tr("Background").to_string(),
            _ if applique => tr("Appliqué Around").to_string(),
            Some(names) if !names.is_empty() => tr!("Shape Around: {objects}", objects = names),
            _ => tr("Shape Around").to_string(),
        };
        ui.label(egui::RichText::new(title).strong());
    });
    // (Cut out, it reaches 0.1 mm past its widest gap at least.)
    let widest = if applique { None } else { gaps.iter().flatten().copied().reduce(f64::max) };
    let range = match widest {
        Some(g) => range.start().max(mm_of(g + zigzag::document::AROUND_BAND))..=*range.end(),
        None => range,
    };
    // (A Background: the hoop, this far in from its edge.)
    if let Some(margin) = background {
        let mut mm = Some(mm_of(margin));
        let (r, set) = theme::value_row_of(
            fm,
            tr("Edge margin"),
            &mut mm,
            zigzag::document::BACKGROUND_MARGIN / 10.0,
            0.0..=20.0,
            " mm",
            0.1,
            tr("How far in from the hoop's edge it stops"),
            false,
        );
        // (Double-clicked back to its default: no value.)
        if set || (r.changed() && (mm.is_none() || moved(mm, mm_of(margin)))) {
            *margin_to = Some(mm.unwrap_or(zigzag::document::BACKGROUND_MARGIN / 10.0));
        }
    }
    // (A drawn shape used as one has its own edge: no distance.)
    if drawn.is_none() && background.is_none() {
        let mut mm = Some(mm_of(first));
        let many = around.iter().any(|d| (d - first).abs() > 1e-6);
        let (r, set) = theme::spread_row_of(fm, tr("Distance"), &mut mm, usual, range, " mm", 0.1, tip, many);
        // (Double-clicked back to its default: no value, written as that.)
        if set || (r.changed() && (many || mm.is_none() || moved(mm, mm_of(first)))) {
            *distance = Some(mm.unwrap_or(usual));
        }
    }
    // (An appliqué's fabric goes under the whole design: always filled.)
    let gap = match gaps.first() {
        Some(&gap) if !applique => gap,
        _ => return fm.divider(),
    };
    let mixed_inside = gaps.iter().any(|g| g.is_some() != gap.is_some());
    // (A drawn one is always cut out: filled, it would go around nothing,
    // its own outline the same as ever. Only one filled already can be
    // set back.)
    let inside = (drawn.is_none() && background.is_none()) || gap.is_none() || mixed_inside;
    inside.then(|| fm.row(tr("Inside"), |ui, _| {
        let mut cut = gap.is_some();
        if theme::segmented_tips_of(
            ui,
            "around-inside",
            &mut cut,
            &[(true, tr("Cut out")), (false, tr("Filled"))],
            &[
                tr("The objects it's around are cut out of it, with a gap round them"),
                tr("It's filled under the objects it's around too"),
            ],
            mixed_inside,
        ) {
            *gap_to = Some(cut.then_some(GAP_MM));
        }
    }));
    if let (Some(g), false) = (gap, mixed_inside) {
        let mut mm = Some(mm_of(g));
        let many = gaps.iter().any(|x| x.is_some_and(|x| (x - g).abs() > 1e-6));
        // (Even steps from none at all: a gap of 0 cuts along them. No
        // default marked on it, which would catch the handle near 0.)
        let (r, set) = theme::value_row_of(
            fm,
            tr("Gap"),
            &mut mm,
            f64::NAN,
            GAP_SLIDER_MM,
            " mm",
            0.1,
            tr("Room left round the objects it's around"),
            many,
        );
        if set || (r.changed() && (many || moved(mm, mm_of(g)))) {
            *gap_to = Some(Some(mm.unwrap_or(GAP_MM)));
        }
    }
    fm.divider();
}

/// A layer's name in its row, inside `rect`: a name too long for it ends
/// in "…" rather than being cut off mid-letter. Whether it was.
fn row_name(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) -> bool {
    row_name_as(painter, rect, name, color, false)
}

/// A row's name, struck through for what's hidden (a block of the
/// Sequence that isn't sewn).
fn row_name_as(
    painter: &egui::Painter,
    rect: Rect,
    name: &str,
    color: Color32,
    struck: bool,
) -> bool {
    if rect.width() <= 0.0 {
        return true;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_string(),
        egui::FontId::proportional(13.0),
        color,
    );
    if struck {
        for s in &mut job.sections {
            s.format.strikethrough = Stroke::new(1.0, color);
        }
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    let at = Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0);
    let cut = galley.elided;
    painter.galley(at, galley, color);
    cut
}

/// Whether this is a touch screen, where nothing is hovered to find a
/// dock's edge by: an iPad or Android device, or any screen touched since
/// ZigZag started.
pub fn touch_screen(ctx: &egui::Context) -> bool {
    use egui::os::OperatingSystem;
    let id = egui::Id::unique("touch-screen");
    if ctx.input(|i| i.any_touches()) {
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
    matches!(ctx.os(), OperatingSystem::IOS | OperatingSystem::Android)
        || ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
}

/// How far either side of a dock's edge it can be taken hold of to resize
/// the dock: a finger needs more than egui's few points for a mouse. (On
/// the dock's side, that is: out over the canvas, the canvas is on top.)
pub fn grab_radius(ctx: &egui::Context, default: f32) -> f32 {
    if touch_screen(ctx) {
        default.max(12.0)
    } else {
        default
    }
}

/// The grabber on a dock's resizable edge (at `x`, along `ys`) on a touch
/// screen: a short pill that shows where to drag, brighter while it's
/// dragged. (With a mouse, the edge lights up when hovered instead.) Only
/// shown; the panel's own handle (`handle`) does the resizing.
pub fn paint_grabber(ui: &egui::Ui, x: f32, ys: egui::Rangef, handle: egui::Id) {
    if !touch_screen(ui.ctx()) {
        return;
    }
    let p = pal_ui(ui);
    let (hot, held) = ui
        .ctx()
        .read_response(handle)
        .map_or((false, false), |r| (r.hovered(), r.dragged()));
    let color = if held {
        p.accent
    } else if hot {
        p.secondary
    } else {
        p.tertiary.gamma_multiply(0.8)
    };
    let size = Vec2::new(if hot || held { 5.0 } else { 4.0 }, 36.0);
    let pill = Rect::from_center_size(Pos2::new(x, ys.center()), size);
    // Over the docks and the canvas both, not clipped to either.
    let painter = ui.painter().with_clip_rect(ui.ctx().content_rect());
    painter.rect_filled(pill.expand(1.0), 3.5, p.dock);
    painter.rect_filled(pill, size.x / 2.0, color);
}

/// The room a row's command place takes (Show Trims and Stops), and so how
/// much wider a panel is made for them.
pub const COMMANDS_W: f32 = 20.0;

/// A floating (or flyout) panel's width: the Agent's conversation is wider.
pub fn float_w(p: PanelId) -> f32 {
    match p {
        PanelId::Agent => 330.0,
        // Room for X and Y (W and H) with the reference point (the lock)
        // beside them, on one line.
        PanelId::Transform => FLOAT_W + 40.0,
        _ => FLOAT_W,
    }
}

/// How near the window's side (points; on the left, past the tool strip)
/// a dragged panel opens an empty dock there to drop into.
const DOCK_EDGE: f32 = 32.0;

/// An on/off item in a panel's menu: its words where the other items'
/// are, a box at the far right with a tick when it's on, and the whole
/// row to click.
pub(crate) fn menu_toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    // (A menu's items fill its width; this one asks for room at the right
    // for the box, beyond its words.)
    let words = egui::WidgetText::from(label)
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button)
        .size()
        .x;
    let pad = ui.spacing().button_padding.x;
    let size = ui.spacing().icon_width;
    let resp = ui.add(egui::Button::new(label).min_size(Vec2::new(words + 2.0 * pad + 3.0 * size, 0.0)));
    if resp.clicked() {
        *on = !*on;
    }
    let r = Rect::from_center_size(
        egui::pos2(
            resp.rect.right() - pad - size / 2.0,
            resp.rect.center().y,
        ),
        Vec2::splat(size),
    );
    let v = ui.visuals().widgets.inactive;
    ui.painter()
        .rect(r, v.corner_radius, v.bg_fill, v.bg_stroke, egui::StrokeKind::Inside);
    if *on {
        icons::paint(ui.painter(), r.shrink(2.0), Icon::Check, ui.visuals().strong_text_color());
    }
    let state = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, state, label));
    resp
}

/// Panel interaction that isn't saved: the open flyout, a panel being
/// dragged, and where things were drawn this frame (for dropping).
#[derive(Default)]
pub struct DockUi {
    pub flyout: Option<PanelId>,
    /// Window › Reset Panels was chosen: the docks go back to the widths
    /// they start at when next drawn.
    pub reset_widths: bool,
    /// What ZigZag does after each object of its own accord, and the
    /// plan that's of: see `Studio::planned_after`.
    planned_after: Option<(u64, std::rc::Rc<PlannedAfter>)>,
    /// What the Stitch panel's Row Shape menu shows.
    laid_rows: LaidRows,
    /// A panel's menu held open for a screenshot (capture mode's
    /// `ZIGZAG_CAPTURE_SHOW=agent-menu`).
    pub peek_menu: Option<PanelId>,
    /// The first row's After menu held open for a screenshot (capture
    /// mode's `ZIGZAG_CAPTURE_SHOW=row-command`).
    pub peek_command: bool,
    /// Every text's letters listed, for a screenshot (capture mode's
    /// `ZIGZAG_CAPTURE_SHOW=letters`).
    pub peek_letters: bool,
    /// A row's command place is pointed at (or its bar is open): what
    /// the thread does there, to light up on the canvas this frame.
    pub link_shown: Vec<Link>,
    /// The issue pointed at in the Issues list this frame, to ring on the
    /// canvas.
    pub issue_hovered: Option<zigzag::checks::Issue>,
    /// While a variation slider is in use, show its side of the satin.
    pub(crate) satin_edge: Option<Setting>,
    /// Last amounts before choosing Straight, by document and shape.
    pub(crate) satin_amounts: std::collections::HashMap<(u32, usize), [Option<f64>; 2]>,
    /// The issue last clicked there, shown until something changes.
    pub issue_shown: Option<crate::issue_spot::Shown>,
    /// The places of the issue last pointed at or clicked, for the plan
    /// they were found in.
    pub issue_found: Option<crate::issue_spot::Found>,
    /// How many places each listed issue has, for a plan and that many
    /// issues: the steps of going through them.
    pub issue_steps: Option<(u64, usize, Vec<usize>)>,
    /// The issues hidden in this design listed too, under the rest (the
    /// Issues menu's Show Ignored).
    pub show_hidden: bool,
    /// Fixes tried on an issue that changed nothing: not offered again.
    /// Those being counted off the window's thread, for a plan and that
    /// many issues.
    pub issue_steps_job: Option<(u64, usize, std::sync::mpsc::Receiver<Vec<usize>>)>,
    /// Each issue's fixes (`Studio::issue_fixes`), for the plan, design,
    /// issue list, fixes tried and tab they were worked out for.
    #[allow(clippy::type_complexity)]
    pub fix_cache: std::cell::RefCell<(
        (u64, u64, usize, usize, u32),
        std::collections::HashMap<(Option<usize>, String), Vec<(zigzag::checks::Fix, String)>>,
    )>,
    /// A limit in Settings › Checks changed and not yet written or
    /// checked against (`Studio::settle_limits`).
    pub limits_unsettled: bool,
    /// The issue to go on to once a fix just made is planned.
    pub show_next: Option<crate::issue_spot::ShowNext>,
    pub fix_tried: Vec<crate::issue_spot::Tried>,
    /// What Fix All came to, said over the list till the design changes:
    /// its tab, its revision then, and the words.
    pub fix_said: Option<(u32, u64, String)>,
    /// Auto-Fix All being worked out off the window's thread.
    pub auto_fixing: Option<crate::issue_spot::AutoFixing>,
    drag: Option<PanelDrag>,
    /// Panels drawn this frame: (where, which, whole panel rect).
    drawn: Vec<(Place, PanelId, Rect)>,
    /// Where each panel was drawn last frame, kept while a lesson is
    /// open (the teacher looks for a panel's controls inside it).
    taught: Vec<(PanelId, Rect)>,
    taught_columns: [Option<Rect>; 2],
    /// The dock columns this frame (left, right).
    columns: [Option<Rect>; 2],
    /// A dock offered to the panel being dragged (left, right): from when
    /// the pointer comes to that edge of the window, while it stays in the
    /// dock. An empty dock opens then; a floating panel docks only then.
    offered: [bool; 2],
    /// Where the panel being drawn lives.
    pub(crate) current: Option<Place>,
    /// The height set for the docked panel being drawn, when it's the
    /// Layers list (which takes it as its list's height; other panels
    /// scroll in theirs, by `body_max`).
    pub(crate) set_h: Option<f32>,
    /// The docked panel being drawn is held at its height (`body_max`)
    /// whatever is in it: the Stitch panel.
    body_fixed: bool,
    /// How tall the docked Stitch panel's body is with all of a fill's
    /// settings in it, as last laid out (none yet: `STITCH_H`): with its
    /// advanced ones put away, and with them showing.
    stitch_fill_h: [Option<f32>; 2],
    /// The layout those are for (Compact, narrow), and what they were in
    /// the others: a fill's settings are laid out again in each.
    stitch_fill_key: (bool, bool),
    stitch_fill_kept: std::collections::HashMap<(bool, bool), [Option<f32>; 2]>,
    /// More (or Less: it's open) for the foot of the scrolling panel
    /// being drawn, and which panels had one there last frame.
    foot_more: Option<(&'static str, bool)>,
    had_foot: [bool; N],
    /// What the Layers panel's body has besides its list (its buttons, its
    /// padding), as last drawn.
    layers_overhead: [f32; 2],
    /// How tall all the Layers list's rows are together.
    layers_rows_h: [f32; 2],
    /// How tall each panel's body would be with nothing holding it in
    /// (by lead), as last drawn: the most its edge is dragged to.
    natural: [f32; N],
    /// A panel's bottom edge being dragged: whose, and its body's height
    /// when the drag began.
    height_drag: Option<(PanelId, f32, Option<f32>)>,
    /// The Layers rows' pictures of their objects.
    pub(crate) thumbs: crate::thumbs::Thumbs,
    /// Height of each dock column (for sizing the Layers list).
    pub(crate) column_h: [f32; 2],
    /// The panel being drawn sits in a rounded window (floating, flyout).
    pub(crate) in_window: bool,
    /// In a window: how tall the panel's body may be, scrolling under its
    /// header (which stays put) past that.
    pub(crate) body_max: Option<f32>,
    /// The most height a floating panel or flyout being shown has room
    /// for (the Agent's keeps to it, whatever height it was given).
    pub(crate) window_max: Option<f32>,
    /// The tab group being drawn: its lead and the tabs showing.
    tabs: Option<(PanelId, Vec<PanelId>)>,
    /// The Agent panel's whole height when it's pinned to the bottom of
    /// the dock being drawn.
    pub(crate) pinned_h: Option<f32>,
    /// Layers being dragged to another place in the sewing order: the
    /// objects (by uid), and what the copy at the pointer says.
    pub(crate) layer_drag: Option<(Vec<usize>, String, Option<String>)>,
    pub(crate) image_drag: Option<String>,
    /// The Sequence panel's color blocks that are closed (each known by
    /// the uid of the first object it sews).
    pub(crate) closed_blocks: std::collections::HashSet<String>,
    /// The shapes linked to a design they were put around (by element
    /// id), for the revision of the document they were read from.
    pub(crate) linked: Option<(u64, std::sync::Arc<std::collections::HashSet<String>>)>,
    /// A layer's row the teacher is looking for (its object's uid, in the
    /// Sequence's list or in Layers', and when it was asked for): the list
    /// is scrolled to it, and a group or a color block it's under that's
    /// closed is opened, as a person would to find it.
    pub(crate) layers_reveal: Option<(usize, bool, f64)>,
    /// Where each object's own row is in the lists as last drawn (its
    /// uid, in the Sequence's list or in Layers'), of the rows in sight,
    /// with a spot on its name; and the frame each list was drawn in.
    /// For the teacher: a group's row may go by the name of an object
    /// under it, and a row's middle may be its Stitch Type button.
    pub(crate) layer_rows: Vec<(usize, bool, Rect, Pos2)>,
    pub(crate) layer_rows_at: [u64; 2],
    /// Texts (uids) whose letters are listed under them.
    pub(crate) open_texts: std::collections::HashSet<usize>,
    /// Each open text's letters as sewn, and the plan that's of (see
    /// `Studio::letter_visits`).
    letters: std::collections::HashMap<usize, (u64, std::rc::Rc<Vec<LetterVisit>>)>,
    /// Its color blocks, as worked out for the frame being drawn.
    seq_runs: Vec<SeqRun>,
    /// The Layers list being drawn or acted on is the Sequence panel's.
    pub(crate) in_sequence: bool,
    /// The layers being dragged are the Sequence panel's rows.
    drag_in_sequence: bool,
}

impl DockUi {
    /// Where the row of the object `uid` is in the Sequence's list (or in
    /// Layers'), if the list was drawn this frame or the last with the
    /// row in sight.
    pub(crate) fn layer_row(&self, uid: usize, sequence: bool, frame: u64) -> Option<(Rect, Pos2)> {
        (frame.saturating_sub(self.layer_rows_at[usize::from(sequence)]) <= 1)
            .then(|| self.layer_rows.iter().find(|r| r.0 == uid && r.1 == sequence).map(|r| (r.2, r.3)))
            .flatten()
    }

    /// Where panel `p` was drawn last frame, while a lesson is open.
    pub(crate) fn drawn_rect(&self, p: PanelId) -> Option<Rect> {
        self.taught.iter().find(|x| x.0 == p).map(|x| x.1)
    }

    /// The dock column that `x` is in, as drawn last frame.
    pub(crate) fn column_at(&self, x: f32) -> Option<Rect> {
        self.taught_columns.iter().flatten().copied().find(|c| c.x_range().contains(x))
    }
}

#[derive(Clone, Copy)]
struct PanelDrag {
    id: PanelId,
    /// Pointer offset from the panel header's top-left.
    grab: Vec2,
    /// The whole group moves (dragged by its header), not one tab.
    whole: bool,
}

/// Where a dragged panel would land.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DropAt {
    /// In a dock, before a panel (or at the end).
    Dock(Place, Option<PanelId>),
    /// Into a panel's tab group.
    Tab(PanelId),
    Float,
}

impl PanelId {
    pub fn icon(self) -> Icon {
        match self {
            PanelId::Objects => Icon::Layers,
            PanelId::Stitch => Icon::Stitch,
            PanelId::Transform => Icon::Transform,
            PanelId::Lettering => Icon::Text,
            PanelId::Threads => Icon::Swatches,
            PanelId::Document => Icon::Page,
            PanelId::Agent => Icon::Sparkle,
            PanelId::Sequence => Icon::Layers,
        }
    }

    /// The name a saved layout knows the panel by. (The Layers panel was
    /// called Objects once, and layouts saved then still say so.)
    fn key(self) -> &'static str {
        match self {
            PanelId::Objects => "Objects",
            p => p.title(),
        }
    }

    /// Its name, in English: a saved layout's key too, so translated where
    /// it's shown (`tr(id.title())`).
    pub fn title(self) -> &'static str {
        match self {
            PanelId::Objects => "Layers",
            PanelId::Stitch => "Stitch",
            PanelId::Transform => "Transform",
            PanelId::Lettering => "Lettering",
            PanelId::Threads => "Threads",
            PanelId::Document => "Document",
            PanelId::Agent => "Agent",
            PanelId::Sequence => "Sequence",
        }
    }
    pub(crate) fn index(self) -> usize {
        ALL.iter().position(|&p| p == self).unwrap()
    }
}

#[derive(Clone, PartialEq)]
pub struct DockState {
    pub left: bool,
    pub right: bool,
    pub(crate) hidden: [bool; N],
    collapsed: [bool; N],
    /// The Threads panel shows a palette to click (its menu's Show Palette).
    /// Off by default: the thread picker has the same palettes.
    pub show_palette: bool,
    /// Layers lists what's sewn first at the top (its menu's List in Sewing
    /// Order; View › Sewing Order is the numbers on the canvas),
    /// as the Threads panel does and embroidery software's object lists.
    /// Off by default: what's on top is at the top, as in Illustrator.
    pub layers_sewing_order: bool,
    /// Every Sequence row shows what the thread does after its object
    /// all the time (the panel's menu, or a click on its count of
    /// trims). Off: what the person set, and the rest for the row that's
    /// pointed at or selected.
    pub sequence_commands: bool,
    /// The same for the Layers panel's rows.
    pub layers_commands: bool,
    /// The Stitch panel keeps its stitch types to one row, the rest
    /// behind "…" (its menu's Auto-Adjust); off, they all show, wrapping.
    pub stitch_types_collapse: bool,
    /// The stitch types' order in the Stitch panel, as dragged there (every
    /// type; empty for the usual order). Kept until Window › Reset Panels.
    pub stitch_order: Vec<Kind>,
    /// The floating Agent panel steps out of the way when you click the
    /// canvas or pick another tool (its menu's Auto-Hide); the
    /// Agent button brings it back. On by default.
    pub agent_auto_hide: bool,
    /// The AI features are off (see `ai`): there's no Agent panel, however
    /// it was left. That's kept for when they're on, and this isn't saved.
    pub without_agent: bool,
    /// Where each panel lives.
    pub place: [Place; N],
    /// Panel order within the docks.
    pub order: Vec<PanelId>,
    /// Bottom-left corners of floating panels (so one collapses down to
    /// its header where it was, not up): `IN_THE_CORNER` until moved.
    pub float_at: [Pos2; N],
    /// Each dock (left, right) collapsed to a strip of icons.
    pub iconic: [bool; 2],
    /// Tab groups: the panel each one is a tab of (the group's lead), and
    /// each lead's tab in front.
    pub tab_of: [Option<PanelId>; N],
    pub active: [Option<PanelId>; N],
    /// The contextual task bar under the selection.
    pub task_bar: bool,
    /// How much of its dock the Agent panel takes (it sits at the bottom).
    pub agent_share: f32,
    /// The floating Agent panel's height (its top edge drags it taller).
    pub agent_float_h: f32,
    /// How tall each docked panel's body is (by its group's lead), once
    /// its bottom edge has been dragged; `None`: as tall as what's in it
    /// (a double click on the edge puts that back).
    pub heights: [Option<f32>; N],
    /// The unit lengths are shown in (View › Units).
    pub units: crate::units::Unit,
    /// Where the layout is remembered between launches (`None`: not saved).
    path: Option<std::path::PathBuf>,
}

fn default_place(p: PanelId) -> Place {
    match p {
        // The conversation floats in the canvas's lower left (see
        // `IN_THE_CORNER`). (Tests keep it docked, as the dock tests
        // expect.) Everything else is on the right.
        PanelId::Agent if cfg!(test) => Place::Left,
        PanelId::Agent => Place::Float,
        _ => Place::Right,
    }
}

/// A floating Agent panel's height at first, and the least it's dragged to.
pub const AGENT_FLOAT_H: f32 = 400.0;
/// The least a docked panel's body is dragged to.
const PANEL_MIN_H: f32 = 48.0;
/// The docked Stitch panel's height until a fill's settings have been laid
/// out and measured (`DockUi::stitch_fill_h`): about what they come to.
const STITCH_H: f32 = 444.0;
/// How tall the place for More is, under a panel that scrolls.
const FOOT_H: f32 = theme::MORE_H + theme::space::XS;
/// How much of a docked panel's bottom edge takes hold of its height.
const PANEL_EDGE: f32 = 5.0;
/// A panel dragged to within this of all that's in it takes all of it.
const PANEL_SNAP: f32 = 36.0;
const AGENT_FLOAT_MIN: f32 = 220.0;

/// A floating panel's place until it's moved: its lower-left corner in the
/// canvas's (wherever that is as the window changes size). Where a panel
/// goes when it's floated from its menu, and the Agent's at first. Not
/// finite, so not saved.
const IN_THE_CORNER: Pos2 = Pos2::new(f32::INFINITY, f32::INFINITY);

impl Default for DockState {
    fn default() -> Self {
        // Tests start without the Agent panel, so the others have the
        // whole dock (its own tests open it).
        let mut hidden = [false; N];
        hidden[PanelId::Agent.index()] = cfg!(test);
        // The Sequence panel is a tab beside Layers.
        let mut tab_of = [None; N];
        tab_of[PanelId::Sequence.index()] = Some(PanelId::Objects);
        DockState {
            left: true,
            right: true,
            hidden,
            collapsed: [false; N],
            show_palette: false,
            layers_sewing_order: false,
            sequence_commands: false,
            layers_commands: false,
            stitch_types_collapse: true,
            stitch_order: Vec::new(),
            agent_auto_hide: true,
            without_agent: false,
            units: Default::default(),
            place: ALL.map(default_place),
            order: ALL.to_vec(),
            float_at: [IN_THE_CORNER; N],
            iconic: [false, false],
            tab_of,
            // (The Sequence in front of Layers to begin with: the list
            // embroidery software opens on, the order things are sewn in.
            // A layout that's been saved keeps the tab it had.)
            active: {
                let mut active = [None; N];
                active[PanelId::Objects.index()] = Some(PanelId::Sequence);
                active
            },
            task_bar: true,
            agent_share: 0.55,
            agent_float_h: AGENT_FLOAT_H,
            heights: [None; N],
            path: None,
        }
    }
}

fn layout_file() -> Option<std::path::PathBuf> {
    config_file("panels.json")
}

/// A settings file in ZigZag's folder (Application Support on a Mac,
/// AppData on Windows).
pub(crate) fn config_file(name: &str) -> Option<std::path::PathBuf> {
    Some(config_dir()?.join(name))
}

/// ZigZag's settings folder. The first time it's missing and one it used
/// to have is there (the app used to be called Threadline, and on Windows
/// it was kept under `.config` when started from a shell that sets HOME),
/// that one is moved over, so sessions, panel layouts and palettes come
/// along.
pub(crate) fn config_dir() -> Option<std::path::PathBuf> {
    // (A copy of ZigZag rehearsing a lesson keeps what it keeps in a
    // folder of its own: nothing of the person's is read or written.)
    if let Some(d) = crate::teach::rehearse::config_dir() {
        return Some(d);
    }
    use std::sync::OnceLock;
    static DIR: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let os = if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Other
        };
        let (new, old) = config_dirs(os, |k| std::env::var_os(k))?;
        if !new.exists()
            && let Some(old) = old.iter().find(|d| d.is_dir())
        {
            // Best effort: if the move fails the app simply starts fresh.
            let _ = std::fs::rename(old, &new);
        }
        Some(new)
    })
    .clone()
}

#[derive(Clone, Copy)]
enum Os {
    Mac,
    Windows,
    Other,
}

/// ZigZag's settings folder on `os`, with the environment `env`, and the
/// folders it used to be kept in (most likely first).
///
/// Windows sets no HOME (only shells such as Git Bash do), so the folder
/// there is in AppData: whether the app is started from Explorer or from
/// a shell, it's the same one. XDG_CONFIG_HOME, where it's set, comes
/// first everywhere but on a Mac.
fn config_dirs(
    os: Os,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<(std::path::PathBuf, Vec<std::path::PathBuf>)> {
    use std::path::PathBuf;
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        Os::Mac => {
            let base = var("HOME")?.join("Library/Application Support");
            Some((base.join("ZigZag"), vec![base.join("threadline")]))
        }
        Os::Windows => {
            if let Some(base) = var("XDG_CONFIG_HOME") {
                return Some((base.join("zigzag"), vec![base.join("threadline")]));
            }
            let base = var("APPDATA")
                .or_else(|| Some(var("USERPROFILE")?.join("AppData").join("Roaming")))?;
            let mut old = Vec::new();
            for name in ["zigzag", "threadline"] {
                for home in [var("HOME"), var("USERPROFILE")].into_iter().flatten() {
                    let d = home.join(".config").join(name);
                    if !old.contains(&d) {
                        old.push(d);
                    }
                }
            }
            old.push(base.join("threadline"));
            Some((base.join("ZigZag"), old))
        }
        Os::Other => {
            let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?;
            Some((base.join("zigzag"), vec![base.join("threadline")]))
        }
    }
}

impl DockState {
    /// The panel layout from last time (or the default), saved from now on.
    pub fn load() -> DockState {
        Self::load_from(layout_file())
    }

    fn load_from(path: Option<std::path::PathBuf>) -> DockState {
        let mut d = DockState {
            path: path.clone(),
            ..DockState::default()
        };
        let Some(v) = path
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            return d;
        };
        d.left = v["left"].as_bool().unwrap_or(true);
        d.right = v["right"].as_bool().unwrap_or(true);
        d.show_palette = v["show_palette"].as_bool().unwrap_or(false);
        d.layers_sewing_order = v["layers_sewing_order"].as_bool().unwrap_or(false);
        d.sequence_commands = v["sequence_trims_always"].as_bool().unwrap_or(false);
        d.layers_commands = v["layers_trims_always"].as_bool().unwrap_or(false);
        d.stitch_types_collapse = v["stitch_types_collapse"].as_bool().unwrap_or(true);
        d.stitch_order = v["stitch_order"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|n| n.as_str())
                    .filter_map(|n| ALL_KINDS.iter().copied().find(|k| kind_name(*k) == n))
                    .collect()
            })
            .unwrap_or_default();
        d.agent_auto_hide = v["agent_auto_hide"].as_bool().unwrap_or(true);
        d.units = v["units"]
            .as_str()
            .and_then(crate::units::Unit::named)
            .unwrap_or_default();
        d.task_bar = v["task_bar"].as_bool().unwrap_or(true);
        d.agent_share = v["agent_share"].as_f64().unwrap_or(0.55).clamp(0.15, 0.95) as f32;
        d.agent_float_h = v["agent_float_h"]
            .as_f64()
            .map_or(AGENT_FLOAT_H, |h| (h as f32).clamp(AGENT_FLOAT_MIN, 4000.0));
        for (k, id) in ALL.iter().enumerate() {
            let e = &v["panels"][id.key()];
            d.hidden[k] = e["hidden"].as_bool().unwrap_or(false);
            d.collapsed[k] = e["collapsed"].as_bool().unwrap_or(false);
            d.heights[k] = e["height"]
                .as_f64()
                .map(|h| (h as f32).clamp(PANEL_MIN_H, 4000.0));
            d.place[k] = match e["place"].as_str() {
                Some("left") => Place::Left,
                Some("right") => Place::Right,
                Some("float") => Place::Float,
                _ => default_place(*id),
            };
            // (Saved by its bottom; an older file's "y", its top, is left
            // for the corner.)
            if let (Some(x), Some(y)) = (e["x"].as_f64(), e["bottom"].as_f64()) {
                d.float_at[k] = Pos2::new(x as f32, y as f32);
            }
        }
        let mut order: Vec<PanelId> = v["order"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| ALL.iter().copied().find(|p| Some(p.key()) == t.as_str()))
            .collect();
        for p in ALL {
            if !order.contains(&p) {
                order.push(p);
            }
        }
        d.order = order;
        // A layout saved before the Agent panel: the Layers list moves to
        // the top of the right dock, and the Agent has the left to itself.
        if v["panels"].get("Agent").is_none() {
            d.place[PanelId::Objects.index()] = Place::Right;
            d.place[PanelId::Agent.index()] = Place::Left;
            d.order.retain(|&p| p != PanelId::Objects);
            d.order.insert(0, PanelId::Objects);
            d.left = true;
        }
        d.iconic = [
            v["iconic"]["left"].as_bool().unwrap_or(false),
            v["iconic"]["right"].as_bool().unwrap_or(false),
        ];
        let by_title = |t: Option<&str>| ALL.iter().copied().find(|p| Some(p.key()) == t);
        for (k, id) in ALL.iter().enumerate() {
            let e = &v["panels"][id.key()];
            d.tab_of[k] = by_title(e["tab_of"].as_str()).filter(|l| l != id);
            d.active[k] = by_title(e["active"].as_str());
        }
        // A layout saved before the Sequence panel: it's a tab of Layers.
        if v["panels"].get("Sequence").is_none() {
            let (seq, layers) = (PanelId::Sequence.index(), PanelId::Objects);
            let lead = d.lead_of(layers);
            d.tab_of[seq] = Some(lead);
            // (Where its lead is, as a tab is: in its dock, or its window.)
            d.place[seq] = d.place[lead.index()];
            d.float_at[seq] = d.float_at[lead.index()];
            d.hidden[seq] = d.hidden[layers.index()];
        }
        // A lead can't itself be a tab of another: flatten.
        for k in 0..ALL.len() {
            if let Some(l) = d.tab_of[k]
                && d.tab_of[l.index()].is_some()
            {
                d.tab_of[k] = None;
            }
        }
        for k in 0..ALL.len() {
            if let Some(l) = d.tab_of[k] {
                d.place[k] = d.place[l.index()];
            }
        }
        d
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        self.write(path);
    }

    /// The layout written to `path` (its own file, or a copy for a
    /// lesson's rehearsal).
    pub(crate) fn write(&self, path: &std::path::Path) {
        let panels: serde_json::Map<String, serde_json::Value> = ALL
            .iter()
            .enumerate()
            .map(|(k, id)| {
                (
                    id.key().to_string(),
                    serde_json::json!({
                        "hidden": self.hidden[k],
                        "collapsed": self.collapsed[k],
                        "height": self.heights[k],
                        "place": self.place[k].key(),
                        "x": self.float_at[k].x,
                        "bottom": self.float_at[k].y,
                        "tab_of": self.tab_of[k].map(|l| l.key()),
                        "active": self.active[k].map(|a| a.key()),
                    }),
                )
            })
            .collect();
        let v = serde_json::json!({
            "left": self.left,
            "right": self.right,
            "show_palette": self.show_palette,
            "layers_sewing_order": self.layers_sewing_order,
            "sequence_trims_always": self.sequence_commands,
            "layers_trims_always": self.layers_commands,
            "stitch_types_collapse": self.stitch_types_collapse,
            "stitch_order": self.stitch_order.iter().map(|k| kind_name(*k)).collect::<Vec<_>>(),
            "agent_auto_hide": self.agent_auto_hide,
            "units": self.units.suffix(),
            "task_bar": self.task_bar,
            "agent_share": self.agent_share,
            "agent_float_h": self.agent_float_h,
            "panels": panels,
            "order": self.order.iter().map(|p| p.key()).collect::<Vec<_>>(),
            "iconic": { "left": self.iconic[0], "right": self.iconic[1] },
        });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = zigzag::safe_write::write(path, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes());
    }
}

impl DockState {
    pub fn visible(&self, p: PanelId) -> bool {
        !self.hidden[p.index()] && !self.lacks(p)
    }
    /// Whether there's no panel `p` to show at all.
    fn lacks(&self, p: PanelId) -> bool {
        p == PanelId::Agent && self.without_agent
    }
    pub fn toggle(&mut self, p: PanelId) {
        if self.lacks(p) {
            return;
        }
        let i = p.index();
        if self.hidden[i] {
            self.reveal(p);
        } else {
            self.hidden[i] = true;
        }
    }

    pub fn place_of(&self, p: PanelId) -> Place {
        self.place[p.index()]
    }

    /// Move panel `p` to `to`, before panel `before` (or at the end). A
    /// group's lead takes its tabs along; a tab leaves its group.
    pub fn move_panel(&mut self, p: PanelId, to: Place, before: Option<PanelId>) {
        if self.tab_of[p.index()].is_some() {
            self.separate(p);
        }
        let group = self.members(p);
        let before = before.filter(|b| !group.contains(b));
        self.order.retain(|x| !group.contains(x));
        let at = before
            .and_then(|b| self.order.iter().position(|&x| x == b))
            .unwrap_or(self.order.len());
        for (k, &q) in group.iter().enumerate() {
            self.order.insert(at + k, q);
            self.place[q.index()] = to;
        }
        // Moving a hidden panel shows it; a group moved by a showing tab
        // keeps its hidden lead hidden.
        if group.iter().all(|q| self.hidden[q.index()]) {
            self.hidden[p.index()] = false;
        }
        match to {
            Place::Left => self.left = true,
            Place::Right => self.right = true,
            Place::Float => {}
        }
    }

    /// The group a panel leads or belongs to.
    pub fn lead_of(&self, p: PanelId) -> PanelId {
        self.tab_of[p.index()].unwrap_or(p)
    }

    /// A group's panels: its lead, then its tabs in panel order.
    pub fn members(&self, lead: PanelId) -> Vec<PanelId> {
        let mut v = vec![lead];
        v.extend(
            self.order
                .iter()
                .copied()
                .filter(|&q| self.tab_of[q.index()] == Some(lead)),
        );
        v
    }

    /// Put panel `p` (and its own tabs, if it leads a group) into the group
    /// of `onto`, in front.
    pub fn join_tab(&mut self, p: PanelId, onto: PanelId) {
        let lead = self.lead_of(onto);
        if self.lead_of(p) == lead {
            return;
        }
        let moving = if self.tab_of[p.index()].is_none() {
            self.members(p)
        } else {
            vec![p]
        };
        for q in moving {
            self.tab_of[q.index()] = Some(lead);
            self.place[q.index()] = self.place[lead.index()];
            // (Not a panel there isn't: that's as it was left.)
            if !self.lacks(q) {
                self.hidden[q.index()] = false;
            }
            // Tabs follow their lead in the order.
            self.order.retain(|&x| x != q);
            let after = self
                .order
                .iter()
                .rposition(|&x| self.lead_of(x) == lead)
                .map_or(self.order.len(), |i| i + 1);
            self.order.insert(after, q);
        }
        self.active[lead.index()] = Some(p);
    }

    /// Take panel `p` out of its group (a lead hands the group to its next tab).
    pub fn separate(&mut self, p: PanelId) {
        if self.tab_of[p.index()].take().is_some() {
            return;
        }
        let followers: Vec<PanelId> = self.members(p).into_iter().skip(1).collect();
        if let Some((&new, rest)) = followers.split_first() {
            self.tab_of[new.index()] = None;
            for &q in rest {
                self.tab_of[q.index()] = Some(new);
            }
            self.float_at[new.index()] = self.float_at[p.index()];
            // The one leaving steps aside rather than covering the group.
            self.float_at[p.index()] = self.float_at[p.index()] + Vec2::new(28.0, 28.0);
            self.collapsed[new.index()] = self.collapsed[p.index()];
            let front = self.active[p.index()].take().filter(|a| *a != p);
            self.active[new.index()] = front;
        }
    }

    /// Back to the standard layout (Window › Reset Panels). The Agent
    /// panel goes back to its place too, but isn't opened, or closed.
    pub fn reset_layout(&mut self) {
        let path = self.path.take();
        let (show_palette, units) = (self.show_palette, self.units);
        let (layers_sewing_order, agent_auto_hide) = (self.layers_sewing_order, self.agent_auto_hide);
        let without_agent = self.without_agent;
        let stitch_types_collapse = self.stitch_types_collapse;
        let sequence_commands = self.sequence_commands;
        let layers_commands = self.layers_commands;
        let mut hidden = DockState::default().hidden;
        hidden[PanelId::Agent.index()] = self.hidden[PanelId::Agent.index()];
        *self = DockState {
            path,
            hidden,
            show_palette,
            layers_sewing_order,
            sequence_commands,
            layers_commands,
            stitch_types_collapse,
            agent_auto_hide,
            without_agent,
            units,
            ..DockState::default()
        };
    }
    pub fn collapsed(&self, p: PanelId) -> bool {
        self.collapsed[p.index()]
    }

    /// Whether panel `p` is open to see: not hidden, its group expanded
    /// with it in front, its dock on.
    pub(crate) fn showing(&self, p: PanelId) -> bool {
        let lead = self.lead_of(p);
        let shown: Vec<PanelId> = self.members(lead).into_iter().filter(|&q| self.visible(q)).collect();
        let front = self.active[lead.index()].filter(|a| shown.contains(a)).or(shown.first().copied());
        front == Some(p)
            && !self.collapsed[lead.index()]
            && match self.place[lead.index()] {
                Place::Left => self.left && !self.iconic[Place::Left.side()],
                Place::Right => self.right && !self.iconic[Place::Right.side()],
                Place::Float => true,
            }
    }

    /// Show panel `p` open: unhidden, its group expanded with it in front,
    /// its dock on.
    pub fn reveal(&mut self, p: PanelId) {
        if self.lacks(p) {
            return;
        }
        let lead = self.lead_of(p);
        self.hidden[p.index()] = false;
        self.collapsed[lead.index()] = false;
        self.active[lead.index()] = Some(p);
        match self.place[lead.index()] {
            Place::Left => self.left = true,
            Place::Right => self.right = true,
            Place::Float => {}
        }
    }
}

/// What stands between a panel and being open to see: the first of them,
/// as a person would meet it (the teacher opens a panel as they would:
/// see `teach`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    /// It's closed: the Window menu opens it.
    Closed,
    /// Its dock is hidden: the title bar's button shows it.
    Dock(Place),
    /// Its dock is down to a strip of icons.
    Icons(Place),
    /// It's behind another panel's tab.
    Tab,
    /// Its header is all that shows.
    Collapsed,
}

impl DockState {
    #[cfg(test)]
    pub(crate) fn fold(&mut self, p: PanelId) {
        self.collapsed[self.lead_of(p).index()] = true;
    }

    /// What's to be done first for panel `p` to be open to see; nothing,
    /// if it is (or there's no such panel).
    pub(crate) fn way_to(&self, p: PanelId) -> Option<Way> {
        if self.lacks(p) {
            return None;
        }
        if self.hidden[p.index()] {
            return Some(Way::Closed);
        }
        let lead = self.lead_of(p);
        match self.place[lead.index()] {
            side @ Place::Left if !self.left => return Some(Way::Dock(side)),
            side @ Place::Right if !self.right => return Some(Way::Dock(side)),
            side @ (Place::Left | Place::Right) if self.iconic[side.side()] => return Some(Way::Icons(side)),
            _ => {}
        }
        let shown: Vec<PanelId> = self.members(lead).into_iter().filter(|&q| self.visible(q)).collect();
        let front = self.active[lead.index()].filter(|a| shown.contains(a)).or(shown.first().copied());
        if front != Some(p) {
            return Some(Way::Tab);
        }
        self.collapsed[lead.index()].then_some(Way::Collapsed)
    }
}

impl Studio {
    /// The name a panel's header shows: the Agent's is the agent's own
    /// ("Claude Code", "Codex").
    pub fn panel_name(&self, p: PanelId) -> &'static str {
        if p == PanelId::Agent {
            if self.agent.setup_page() { tr("Setup") } else { self.agent.kind.name() }
        } else {
            tr(p.title())
        }
    }
}

/// Where a panel's open/closed animation lives (the same in any dock).
fn body_id(lead: PanelId) -> egui::Id {
    egui::Id::unique(("panel-body", lead.index()))
}

/// The height of a panel header.
pub const HEADER_H: f32 = 26.0;

impl Studio {
    /// A panel: a header bar that collapses it, then its body.
    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        id: PanelId,
        body: impl FnOnce(&mut Studio, &mut egui::Ui),
    ) {
        self.panel_with(ui, id, None, body);
    }

    /// A panel whose header also shows `detail`: (what it's showing, a
    /// figure on the right), like the Stitch panel's object and stitch count.
    fn panel_with(
        &mut self,
        ui: &mut egui::Ui,
        id: PanelId,
        detail: Option<(String, String)>,
        body: impl FnOnce(&mut Studio, &mut egui::Ui),
    ) {
        if !self.dock.visible(id) {
            return;
        }
        let tabs = self.dock_ui.tabs.clone();
        // A group collapses and moves as one, by its lead.
        let key = tabs.as_ref().map_or(id, |t| t.0);
        let p = pal_ui(ui);
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 26.0),
            Sense::click_and_drag(),
        );
        // Drag the header to move the panel (or the whole group).
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.begin_panel_drag(key, rect, at, true);
        }
        if resp.hovered() && !resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr!("{panel} panel", panel = tr(id.title())),
            )
        });
        if let Some((what, figure)) = &detail {
            resp.clone().on_hover_text(format!("{what} · {figure}"));
        }
        let painter = ui.painter();
        // In a floating window the header follows its rounded top corners.
        let corners = if self.dock_ui.in_window {
            egui::CornerRadius {
                nw: 8,
                ne: 8,
                sw: 0,
                se: 0,
            }
        } else {
            egui::CornerRadius::ZERO
        };
        painter.rect_filled(rect, corners, p.header);
        painter.hline(
            rect.x_range(),
            rect.top() + 0.5,
            Stroke::new(1.0, p.separator),
        );
        painter.hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, p.separator),
        );
        // Reserve the end of the first header for the entire dock, separate
        // from the single-chevron control for folding one panel.
        let mut rect = rect;
        if let Some(side @ (Place::Left | Place::Right)) = self.dock_ui.current
            && !self.dock_ui.in_window && !self.dock_iconic(side)
            && self.panels_in(side).first() == Some(&key)
        {
            let left = side == Place::Left;
            let b = Rect::from_center_size(rect.right_center() - Vec2::new(14.0, 0.0), Vec2::splat(22.0));
            let r = ui.interact(b, ui.make_persistent_id(("dock-collapse", side.side())), Sense::click());
            let name = if left { tr("Show or Hide Layers") } else { tr("Show or Hide Panels") };
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if r.hovered() {
                painter.rect_filled(b, 4.0, p.hover);
            }
            icons::paint(painter, b.shrink(6.0),
                if left { Icon::ChevronsLeft } else { Icon::ChevronsRight }, p.text);
            let tip = if self.panels_flat_in(side) == [PanelId::Agent] {
                tr("Hide Agent")
            } else {
                self.sidebar_tip(side.side())
            };
            if r.on_hover_text(tip).clicked() {
                self.sidebar_button(side.side());
            }
            rect.max.x -= 26.0;
        }
        // Alone in a dock there's nothing to make room for: it can't be
        // collapsed (no chevron, no Collapse in its menu).
        let alone = tabs.is_none()
            && !self.dock_ui.in_window
            && match self.dock_ui.current {
                Some(side @ (Place::Left | Place::Right)) => self.panels_in(side).len() == 1,
                _ => false,
            };
        if alone && self.dock.collapsed(key) {
            self.dock.collapsed[key.index()] = false;
        }
        let collapsed = self.dock.collapsed(key);
        if !alone {
            let chev = Rect::from_center_size(
                Pos2::new(rect.left() + 14.0, rect.center().y),
                Vec2::splat(9.0),
            );
            icons::paint(
                painter,
                chev,
                if collapsed {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                p.secondary,
            );
        }
        let title_x = rect.left() + if alone { 12.0 } else { 26.0 };
        let title = match &tabs {
            // "Agent: Claude Code ⌄": the name picks the agent.
            None if id == PanelId::Agent => {
                let font = egui::FontId::proportional(12.0);
                let a = painter.text(
                    Pos2::new(title_x, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    tr("Agent:"),
                    font.clone(),
                    p.secondary,
                );
                let n = painter.text(
                    Pos2::new(a.right() + 4.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    self.panel_name(PanelId::Agent),
                    font,
                    p.text,
                );
                let chev = Rect::from_center_size(
                    Pos2::new(n.right() + 9.0, rect.center().y + 1.0),
                    Vec2::splat(8.0),
                );
                icons::paint(painter, chev, Icon::ChevronDown, p.secondary);
                a.union(chev)
            }
            None => painter.text(
                Pos2::new(title_x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                self.panel_name(id),
                egui::FontId::proportional(12.0),
                p.text,
            ),
            Some((lead, members)) => {
                // One tab per panel: click to bring it to the front, drag
                // it out of the group.
                let mut x = rect.left() + 24.0;
                let mut last = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::ZERO);
                for &t in members {
                    let galley = ui.painter().layout_no_wrap(
                        self.panel_name(t).to_string(),
                        egui::FontId::proportional(12.0),
                        p.text,
                    );
                    let tab = Rect::from_min_max(
                        Pos2::new(x, rect.top() + 3.0),
                        Pos2::new(x + galley.size().x + 16.0, rect.bottom()),
                    );
                    let front = t == id;
                    let tresp = ui.interact(
                        tab,
                        ui.make_persistent_id(("panel-tab", lead.index(), t.index())),
                        Sense::click_and_drag(),
                    );
                    tresp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Tab,
                            true,
                            front,
                            tr!("{panel} tab", panel = tr(t.title())),
                        )
                    });
                    if front {
                        let r = egui::CornerRadius {
                            nw: 5,
                            ne: 5,
                            sw: 0,
                            se: 0,
                        };
                        ui.painter().rect_filled(tab, r, p.dock);
                    } else if tresp.hovered() {
                        let r = egui::CornerRadius {
                            nw: 5,
                            ne: 5,
                            sw: 0,
                            se: 0,
                        };
                        ui.painter().rect_filled(tab, r, p.hover);
                    }
                    ui.painter().galley(
                        Pos2::new(tab.left() + 8.0, tab.center().y - galley.size().y / 2.0),
                        galley,
                        if front { p.text } else { p.secondary },
                    );
                    if tresp.clicked() {
                        self.dock.active[lead.index()] = Some(t);
                        self.dock.collapsed[lead.index()] = false;
                    }
                    if tresp.drag_started_by(egui::PointerButton::Primary)
                        && let Some(at) = ui.input(|i| i.pointer.press_origin())
                    {
                        self.begin_panel_drag(t, tab, at, false);
                    }
                    last = tab;
                    x = tab.right() + 2.0;
                }
                last
            }
        };
        let painter = ui.painter();
        if let Some((what, figure)) = &detail {
            let right = painter.text(
                Pos2::new(rect.right() - 34.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                figure,
                egui::FontId::proportional(11.0),
                p.secondary,
            );
            // The name, cut to fit between the title and the figure.
            let room = (right.left() - title.right() - 22.0).max(0.0);
            let galley = painter.layout(
                what.clone(),
                egui::FontId::proportional(12.0),
                p.secondary,
                f32::INFINITY,
            );
            let mut job = egui::text::LayoutJob::simple_singleline(
                what.clone(),
                egui::FontId::proportional(12.0),
                p.secondary,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            // (With room for hardly a letter, it's left to the hover text.)
            let g = if room < 24.0 {
                painter.layout_no_wrap(String::new(), egui::FontId::proportional(12.0), p.secondary)
            } else if galley.size().x > room {
                painter.layout_job(job)
            } else {
                galley
            };
            painter.galley(
                Pos2::new(title.right() + 8.0, rect.center().y - g.size().y / 2.0),
                g,
                p.secondary,
            );
        }
        // The agent's name opens a small menu of agents.
        let mut picked_agent = false;
        if id == PanelId::Agent && tabs.is_none() {
            let pick = Rect::from_min_max(
                Pos2::new(title.left() - 5.0, rect.top() + 3.0),
                Pos2::new(title.right() + 5.0, rect.bottom() - 3.0),
            );
            let presp = ui.interact(pick, ui.make_persistent_id("agent-pick"), Sense::click());
            presp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Choose Agent"))
            });
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&presp));
            if presp.hovered() || open {
                ui.painter().rect_filled(pick, 4.0, p.hover);
            }
            picked_agent = presp.clicked();
            egui::Popup::menu(&presp)
                .align(egui::RectAlign::BOTTOM_START)
                .show(|ui| {
                    ui.set_min_width(150.0);
                    // (A menu's own buttons sit tight to the left: room.)
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
                    use crate::agent::AgentKind;
                    // Setup: installing and signing in, for any of them.
                    let setup = self.agent.setup_page();
                    if ui.add(egui::Button::new(tr("Setup")).selected(setup)).clicked() {
                        // (Leaving a sign-in for Setup stops it: Setup can
                        // start another.)
                        if matches!(self.agent.setup.step, crate::agent_setup::Step::SigningIn(_)) {
                            self.agent.setup.cancel();
                        }
                        self.agent.on_setup = true;
                        ui.close();
                    }
                    ui.separator();
                    for k in AgentKind::ALL {
                        if ui
                            .add(egui::Button::new(k.name()).selected(!setup && self.agent.kind == k))
                            .clicked()
                        {
                            self.agent.set_kind(k);
                            ui.close();
                        }
                    }
                });
        }
        // The panel menu, at the right of the header (Illustrator's flyout).
        let mrect = Rect::from_center_size(
            Pos2::new(rect.right() - 16.0, rect.center().y),
            Vec2::new(22.0, 20.0),
        );
        let mresp = ui.interact(
            mrect,
            ui.make_persistent_id(("panel-menu", id.index())),
            Sense::click(),
        );
        mresp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr!("{panel} menu", panel = tr(id.title())),
            )
        });
        // (Held open, for a screenshot that only shows it.)
        if self.dock_ui.peek_menu == Some(id)
            && !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&mresp))
        {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&mresp));
        }
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&mresp));
        if mresp.hovered() || open {
            ui.painter().rect_filled(mrect, 4.0, p.hover);
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(mrect.center(), Vec2::splat(11.0)),
            Icon::Menu,
            if mresp.hovered() || open {
                p.text
            } else {
                p.secondary
            },
        );
        // The Agent's header: + starts a new chat.
        if id == PanelId::Agent {
            let nrect = Rect::from_center_size(
                Pos2::new(rect.right() - 40.0, rect.center().y),
                Vec2::new(22.0, 20.0),
            );
            let some = !self.agent.log.is_empty() || self.agent.running();
            let nresp = ui.interact(
                nrect,
                ui.make_persistent_id("agent-new-chat"),
                if some { Sense::click() } else { Sense::hover() },
            );
            nresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, some, tr("New Chat")));
            if some && nresp.hovered() {
                ui.painter().rect_filled(nrect, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(nrect.center(), Vec2::splat(11.0)),
                Icon::Plus,
                if !some {
                    p.tertiary
                } else if nresp.hovered() {
                    p.text
                } else {
                    p.secondary
                },
            );
            if nresp
                .on_hover_text(tr("New chat: the agent forgets this conversation"))
                .clicked()
            {
                self.agent.new_chat();
            }
            // Beside it, the clock: this design's earlier chats.
            let hrect = Rect::from_center_size(
                Pos2::new(rect.right() - 64.0, rect.center().y),
                Vec2::new(22.0, 20.0),
            );
            let hresp = ui.interact(
                hrect,
                ui.make_persistent_id("agent-history"),
                Sense::click(),
            );
            hresp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Chat History"))
            });
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&hresp));
            if hresp.hovered() || open {
                ui.painter().rect_filled(hrect, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hrect.center(), Vec2::splat(14.0)),
                Icon::History,
                if hresp.hovered() || open {
                    p.text
                } else {
                    p.secondary
                },
            );
            let hresp = hresp.on_hover_text(tr("Earlier chats about this design"));
            let mut pick: Option<String> = None;
            egui::Popup::menu(&hresp)
                .align(egui::RectAlign::BOTTOM_END)
                .show(|ui| {
                    ui.set_min_width(280.0);
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
                    let chats = self.doc_chats();
                    if chats.is_empty() {
                        ui.label(
                            egui::RichText::new(tr("No earlier chats about this design yet."))
                                .color(p.secondary),
                        );
                    }
                    for m in &chats {
                        let current = self.agent.hist_id.as_deref() == Some(m.id.as_str());
                        let title = if m.title.is_empty() {
                            tr("Untitled chat")
                        } else {
                            &m.title
                        };
                        let text = format!("{title}  ·  {}", m.ago());
                        if ui
                            .add(egui::Button::new(text).selected(current).truncate())
                            .on_hover_text(trn!(
                                "{agent} · {n} line",
                                "{agent} · {n} lines",
                                n = m.entries,
                                agent = m.agent.name()
                            ))
                            .clicked()
                        {
                            pick = Some(m.id.clone());
                            ui.close();
                        }
                    }
                });
            if let Some(id) = pick
                && self.agent.hist_id.as_deref() != Some(id.as_str())
            {
                self.open_chat(&id);
            }
        }
        egui::Popup::menu(&mresp)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_min_width(170.0);
                if id == PanelId::Agent {
                    // (Which agent: the name in the header.)
                    if ui.button(tr("New Chat")).clicked() {
                        self.agent.new_chat();
                        ui.close();
                    }
                    // (Floating over the canvas, it can step out of the way.)
                    if self.dock.place_of(key) == Place::Float {
                        if menu_toggle(ui, &mut self.dock.agent_auto_hide, tr("Auto-Hide"))
                            .on_hover_text(tr(
                                "Put the panel away when you click the canvas or pick another tool. The Agent button brings it back, with a dot when there's a reply.",
                            ))
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                    ui.menu_button(tr("Notify When Done"), |ui| {
                        ui.set_min_width(130.0);
                        ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
                        for mode in crate::notify::AgentNotify::ALL {
                            let checked = self.prefs.agent_notify == mode;
                            let mut atoms = egui::Atoms::default();
                            atoms.push_right(egui::Atom::paint(
                                Vec2::splat(12.0),
                                move |ui, args| {
                                    if checked {
                                        icons::paint(
                                            ui.painter(),
                                            args.rect,
                                            Icon::Check,
                                            args.fallback_text_color,
                                        );
                                    }
                                },
                            ));
                            atoms.push_right(mode.label());
                            let resp = ui.add(egui::Button::new(atoms));
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::RadioButton,
                                    true,
                                    checked,
                                    mode.label(),
                                )
                            });
                            if resp.clicked() {
                                if !checked {
                                    self.prefs.agent_notify = mode;
                                    self.prefs.save();
                                    if mode == crate::notify::AgentNotify::Banner {
                                        crate::notify::prepare_banners();
                                    }
                                }
                                ui.close();
                            }
                        }
                    });
                    if ui
                        .button(tr("Turn Off AI Features"))
                        .on_hover_text(crate::ai::about_off())
                        .clicked()
                    {
                        self.turn_off_ai(&ui.ctx().clone());
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Objects {
                    if menu_toggle(ui, &mut self.dock.layers_sewing_order, tr("List in Sewing Order"))
                        .on_hover_text(tr(
                            "List the layers as they sew, the first at the top. Off: what's on top is at the top, as in Illustrator.",
                        ))
                        .clicked()
                    {
                        ui.close();
                    }
                    self.commands_toggle(ui, id);
                    ui.separator();
                    self.visibility_menu_items(ui);
                    ui.separator();
                }
                if id == PanelId::Sequence {
                    self.commands_toggle(ui, id);
                    ui.separator();
                    self.sequence_menu_items(ui);
                    ui.separator();
                    self.visibility_menu_items(ui);
                    ui.separator();
                    if ui
                        .button(tr("Group Colors"))
                        .on_hover_text(tr("Fewer thread changes, without breaking layering"))
                        .clicked()
                    {
                        self.group_colors();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button(tr("Collapse All"))
                        .on_hover_text(tr("The color blocks alone"))
                        .clicked()
                    {
                        self.sequence_fold(true);
                        ui.close();
                    }
                    if ui.button(tr("Expand All")).clicked() {
                        self.sequence_fold(false);
                        ui.close();
                    }
                    ui.separator();
                    // (Layers put in their place by hand: back to the
                    // shortest way round.)
                    let kept = self.ed.doc.shapes.iter().any(|s| s.params.keep.is_some());
                    if ui
                        .add_enabled(kept, egui::Button::new(tr("Reset Sequence Order")))
                        .on_hover_text(tr(
                            "Sew layers of one thread the shortest way round again, where you've put them in an order of your own.",
                        ))
                        .clicked()
                    {
                        self.sequence_reset();
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Stitch {
                    if menu_toggle(ui, &mut self.dock.stitch_types_collapse, tr("Auto-Adjust"))
                        .on_hover_text(tr(
                            "Keep the stitch types to one row: those that don't fit are behind …. Off: they all show, on more rows.",
                        ))
                        .clicked()
                    {
                        ui.close();
                    }
                    ui.separator();
                }
                if id == PanelId::Threads {
                    if ui
                        .button(tr("Group Colors"))
                        .on_hover_text(tr("Fewer thread changes, without breaking layering"))
                        .clicked()
                    {
                        self.group_colors();
                        ui.close();
                    }
                    if ui
                        .button(tr("Convert Threads…"))
                        .on_hover_text(tr(
                            "Every thread in the design to its nearest in another maker's chart, each swap shown first",
                        ))
                        .clicked()
                    {
                        self.open_convert();
                        ui.close();
                    }
                    if ui
                        .button(tr("Recolor Artwork…"))
                        .on_hover_text(tr(
                            "New threads for the design, one by one or from a preset",
                        ))
                        .clicked()
                    {
                        self.open_recolor();
                        ui.close();
                    }
                    // (Only for a design opened from a machine file, once
                    // its colors have been changed.)
                    if self.ed.doc.recolored_from_file()
                        && ui
                            .button(tr("Restore Original Colors"))
                            .on_hover_text(tr("Put every object back in the thread its file gave it"))
                            .clicked()
                    {
                        self.restore_original_colors();
                        ui.close();
                    }
                    ui.separator();
                    if menu_toggle(ui, &mut self.dock.show_palette, tr("Show Palette")).clicked() {
                        ui.close();
                    }
                    let name = self.palettes.name(self.palettes.source);
                    if ui
                        .button(tr!("Match All to {palette}", palette = name))
                        .on_hover_text(tr(
                            "Change every color in the design to the nearest one in this palette",
                        ))
                        .clicked()
                    {
                        self.match_all_to_palette();
                        ui.close();
                    }
                    ui.separator();
                }
                if !alone {
                    if ui
                        .button(if collapsed { tr("Expand") } else { tr("Collapse") })
                        .clicked()
                    {
                        self.dock.collapsed[key.index()] = !collapsed;
                        ui.close();
                    }
                    ui.separator();
                }
                let here = self.dock.place_of(key);
                for (to, label) in [
                    (Place::Left, tr("Dock Left")),
                    (Place::Right, tr("Dock Right")),
                    (Place::Float, tr("Float")),
                ] {
                    if to != here && ui.button(label).clicked() {
                        if to == Place::Float {
                            self.dock.float_at[key.index()] = IN_THE_CORNER;
                        }
                        self.dock.move_panel(key, to, None);
                        self.dock_ui.flyout = None;
                        ui.close();
                    }
                }
                // Its dock down to a strip of icons, each panel opening
                // beside it; from there, all the panels again.
                if here != Place::Float {
                    let side = here.side();
                    let (label, tip) = if self.dock.iconic[side] {
                        (tr("Expand Panels"), tr("Expand the panels"))
                    } else {
                        (tr("Collapse to Icons"), tr("Collapse to icons"))
                    };
                    if ui.button(label).on_hover_text(tip).clicked() {
                        self.dock.iconic[side] = !self.dock.iconic[side];
                        self.dock_ui.flyout = None;
                        ui.close();
                    }
                }
                if tabs.is_some()
                    && ui.button(tr!("Separate {panel}", panel = tr(id.title()))).clicked()
                {
                    // Out of the group, just below it.
                    let place = self.dock.place_of(key);
                    let group = self.dock.members(key);
                    let last = self
                        .dock
                        .order
                        .iter()
                        .rposition(|x| group.contains(x))
                        .unwrap_or(0);
                    let next = self.dock.order[last + 1..].iter().copied().find(|&x| {
                        self.dock.tab_of[x.index()].is_none() && self.dock.place_of(x) == place
                    });
                    self.dock.separate(id);
                    self.dock.move_panel(id, place, next);
                    ui.close();
                }
                ui.separator();
                // (Every panel's, as it is in Settings: not this one's.)
                if menu_toggle(ui, &mut self.prefs.compact, tr("Compact Layout"))
                    .on_hover_text(tr(
                        "Compact has slimmer bars, and panels that fit a narrow dock, leaving more of the window to your design.",
                    ))
                    .clicked()
                {
                    self.prefs.save();
                    ui.close();
                }
                ui.separator();
                if ui.button(tr("Hide Panel")).clicked() {
                    self.dock.toggle(id);
                    self.dock_ui.flyout = None;
                    ui.close();
                }
            });
        if resp.clicked() && !mresp.clicked() && !picked_agent && !alone {
            self.dock.collapsed[key.index()] = !collapsed;
        }
        if id == PanelId::Agent && collapsed {
            // Working with the transcript put away: the step and the time
            // after the title (the transcript's own spinner shows otherwise).
            self.paint_agent_header(ui, title, rect);
        }
        // The body opens and closes smoothly.
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            body_id(key),
            !collapsed,
        );
        state.set_open(!collapsed);
        let scroll = self.dock_ui.body_max;
        state.show_body_unindented(ui, |ui| {
            let padded = |s: &mut Studio, ui: &mut egui::Ui| {
                egui::Frame::new()
                    .inner_margin(theme::pad())
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        theme::fitted(ui, w, |ui| body(s, ui));
                    });
            };
            match scroll {
                Some(h) => {
                    // (In a dock, that tall wherever it is in the dock:
                    // see the Layers list.)
                    // (And no taller than what was in it last, or it
                    // would stand open below that.)
                    // (A panel held at one height is that tall whatever
                    // is in it, and scrolls with the wheel for the rest.)
                    let fixed = self.dock_ui.body_fixed;
                    // (More isn't scrolled away: it's under what is.)
                    let k = key.index();
                    let foot = if self.dock_ui.had_foot[k] { FOOT_H } else { 0.0 };
                    let h = (h - foot).max(0.0);
                    let least = if self.dock_ui.in_window {
                        64.0
                    } else if fixed {
                        h
                    } else {
                        h.min((self.dock_ui.natural[k] - foot).max(0.0))
                    };
                    self.dock_ui.foot_more = None;
                    let out = egui::ScrollArea::vertical()
                        .id_salt(("panel-body", key))
                        .max_height(h)
                        .min_scrolled_height(least)
                        // (In a dock the wheel is the dock's, wherever the
                        // pointer is: a panel made short doesn't catch it
                        // on the way past. Its own bar scrolls it.)
                        .scroll_source(egui::scroll_area::ScrollSource {
                            mouse_wheel: self.dock_ui.in_window || fixed,
                            ..Default::default()
                        })
                        .auto_shrink([false, !fixed])
                        .show(ui, |ui| padded(self, ui));
                    let more = self.dock_ui.foot_more.take();
                    if let Some((panel, open)) = more {
                        let size = Vec2::new(ui.available_width(), FOOT_H);
                        let (foot, _) = ui.allocate_exact_size(size, Sense::hover());
                        let at = foot.shrink2(Vec2::new(theme::space::M, 0.0));
                        let clicked = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                                theme::more_button(ui, open)
                            })
                            .inner;
                        if clicked {
                            self.prefs.set_fold(&format!("more-{panel}"), !open);
                        }
                    }
                    if more.is_some() != self.dock_ui.had_foot[k] {
                        // (Not shown at the wrong height: laid out again.)
                        self.dock_ui.had_foot[k] = more.is_some();
                        ui.ctx().request_discard("a panel's More");
                    }
                    let foot = if more.is_some() { FOOT_H } else { 0.0 };
                    self.dock_ui.natural[k] = out.content_size.y + foot;
                }
                None => padded(self, ui),
            }
        });
        if id == PanelId::Agent {
            // The whole panel, header and all, open or put away, takes an
            // image dropped on it (see `drop_point`).
            let area = Rect::from_x_y_ranges(rect.x_range(), rect.top()..=ui.cursor().top().max(rect.bottom()));
            self.agent.panel_rect = Some(area);
            if self.agent.drop_over {
                self.paint_drop_target(ui, area);
            }
        }
    }

    /// One of the Agent's icons: an image dropped on it goes with the
    /// prompt (see `drop_point`), and while one is held over it, it says so.
    pub(crate) fn agent_drop_icon(&mut self, ui: &egui::Ui, rect: Rect) {
        self.agent.drop_icons.push(rect);
        if self.agent.drop_icon.is_some_and(|r| r.intersects(rect)) {
            let p = pal_ui(ui);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("agent-drop-icon"),
            ));
            painter.rect(
                rect.expand(2.0),
                8.0,
                p.accent.gamma_multiply(0.18),
                Stroke::new(2.0, p.accent),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// A file held over the Agent panel: it says it takes it.
    fn paint_drop_target(&self, ui: &egui::Ui, area: Rect) {
        let p = pal_ui(ui);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("agent-drop-target"),
        ));
        let painter = painter.with_clip_rect(ui.clip_rect().union(area));
        let inset = area.shrink(2.0);
        painter.rect(
            inset,
            6.0,
            p.accent.gamma_multiply(0.12),
            Stroke::new(2.0, p.accent),
            egui::StrokeKind::Inside,
        );
        // (On a pill of its own: it lands on whatever the panel shows.)
        let galley = painter.layout_no_wrap(
            tr("Drop to attach").to_string(),
            egui::FontId::proportional(13.0),
            p.on_accent(),
        );
        let pill = Rect::from_center_size(inset.center(), galley.size() + Vec2::new(24.0, 12.0));
        if inset.height() >= pill.height() + 4.0 && inset.width() >= pill.width() + 4.0 {
            painter.rect_filled(pill, pill.height() / 2.0, p.accent);
            painter.galley(pill.center() - galley.size() / 2.0, galley, p.on_accent());
        }
    }

    // ------------------------------------------------------------ left dock

    /// The panels (group leads) in a place, in order, that have something
    /// to show.
    pub fn panels_in(&self, place: Place) -> Vec<PanelId> {
        let mut v: Vec<PanelId> = self
            .dock
            .order
            .iter()
            .copied()
            .filter(|&p| {
                self.dock.tab_of[p.index()].is_none()
                    && self.dock.place_of(p) == place
                    && !self.group_shown(p).is_empty()
            })
            .collect();
        // Lettering comes up its dock while text is selected, as
        // Illustrator brings the Character panel forward: its settings
        // aren't buried under the others. Layers, at the top, stays there:
        // Lettering's under it. (One that's been put above it stays too.)
        if let Some(k) = v.iter().position(|&p| p == PanelId::Lettering)
            && k > 0
        {
            let l = v.remove(k);
            let layers = self.group_shown(v[0]).contains(&PanelId::Objects);
            v.insert(usize::from(layers), l);
        }
        v
    }

    /// The panels of a group that are showing (visible, with something to show).
    pub fn group_shown(&self, lead: PanelId) -> Vec<PanelId> {
        self.dock
            .members(lead)
            .into_iter()
            .filter(|&q| self.dock.visible(q) && self.applies(q))
            .collect()
    }

    /// Every panel showing in a place, tabs included (for icon strips).
    pub fn panels_flat_in(&self, place: Place) -> Vec<PanelId> {
        self.panels_in(place)
            .into_iter()
            .flat_map(|l| self.group_shown(l))
            .collect()
    }

    /// The icons in a place's strip, each with the panels it's for: one
    /// each, but Layers and Sequence, whose icons are the same, have one
    /// between them while they're tabs of one group.
    fn icons_in(&self, place: Place) -> Vec<Vec<PanelId>> {
        let pair = [PanelId::Objects, PanelId::Sequence];
        let mut icons: Vec<Vec<PanelId>> = Vec::new();
        for id in self.panels_flat_in(place) {
            let lead = self.dock.lead_of(id);
            let with = icons.iter_mut().find(|of| {
                pair.contains(&id) && pair.contains(&of[0]) && self.dock.lead_of(of[0]) == lead
            });
            match with {
                Some(of) => of.push(id),
                None => icons.push(vec![id]),
            }
        }
        icons
    }

    /// Lettering only shows with lettering selected.
    fn applies(&self, p: PanelId) -> bool {
        match p {
            PanelId::Lettering => {
                self.sel_indices().len() == 1
                    && self
                        .sel_index()
                        .is_some_and(|i| self.ed.doc.is_lettering(i) && self.ed.doc.lettering(i).is_some())
            }
            _ => true,
        }
    }

    /// Whether a dock has anything in it (or is a drop target mid-drag).
    pub fn dock_shown(&self, side: Place) -> bool {
        let on = match side {
            Place::Left => self.dock.left,
            _ => self.dock.right,
        };
        on && (!self.panels_in(side).is_empty()
            || (self.dock_ui.drag.is_some() && self.dock_ui.offered[side.side()]))
    }

    /// What the thread does after object `i` (or, `after` false, before
    /// it) in the plan: cut there, or on to the next (from the one
    /// before) by stitches or a jump. None at a block's end (its start),
    /// and for an object that sews nothing.
    pub(crate) fn link_at(&self, i: usize, after: bool) -> Option<Link> {
        let d = &self.ed.design;
        if !self.ed.sequence_planned() {
            return None;
        }
        // Where its stitches end (begin): block, run, and its place among
        // the run's spans.
        let mut at: Option<(usize, usize, usize)> = None;
        'find: for (b, runs) in d.stitch_shapes.iter().enumerate() {
            for (r, spans) in runs.iter().enumerate() {
                for (k, s) in spans.iter().enumerate() {
                    if s.1 == i {
                        at = Some((b, r, k));
                        if !after {
                            break 'find;
                        }
                    }
                }
            }
        }
        self.link_from(after, at?)
    }

    /// [`Self::link_at`] after each of `of`, in one look through the plan
    /// however many they are.
    fn links_after(&self, of: &[usize]) -> Vec<Link> {
        if !self.ed.sequence_planned() {
            return Vec::new();
        }
        let mut last: Vec<Option<(usize, usize, usize)>> = vec![None; self.ed.doc.shapes.len()];
        for (b, runs) in self.ed.design.stitch_shapes.iter().enumerate() {
            for (r, spans) in runs.iter().enumerate() {
                for (k, s) in spans.iter().enumerate() {
                    if let Some(at) = last.get_mut(s.1) {
                        *at = Some((b, r, k));
                    }
                }
            }
        }
        of.iter().filter_map(|&i| self.link_from(true, (*last.get(i)?)?)).collect()
    }

    /// [`Self::link_at`], for the place in the plan where an object's
    /// stitches end (begin): block, run, and which of the run's spans.
    fn link_from(&self, after: bool, (b, r, k): (usize, usize, usize)) -> Option<Link> {
        let d = &self.ed.design;
        let runs = &d.blocks.get(b)?.runs;
        let spans = &d.stitch_shapes[b][r];
        let pts = &runs.get(r)?.pts;
        // In one run with its neighbour: sewn on. The way taken, where
        // the plan noted one (travel is the later object's); else the
        // stitch across.
        let sewn = |join: usize| -> Option<Link> {
            let from = join.checked_sub(1)?;
            let last = pts.len().checked_sub(1)?;
            let to = d
                .travels
                .iter()
                .find(|t| t.block == b && t.run == r && t.from.abs_diff(from) <= 1)
                .map_or(join, |t| t.to.max(join));
            Some(Link::Way(pts.get(from..=to.min(last))?.to_vec()))
        };
        // Run to run: a cut. (Uncut, a jump: not lit, since the green
        // of a connection says it can be taken in hand and reshaped, and
        // a jump can't; its dashed line is on the canvas as it is.)
        let between = |from: &zigzag::design::Run, to: &zigzag::design::Run| -> Option<Link> {
            to.trim_before.then_some(Link::Cut(*from.pts.last()?))
        };
        if after {
            match spans.get(k + 1) {
                Some(next) => sewn(next.0),
                None => between(&runs[r], runs.get(r + 1)?),
            }
        } else if k > 0 {
            sewn(spans[k].0)
        } else {
            between(runs.get(r.checked_sub(1)?)?, &runs[r])
        }
    }

    /// What ZigZag does of its own accord after each object, by the
    /// objects' uids: cuts the thread ([`Self::planned_cuts`]), or sews
    /// it on to the next (the connections the canvas shows: travel
    /// longer than a hop). Worked out once for each plan (not each
    /// frame); while a plan is behind the document, the last one's, so
    /// the marks don't blink off as the list is edited.
    fn planned_after(&mut self) -> std::rc::Rc<PlannedAfter> {
        let fresh = self.dock_ui.planned_after.as_ref().is_some_and(|c| c.0 == self.ed.replans);
        if !fresh && (self.ed.sequence_planned() || self.dock_ui.planned_after.is_none()) {
            let made = PlannedAfter::of(&self.ed);
            self.dock_ui.planned_after = Some((self.ed.replans, std::rc::Rc::new(made)));
        }
        self.dock_ui.planned_after.as_ref().map(|c| c.1.clone()).unwrap_or_default()
    }

    /// The object the thread goes on to from `i` by a route of its own
    /// (`via`, drawn on the canvas, kept with the object it goes to):
    /// where there's one, it's sewn, so it's a run that's been set. None
    /// where it doesn't count, the thread being cut or the machine
    /// stopped between them.
    fn routed_next(&mut self, i: usize) -> Option<usize> {
        let j = self.route_kept(i)?;
        let p = &self.ed.doc.shapes[i].params;
        (p.trim != Some(true)
            && p.stop != Some(true)
            && self.ed.doc.shapes[j].params.trim_before != Some(true))
        .then_some(j)
    }

    /// Those of `of` the thread goes on from by a route of its own (see
    /// [`Self::routed_next`]). (Asked each frame of all that's selected:
    /// the search for each only where the design has a route at all.)
    fn routed_after(&mut self, of: &[usize]) -> std::collections::HashSet<usize> {
        if self.ed.doc.shapes.iter().all(|s| s.params.via.is_none()) {
            return Default::default();
        }
        of.iter().copied().filter(|&j| self.routed_next(j).is_some()).collect()
    }

    /// What's sewn after what is another document's now (one opened, or
    /// another tab in front): none of it is this one's, though the same
    /// numbers name its objects.
    pub(crate) fn forget_planned_after(&mut self) {
        self.dock_ui.planned_after = None;
    }

    /// [`Self::route_kept`], to take the route off: only while the plan
    /// is the document's. What was sewn after `i` before an edit may be
    /// another object now, whose route isn't this one's to take.
    fn route_to_take_off(&mut self, i: usize) -> Option<usize> {
        self.plan_is_current().then(|| self.route_kept(i)).flatten()
    }

    /// The object sewn after `i` that has a route from it, whether it's
    /// sewn by that or cut: what's chosen for after `i` takes its place.
    fn route_kept(&mut self, i: usize) -> Option<usize> {
        let uid = self.ed.doc.shapes.get(i)?.uid;
        let next = *self.planned_after().next.get(&uid)?;
        self.ed.doc
            .shapes
            .iter()
            .position(|s| s.uid == next)
            .filter(|&j| self.ed.doc.shapes[j].params.via.is_some())
    }

    /// The objects ZigZag cuts the thread after without being told to (by
    /// index): the plan's trims within a color block, between one object
    /// and the next. (Not a cut inside one object, a letter's pieces say;
    /// nor one that's set on either object, which shows as set; nor the
    /// end of a block, which its bar shows.)
    #[cfg(test)]
    pub(crate) fn planned_cuts(&self) -> Vec<bool> {
        let mut cuts = vec![false; self.ed.doc.shapes.len()];
        let d = &self.ed.design;
        for (block, shapes) in d.blocks.iter().zip(&d.stitch_shapes) {
            for (r, run) in block.runs.iter().enumerate().skip(1) {
                if !run.trim_before {
                    continue;
                }
                let from = shapes.get(r - 1).and_then(|s| s.last()).map(|s| s.1);
                let to = shapes.get(r).and_then(|s| s.first()).map(|s| s.1);
                let (Some(from), Some(to)) = (from, to) else { continue };
                let (Some(a), Some(b)) = (self.ed.doc.shapes.get(from), self.ed.doc.shapes.get(to)) else {
                    continue;
                };
                if from != to && a.params.trim != Some(true) && b.params.trim_before != Some(true) {
                    cuts[from] = true;
                }
            }
        }
        cuts
    }

    /// The extra width a floating Layers or Sequence panel has for its
    /// rows' place for a cut, a stop or a join.
    fn commands_room(&self, id: PanelId) -> f32 {
        if matches!(id, PanelId::Objects | PanelId::Sequence) { COMMANDS_W } else { 0.0 }
    }

    /// How wide panel `id` is out of the docks, floating or opened from its
    /// icon: in the Compact layout, as the right dock starts, so what's in
    /// it is fitted as it is there. (Not the Agent's conversation.)
    fn window_w(&self, id: PanelId) -> f32 {
        let agent = id == PanelId::Agent || self.group_shown(id).contains(&PanelId::Agent);
        if self.prefs.compact && !agent {
            crate::app::RIGHT_DOCK_NARROWEST
        } else {
            float_w(id) + self.commands_room(id)
        }
    }

    /// Layers and Sequence each remember their own sewing action display setting.
    fn commands_toggle(&mut self, ui: &mut egui::Ui, id: PanelId) {
        let on = if id == PanelId::Sequence {
            &mut self.dock.sequence_commands
        } else {
            &mut self.dock.layers_commands
        };
        if menu_toggle(ui, on, tr("Always Show Sewing Actions"))
            .on_hover_text(tr(
                "Show planned actions on every row. When off, hover over or select a row to see them. Actions you set stay visible.",
            ))
            .clicked()
        {
            self.dock.save();
            ui.close();
        }
    }

    pub fn dock_iconic(&self, side: Place) -> bool {
        self.dock.iconic[side.side()]
    }

    /// One panel, header and body.
    fn show_panel(&mut self, ui: &mut egui::Ui, id: PanelId, place: Place) {
        self.dock_ui.current = Some(place);
        let top = ui.cursor().top();
        // A tab group shows one header with a tab each, and its front tab.
        let lead = self.dock.lead_of(id);
        let shown = self.group_shown(lead);
        let id = if shown.len() > 1 {
            let front = self.dock.active[lead.index()]
                .filter(|a| shown.contains(a))
                .unwrap_or(shown[0]);
            self.dock_ui.tabs = Some((lead, shown));
            front
        } else {
            shown.first().copied().unwrap_or(id)
        };
        // In a dock (not a window, a flyout, or the Agent at the foot of
        // one, which has its own divider), a panel is as tall as its
        // bottom edge was dragged to: the Layers list itself that tall,
        // any other panel scrolling within it.
        let docked =
            place != Place::Float && !self.dock_ui.in_window && self.dock_ui.pinned_h.is_none();
        let set = self.dock.heights[lead.index()].filter(|_| docked);
        // (The Sequence panel is the Layers list as it's sewn: a list too,
        // as tall as the same edge was dragged to when they share a panel.)
        let list = matches!(id, PanelId::Objects | PanelId::Sequence);
        // The Stitch panel keeps one height whatever is selected: what's
        // in it changes with the stitch type (a satin has twice a fill's
        // settings), and a panel that grew and shrank with it would move
        // every panel under it at each click on a layer. It scrolls for
        // what doesn't fit, and stands open under what's shorter.
        // (With nothing selected, or objects of several stitch types, it
        // has no settings, and is as tall as what it has: the panels under
        // it are in reach, not below a big empty space.)
        // (One height with its advanced settings put away and another with
        // them showing, as they are now: More changes it once drawn.)
        let rows_shown = self.stitch_rows_shown();
        let fixed = id == PanelId::Stitch
            && docked
            && self.sel_index().is_some()
            && !self.several_kinds();
        if id == PanelId::Stitch && docked {
            // (As wide as its settings will be: see `theme::fitted`.)
            let w = ui.available_width() - theme::pad().sum().x;
            let key = (self.prefs.compact, w < theme::NARROW_W);
            let d = &mut self.dock_ui;
            if d.stitch_fill_key != key {
                // (Not measured in this one yet: as they were, until a
                // fill's selected, rather than a height for neither.)
                let was = d.stitch_fill_h;
                d.stitch_fill_kept.insert(d.stitch_fill_key, was);
                d.stitch_fill_key = key;
                d.stitch_fill_h = d.stitch_fill_kept.get(&key).copied().unwrap_or(was);
            }
        }
        let set = if fixed {
            // (Its own height if its edge was dragged; else a fill's
            // settings exactly, as they were last laid out: no bar to
            // scroll a fill's by a few points.)
            // (With the advanced ones put away, no fill's yet: no taller
            // than what's in it, or it would stand open above More.)
            let usual = match self.dock_ui.natural[lead.index()] {
                now if rows_shown == 0 && now > 0.0 => STITCH_H.min((now + PANEL_EDGE).ceil() + 1.0),
                _ => STITCH_H,
            };
            Some(set.unwrap_or(self.dock_ui.stitch_fill_h[rows_shown].unwrap_or(usual)))
        } else {
            // (A height no less than what's in a panel of settings holds
            // nothing in: it's as tall as that, as if no height were set.)
            set.filter(|h| list || *h + 1.0 < self.dock_ui.natural[lead.index()])
        };
        if list {
            self.dock_ui.set_h = set;
        } else if let Some(h) = set {
            // (Less the strip at its foot that's dragged for its height:
            // what's cut off there would be under it otherwise.)
            self.dock_ui.body_max = Some(h - PANEL_EDGE);
            self.dock_ui.body_fixed = fixed;
        }
        match id {
            PanelId::Stitch => {
                let d = self.stitch_header();
                self.panel_with(ui, id, d, |s, ui| s.stitch_body(ui));
                crate::profile::mark("d:stitch");
            }
            PanelId::Transform => {
                self.panel(ui, id, |s, ui| s.transform_body(ui));
                crate::profile::mark("d:transform");
            }
            PanelId::Lettering => {
                self.panel(ui, id, |s, ui| {
                    if let Some(i) = s.sel_index() {
                        s.lettering_panel(ui, i);
                    }
                });
                crate::profile::mark("d:lettering");
            }
            PanelId::Threads => {
                self.panel(ui, id, |s, ui| s.threads_body(ui));
                crate::profile::mark("d:threads");
            }
            PanelId::Document => {
                self.panel(ui, id, |s, ui| s.document_body(ui));
                crate::profile::mark("d:document");
            }
            PanelId::Objects => {
                self.panel(ui, id, |s, ui| s.objects_body(ui, false));
                crate::profile::mark("d:objects");
            }
            PanelId::Sequence => {
                self.panel(ui, id, |s, ui| s.objects_body(ui, true));
                crate::profile::mark("d:sequence");
            }
            PanelId::Agent => {
                self.panel(ui, id, |s, ui| s.agent_body(ui));
                crate::profile::mark("d:agent");
            }
        }
        self.dock_ui.tabs = None;
        if set.is_some() && !list && !self.dock.collapsed(lead) {
            ui.allocate_exact_size(
                Vec2::new(ui.available_width(), PANEL_EDGE),
                Sense::hover(),
            );
        }
        let r = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        self.dock_ui.drawn.push((place, lead, r));
        if docked {
            self.dock_ui.set_h = None;
            if set.is_some() && !list {
                self.dock_ui.body_max = None;
                self.dock_ui.body_fixed = false;
            }
            // How tall a fill's settings are, for the Stitch panel's own
            // height: what's in it now, when it's showing one fill's. (It
            // differs with the interface's size, and between Basic and
            // Advanced.)
            if fixed
                && self.sel_indices().len() == 1
                && self.sel_index().is_some_and(|i| {
                    let s = &self.ed.doc.shapes[i];
                    s.params.kind.unwrap_or(Kind::Fill) == Kind::Fill
                })
                && !self.dock.collapsed(lead)
            {
                let all = (self.dock_ui.natural[lead.index()] + PANEL_EDGE).ceil() + 1.0;
                if all > PANEL_MIN_H {
                    self.dock_ui.stitch_fill_h[rows_shown] = Some(all);
                }
            }
            self.panel_edge(ui, lead, id, r, set, fixed);
        }
    }

    /// The bottom edge of a docked panel (`lead`'s group, `front` showing,
    /// drawn in `r`): drag it for the panel's height, double-click it to
    /// have the panel as tall as what's in it again (the Stitch panel, as
    /// tall as it is to begin with). `fixed`: it's held at its height,
    /// whatever's in it. (After VectorCraft's
    /// dividers between docked panels; here the dock scrolls as a whole,
    /// so the panels below move rather than give way.)
    fn panel_edge(
        &mut self,
        ui: &mut egui::Ui,
        lead: PanelId,
        front: PanelId,
        r: Rect,
        set: Option<f32>,
        fixed: bool,
    ) {
        let k = lead.index();
        let open = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            body_id(lead),
            !self.dock.collapsed(lead),
        )
        .openness(ui.ctx());
        if self.dock.collapsed(lead) || open < 1.0 || self.dock_ui.drag.is_some() {
            return;
        }
        let body_h = r.height() - HEADER_H;
        // (A list is as tall as it's made; anything else, no taller than
        // what's in it.)
        let list = matches!(front, PanelId::Objects | PanelId::Sequence);
        if set.is_none() || list {
            self.dock_ui.natural[k] = body_h;
        }
        // (Within the panel's margins, as what's in it is.)
        let bar = Rect::from_x_y_ranges(
            r.shrink2(Vec2::new(theme::space::M, 0.0)).x_range(),
            (r.bottom() - PANEL_EDGE)..=r.bottom(),
        );
        let resp = ui.interact(
            bar,
            ui.make_persistent_id(("panel-height", lead)),
            Sense::click_and_drag(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Splitter,
                true,
                tr!("{panel} panel height", panel = tr(front.title())),
            )
        });
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            ui.painter().hline(
                r.x_range(),
                r.bottom() - 1.0,
                Stroke::new(2.0, pal_ui(ui).accent),
            );
        }
        if resp.drag_started() {
            self.dock_ui.height_drag = Some((lead, body_h, self.dock.heights[k]));
        }
        if let Some((whose, from, was)) = self.dock_ui.height_drag
            && whose == lead
        {
            if resp.dragged() {
                let moved = ui.input(|i| {
                    i.pointer
                        .press_origin()
                        .zip(i.pointer.interact_pos())
                        .map_or(0.0, |(a, b)| b.y - a.y)
                });
                let want = from + moved;
                // Near all of what's in it, it takes all of it, rather
                // than scroll for the sake of a few points: a list at
                // that height, anything else fitted again (and so
                // growing with what's in it).
                // (The Stitch panel, held at one height: any height, as
                // a list has, with all of what's in it now to snap to.)
                self.dock.heights[k] = if list || fixed {
                    let full = if list {
                        // (Of the list in front: Layers', or the Sequence's.)
                        let of = usize::from(front == PanelId::Sequence);
                        self.dock_ui.layers_rows_h[of] + self.dock_ui.layers_overhead[of]
                    } else {
                        self.dock_ui.natural[k] + PANEL_EDGE
                    };
                    let most = self.dock_ui.column_h.iter().copied().fold(0.0, f32::max);
                    Some(if (want - full).abs() <= PANEL_SNAP {
                        full
                    } else {
                        want.clamp(PANEL_MIN_H, most.max(PANEL_MIN_H))
                    })
                } else if want >= self.dock_ui.natural[k] - PANEL_SNAP {
                    // (The Stitch panel with no settings in it: a height
                    // that's for when it has them, as it was.)
                    was.filter(|h| front == PanelId::Stitch && *h + 1.0 >= self.dock_ui.natural[k])
                } else {
                    Some(want.max(PANEL_MIN_H))
                };
            } else {
                self.dock_ui.height_drag = None;
            }
        }
        if resp.double_clicked() {
            self.dock.heights[k] = None;
        }
        resp.on_hover_text(tr("Drag to set this panel's height; double-click to fit what's in it"));
    }

    /// A dock: its panels in a column, or (collapsed) a strip of icons.
    pub fn dock_column(&mut self, ui: &mut egui::Ui, side: Place) {
        let p = pal_ui(ui);
        self.dock_ui.columns[side.side()] = Some(ui.max_rect());
        self.dock_ui.column_h[side.side()] = ui.max_rect().height();
        let ids = self.panels_in(side);
        if self.dock_iconic(side) {
            // A header-high bar over the icons holding » / « (expand), level
            // with the headers beside it.
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
            ui.painter().rect_filled(bar, 0.0, p.header);
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                Stroke::new(1.0, p.separator),
            );
            let b = Rect::from_center_size(bar.center(), Vec2::new(22.0, 20.0));
            let resp = ui.interact(
                b,
                ui.make_persistent_id(("dock-expand", side.side())),
                Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Expand Panels"))
            });
            if resp.hovered() {
                ui.painter().rect_filled(b, 4.0, p.hover);
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(b.center(), Vec2::splat(10.0)),
                if side == Place::Left {
                    Icon::ChevronsRight
                } else {
                    Icon::ChevronsLeft
                },
                if resp.hovered() { p.text } else { p.secondary },
            );
            if resp.on_hover_text(tr("Expand the panels")).clicked() {
                self.dock.iconic[side.side()] = false;
                self.dock_ui.flyout = None;
            }
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = theme::space::XS;
                ui.add_space(theme::space::S);
                for of in self.icons_in(side) {
                    let id = of[0];
                    let lead = self.dock.lead_of(id);
                    let on = self.dock_ui.flyout.is_some_and(|f| of.contains(&f));
                    let name = of.iter().map(|q| tr(q.title())).collect::<Vec<_>>().join(" · ");
                    // Click for the flyout; drag to move the panel elsewhere.
                    let (rect, r) =
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click_and_drag());
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, &name)
                    });
                    let bg = if on {
                        Some(crate::theme::selected_bg(p))
                    } else if r.is_pointer_button_down_on() {
                        Some(p.pressed)
                    } else if r.hovered() {
                        Some(p.hover)
                    } else {
                        None
                    };
                    if let Some(bg) = bg {
                        ui.painter().rect_filled(rect, 6.0, bg);
                    }
                    // (As the tool strip's buttons draw theirs: `icon_button`.)
                    icons::paint(
                        ui.painter(),
                        rect.shrink(rect.width() * 0.22),
                        id.icon(),
                        if on { p.accent } else { p.secondary },
                    );
                    if of.contains(&PanelId::Agent) {
                        self.agent_drop_icon(ui, rect);
                    }
                    // (For each of its panels: a flyout opens beside its own.)
                    self.dock_ui.drawn.extend(of.iter().map(|&q| (side, q, rect)));
                    if r.drag_started_by(egui::PointerButton::Primary)
                        && let Some(at) = ui.input(|i| i.pointer.press_origin())
                    {
                        // (Two panels' icon takes them both, with their group.)
                        let whole = of.len() > 1;
                        self.begin_panel_drag(if whole { lead } else { id }, rect, at, whole);
                    }
                    if r.on_hover_text(&name).clicked() {
                        // A tab opens with its group, itself in front (of
                        // two with one icon, the one that was last).
                        let front = self.dock.active[lead.index()]
                            .filter(|a| of.contains(a))
                            .unwrap_or(id);
                        self.dock_ui.flyout = if on { None } else { Some(front) };
                        self.dock.active[lead.index()] = Some(front);
                    }
                }
            });
            return;
        }
        // The Agent's group sits at the bottom of the dock, the rest above
        // it (scrolling on their own), a divider between to share the height.
        let pinned = ids
            .iter()
            .copied()
            .find(|&l| self.group_shown(l).contains(&PanelId::Agent));
        let rest: Vec<PanelId> = ids.iter().copied().filter(|&l| Some(l) != pinned).collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = ui.available_height();
        const DIVIDER: f32 = 7.0;
        let mut top_h = total;
        let mut block = None;
        if let Some(lead) = pinned {
            let full = if rest.is_empty() {
                total
            } else {
                (total * self.dock.agent_share)
                    .clamp(200.0_f32.min(total), (total - 120.0).max(200.0))
            };
            // Collapsing it gives the others the room back, smoothly.
            let open = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                body_id(lead),
                !self.dock.collapsed(lead),
            )
            .openness(ui.ctx());
            let h = HEADER_H + (full - HEADER_H) * open;
            if !rest.is_empty() {
                top_h = (total - h - DIVIDER).max(0.0);
            }
            block = Some((lead, full));
        }
        if !rest.is_empty() || pinned.is_none() {
            egui::ScrollArea::vertical()
                .id_salt(("dock", side.side()))
                .auto_shrink([false, false])
                .max_height(top_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for id in rest {
                        self.show_panel(ui, id, side);
                    }
                    if self.dock_ui.drag.is_some() {
                        // Room to drop at the end of the column.
                        ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 60.0),
                            Sense::hover(),
                        );
                    }
                });
            if let Some((lead, _)) = block {
                // The divider: drag it to give the Agent more or less room.
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), DIVIDER), Sense::drag());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Splitter, true, tr("Agent panel divider"))
                });
                let on = resp.hovered() || resp.dragged();
                if on && !self.dock.collapsed(lead) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                ui.painter().hline(
                    r.x_range(),
                    r.center().y,
                    Stroke::new(
                        if on { 2.0 } else { 1.0 },
                        if on { p.accent } else { p.separator },
                    ),
                );
                if resp.dragged() && !self.dock.collapsed(lead) && total > 0.0 {
                    let share = self.dock.agent_share - resp.drag_delta().y / total;
                    self.dock.agent_share = share.clamp(0.15, 0.95);
                }
            }
        }
        if let Some((lead, full)) = block {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.dock_ui.pinned_h = Some(full);
            self.show_panel(ui, lead, side);
            self.dock_ui.pinned_h = None;
        }
        // (Nothing in the dock to carry it: an empty dock mid-drag.)
    }

    /// Panels outside the docks: floating ones, and the flyout from an icon strip.
    pub fn floating_panels(&mut self, ctx: &egui::Context) {
        // (How many wait in the corner so far: each a step from the last.)
        let mut cornered = 0.0;
        for id in self.panels_in(Place::Float) {
            let canvas = if self.ws.canvas_rect.is_positive() {
                self.ws.canvas_rect
            } else {
                ctx.content_rect()
            };
            let mut at = self.dock.float_at[id.index()];
            if !at.is_finite() {
                // In the canvas's lower left, a little in from its edges.
                // (A second one there steps up and across, so neither
                // hides the other's header.)
                at = canvas.left_bottom()
                    + Vec2::new(theme::space::M, -theme::space::M)
                    + Vec2::new(24.0, -(HEADER_H + 4.0)) * cornered;
                cornered += 1.0;
            }
            // Never down over the bar under the canvas (the player).
            let within = Rect::from_min_max(
                ctx.content_rect().min,
                Pos2::new(ctx.content_rect().right(), canvas.bottom()),
            );
            // (By its bottom: collapsed, its header stays where it ended.)
            egui::Area::new(egui::Id::unique(("float-panel", id.index())))
                .order(egui::Order::Middle)
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(at)
                .constrain_to(within)
                .show(ctx, |ui| {
                    let frame = egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::ZERO)
                        .corner_radius(8)
                        .show(ui, |ui| {
                            ui.set_width(self.window_w(id));
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // Its body scrolls under its header, short of
                            // the window's top (it's placed by its bottom). (Not the Agent's: its
                            // conversation scrolls on its own.)
                            if !self.group_shown(id).contains(&PanelId::Agent) {
                                let room = (at.y - ctx.content_rect().top() - 24.0)
                                    .max(HEADER_H + 120.0);
                                // (All of it, not last frame's size: see the
                                // flyout's.)
                                ui.set_max_height(room);
                                self.dock_ui.body_max = Some(room - HEADER_H);
                            }
                            // (The Agent's own height, never more than the
                            // window has above its bottom: a height set in
                            // a bigger window would put its header, and the
                            // edge that resizes it, off the top.)
                            self.dock_ui.window_max =
                                Some((at.y - ctx.content_rect().top() - 8.0).max(AGENT_FLOAT_MIN));
                            self.dock_ui.in_window = true;
                            self.show_panel(ui, id, Place::Float);
                            self.dock_ui.in_window = false;
                            self.dock_ui.body_max = None;
                            self.dock_ui.window_max = None;
                        })
                        .response
                        .rect;
                    // The Agent's top edge takes hold to make it taller or
                    // shorter (it's placed by its bottom, which stays put).
                    let lead = self.dock.lead_of(id);
                    if self.group_shown(id).contains(&PanelId::Agent)
                        && !self.dock.collapsed[lead.index()]
                    {
                        let grab = grab_radius(ui.ctx(), 3.0);
                        let edge = Rect::from_x_y_ranges(
                            frame.x_range().shrink(10.0),
                            egui::Rangef::new(frame.top() - grab, frame.top() + grab),
                        );
                        let r = ui.interact(edge, egui::Id::unique("agent-float-height"), Sense::drag());
                        if r.hovered() || r.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                        }
                        if r.dragged() {
                            let room = (frame.bottom() - ctx.content_rect().top() - 8.0)
                                .max(AGENT_FLOAT_MIN);
                            self.dock.agent_float_h = (self.dock.agent_float_h
                                - r.drag_delta().y)
                                .clamp(AGENT_FLOAT_MIN, room);
                        }
                    }
                });
        }
        // The flyout beside an icon strip.
        let Some(id) = self.dock_ui.flyout else {
            return;
        };
        let place = self.dock.place_of(id);
        let side_iconic = place != Place::Float && self.dock_iconic(place);
        let anchor = self
            .dock_ui
            .drawn
            .iter()
            .find(|(pl, p, _)| *p == id && *pl == place)
            .map(|x| x.2);
        let (Some(anchor), true) = (anchor, side_iconic) else {
            self.dock_ui.flyout = None;
            return;
        };
        let (pivot, pos) = match place {
            Place::Left => (
                egui::Align2::LEFT_TOP,
                Pos2::new(anchor.right() + theme::space::S, anchor.top()),
            ),
            _ => (
                egui::Align2::RIGHT_TOP,
                Pos2::new(anchor.left() - theme::space::S, anchor.top()),
            ),
        };
        let max_h = (ctx.content_rect().bottom() - pos.y - 40.0).max(200.0);
        let area = egui::Area::new(egui::Id::unique("panel-flyout"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::ZERO)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_width(self.window_w(id));
                        // All the height it may take, not just last frame's
                        // (an area's room is the size it was): it shrinks to
                        // what's in it, and grows when that does, as a panel
                        // opened in it.
                        ui.set_max_height(max_h);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // Its header stays put; the body scrolls under it.
                        self.dock_ui.body_max = Some(max_h - HEADER_H);
                        self.dock_ui.window_max = Some(max_h);
                        self.dock_ui.in_window = true;
                        self.show_panel(ui, id, place);
                        self.dock_ui.in_window = false;
                        self.dock_ui.body_max = None;
                        self.dock_ui.window_max = None;
                    });
            });
        // A click elsewhere closes it (not one in its own menus). Not the
        // Agent while it waits for a sign-in: coming back from the browser
        // with the code is a click in the window, and closing it would take
        // the field for the code away.
        let lead = self.dock.lead_of(id);
        let group = self.group_shown(lead);
        let shown = if group.len() > 1 {
            self.dock.active[lead.index()]
                .filter(|a| group.contains(a))
                .unwrap_or(group[0])
        } else {
            group.first().copied().unwrap_or(id)
        };
        let signing_in = shown == PanelId::Agent
            && matches!(self.agent.setup.step, crate::agent_setup::Step::SigningIn(_));
        let outside = !signing_in && ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
        });
        if outside && !egui::Popup::is_any_open(ctx) {
            self.dock_ui.flyout = None;
        }
    }

    /// Where a dragged panel would land if dropped at `pos`: on another
    /// panel's header (into its tab group), in a dock before a panel, or
    /// floating.
    fn drop_target(&self, pos: Pos2, d: PanelDrag) -> DropAt {
        let own = if d.whole {
            self.dock.lead_of(d.id)
        } else {
            d.id
        };
        // (A panel floating on its own follows the pointer: its own header
        // is always under it, and says nothing about where it's going.)
        let floating = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(self.dock.lead_of(d.id)).len() == 1);
        // Another panel's header (an icon in a strip counts as one): into
        // its group. Its own group's header leaves things as they are.
        for (_, lead, r) in &self.dock_ui.drawn {
            if floating && self.dock.lead_of(*lead) == own {
                continue;
            }
            let header = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(26.0)));
            // Its top edge inserts above it instead (an icon has no edge).
            let edge = if r.height() > 30.0 { 7.0 } else { 0.0 };
            if header.contains(pos) && pos.y > header.top() + edge {
                return DropAt::Tab(self.dock.lead_of(*lead));
            }
        }
        for side in [Place::Left, Place::Right] {
            // (A floating panel docks from that edge of the window, not
            // wherever it's moved over a dock: see `offered`.)
            if floating && !self.dock_ui.offered[side.side()] {
                continue;
            }
            let over = self.dock_ui.columns[side.side()].is_some_and(|r| {
                r.contains(pos) || (floating && self.floating_rect(pos, d).is_some_and(|f| f.intersects(r)))
            });
            if over {
                let before = self
                    .dock_ui
                    .drawn
                    .iter()
                    .filter(|(pl, p, _)| *pl == side && *p != own)
                    .find(|(_, _, r)| pos.y < r.center().y)
                    .map(|x| x.1);
                return DropAt::Dock(side, before);
            }
        }
        DropAt::Float
    }

    /// Where a panel floating on its own is while it's dragged with the
    /// pointer at `pos` (it follows the pointer). None for one that isn't.
    fn floating_rect(&self, pos: Pos2, d: PanelDrag) -> Option<Rect> {
        let own = self.dock.lead_of(d.id);
        let alone = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(own).len() == 1);
        if !alone {
            return None;
        }
        let (_, _, r) = self
            .dock_ui
            .drawn
            .iter()
            .find(|(pl, p, _)| *pl == Place::Float && self.dock.lead_of(*p) == own)?;
        Some(Rect::from_min_size(pos - d.grab, r.size()))
    }

    /// Start dragging a panel by its header.
    fn begin_panel_drag(&mut self, id: PanelId, header: Rect, pointer: Pos2, whole: bool) {
        self.dock_ui.drag = Some(PanelDrag {
            id,
            grab: pointer - header.min,
            whole,
        });
        self.dock_ui.flyout = None;
    }

    /// Feedback while a panel is dragged, and the drop. Call after the
    /// panels are drawn.
    pub fn panel_drag(&mut self, ctx: &egui::Context) {
        self.dock_ui.taught.clear();
        if self.teach.is_open() || self.teach.look.is_some() {
            self.dock_ui.taught.extend(self.dock_ui.drawn.iter().map(|x| (x.1, x.2)));
            self.dock_ui.taught_columns = self.dock_ui.columns;
        }
        // Each frame starts with a fresh record of where panels were drawn.
        let Some(d) = self.dock_ui.drag else {
            self.dock_ui.drawn.clear();
            self.dock_ui.columns = [None, None];
            return;
        };
        let (pos, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let Some(pos) = pos else {
            self.dock_ui.drag = None;
            self.dock_ui.offered = [false; 2];
            return;
        };
        // An empty dock opens only at the window's edge, not wherever the
        // panel goes: a floating panel can be moved anywhere over the
        // canvas without the dock opening under it.
        // A floating panel's own edge counts too: over the tool strip, or
        // at the window's right side (the pointer is mid-header, far in).
        let window = ctx.content_rect();
        let panel = self.floating_rect(pos, d);
        for side in [Place::Left, Place::Right] {
            let tools = crate::chrome::bars(&ctx).tools;
            let at_edge = match side {
                Place::Left => {
                    pos.x < window.left() + tools + DOCK_EDGE
                        || panel.is_some_and(|r| r.left() < window.left() + tools)
                }
                _ => {
                    pos.x > window.right() - DOCK_EDGE
                        || panel.is_some_and(|r| r.right() > window.right())
                }
            };
            let inside = self.dock_ui.columns[side.side()].is_some_and(|r| {
                r.contains(pos) || panel.is_some_and(|f| f.intersects(r))
            });
            let k = side.side();
            self.dock_ui.offered[k] = at_edge || (self.dock_ui.offered[k] && inside);
        }
        let target = self.drop_target(pos, d);
        let pal = crate::theme::pal(ctx);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("panel-drag"),
        ));
        // Whether the dragged panel floats on its own already (it then just
        // follows the pointer).
        let floats_alone = self.dock.place_of(d.id) == Place::Float
            && (d.whole || self.dock.members(self.dock.lead_of(d.id)).len() == 1);
        match target {
            DropAt::Float => {
                if floats_alone {
                    let lead = self.dock.lead_of(d.id);
                    self.dock.float_at[lead.index()] = self
                        .floating_rect(pos, d)
                        .map_or(pos - d.grab, |r| r.left_bottom());
                } else {
                    let r = Rect::from_min_size(pos - d.grab, Vec2::new(self.window_w(d.id), 26.0));
                    painter.rect_filled(r, 6.0, pal.accent.gamma_multiply(0.25));
                    painter.rect_stroke(
                        r,
                        6.0,
                        Stroke::new(1.0, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        r.left_center() + Vec2::new(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        tr(d.id.title()),
                        egui::FontId::proportional(12.0),
                        pal.text,
                    );
                }
            }
            DropAt::Tab(lead) => {
                // The header it would join, outlined.
                if lead != self.dock.lead_of(d.id)
                    && let Some((_, _, r)) = self.dock_ui.drawn.iter().find(|x| x.1 == lead)
                {
                    let header =
                        Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(26.0)));
                    painter.rect_filled(header, 4.0, pal.accent.gamma_multiply(0.2));
                    painter.rect_stroke(
                        header,
                        4.0,
                        Stroke::new(2.0, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            DropAt::Dock(side, before) => {
                let own = self.dock.lead_of(d.id);
                let col = self.dock_ui.columns[side.side()].unwrap_or(Rect::NOTHING);
                let y = match before {
                    Some(b) => self
                        .dock_ui
                        .drawn
                        .iter()
                        .find(|x| x.0 == side && x.1 == b)
                        .map(|x| x.2.top())
                        .unwrap_or(col.top()),
                    None => self
                        .dock_ui
                        .drawn
                        .iter()
                        .filter(|x| x.0 == side && x.1 != own)
                        .map(|x| x.2.bottom())
                        .fold(col.top() + 20.0, f32::max),
                };
                painter.line_segment(
                    [
                        Pos2::new(col.left() + 4.0, y),
                        Pos2::new(col.right() - 4.0, y),
                    ],
                    Stroke::new(3.0, pal.accent),
                );
            }
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if !down {
            self.dock_ui.drag = None;
            self.dock_ui.offered = [false; 2];
            match target {
                DropAt::Tab(lead) => {
                    if lead != self.dock.lead_of(d.id) {
                        if !d.whole {
                            self.dock.separate(d.id);
                        }
                        self.dock.join_tab(d.id, lead);
                    }
                }
                DropAt::Float if floats_alone => {}
                DropAt::Float => {
                    if !d.whole {
                        self.dock.separate(d.id);
                    }
                    // (As tall as it was in the dock: its top where it's
                    // dropped.)
                    let h = self
                        .dock_ui
                        .drawn
                        .iter()
                        .find(|x| x.1 == d.id)
                        .map_or(HEADER_H, |x| x.2.height());
                    self.dock.float_at[d.id.index()] = pos - d.grab + Vec2::new(0.0, h);
                    self.dock.move_panel(d.id, Place::Float, None);
                }
                DropAt::Dock(side, before) => {
                    if !d.whole {
                        self.dock.separate(d.id);
                    }
                    self.dock.move_panel(d.id, side, before);
                }
            }
        }
        ctx.request_repaint();
        self.dock_ui.drawn.clear();
        self.dock_ui.columns = [None, None];
    }

    /// The Layers list as a tree: groups (open or closed) and their objects,
    /// what's on top first (as Illustrator's Layers, and VectorCraft's): the
    /// list reads as the stack does, so the last layer sewn is the first row
    /// and the background the last. Or, with the panel menu's List in Sewing Order,
    /// the other way up: what's sewn first is first. Layers aren't groups
    /// (see `svg::layer_ids`), and a group of one object is listed as the
    /// object.
    fn object_rows(&self) -> Vec<ObjRow> {
        if self.dock_ui.in_sequence {
            return self.sequence_rows();
        }
        let n = self.ed.doc.shapes.len();
        let mut members: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, s) in self.ed.doc.shapes.iter().enumerate() {
            for g in &s.groups {
                members.entry(g.as_str()).or_default().push(i);
            }
        }
        let mut rows = Vec::new();
        let mut stack: Vec<String> = Vec::new();
        // The row of each group on the stack (None: not shown).
        let mut open: Vec<Option<usize>> = Vec::new();
        // Whether each is open (its layers listed under it).
        let mut wide: Vec<bool> = Vec::new();
        let sewn = self.dock.layers_sewing_order;
        for i in (0..n).map(|k| if sewn { k } else { n - 1 - k }) {
            // A group of one (a shape and its outline are one) is shown as
            // just its object.
            let gs: Vec<&String> = self.ed.doc.shapes[i]
                .groups
                .iter()
                .filter(|g| !crate::layout::one_thing(&self.ed.doc.shapes, &members[g.as_str()]))
                .collect();
            let mut k = 0;
            while k < stack.len() && k < gs.len() && stack[k] == *gs[k] {
                k += 1;
            }
            stack.truncate(k);
            open.truncate(k);
            wide.truncate(k);
            for g in &gs[k..] {
                // (Open or shut row by row: a group listed in runs has
                // each of them as it was left.)
                let is_open = self.run_open(g, i);
                if wide.iter().all(|&w| w) {
                    open.push(Some(rows.len()));
                    rows.push(ObjRow::Group {
                        id: (*g).clone(),
                        depth: stack.len(),
                        members: members[g.as_str()].clone(),
                        part: Vec::new(),
                        open: is_open,
                        within: stack.last().cloned(),
                        block: None,
                    });
                } else {
                    open.push(None);
                }
                stack.push((*g).clone());
                wide.push(is_open);
            }
            // (Under each group row it's within, shown or not.)
            for &row in open.iter().flatten() {
                if let ObjRow::Group { part, .. } = &mut rows[row] {
                    part.push(i);
                }
            }
            if wide.iter().all(|&w| w) {
                rows.push(ObjRow::Item {
                    i,
                    depth: stack.len(),
                    within: stack.last().cloned(),
                    drop: None,
                });
                self.push_letters(&mut rows, i, stack.len() + 1);
            }
        }
        rows
    }

    /// The letters of text `i`, if its row is open, as rows under it.
    fn push_letters(&self, rows: &mut Vec<ObjRow>, i: usize, depth: usize) {
        let Some(uid) = self.ed.doc.shapes.get(i).map(|s| s.uid) else {
            return;
        };
        if !self.dock_ui.open_texts.contains(&uid) {
            return;
        }
        if let Some((_, visits)) = self.dock_ui.letters.get(&uid) {
            rows.extend(visits.iter().map(|v| ObjRow::Letter { i, depth, visit: v.clone() }));
        }
    }

    /// The letters of each open text in the order they're sewn, with how
    /// the thread leaves each: worked out once for each plan (it reads
    /// every stitch of the text), for the texts that are open.
    fn refresh_letters(&mut self) {
        // (For a screenshot: every text's letters listed.)
        if std::mem::take(&mut self.dock_ui.peek_letters) {
            for i in 0..self.ed.doc.shapes.len() {
                if self.ed.doc.is_lettering(i) {
                    self.dock_ui.open_texts.insert(self.ed.doc.shapes[i].uid);
                }
            }
        }
        let open: Vec<usize> = self.dock_ui.open_texts.iter().copied().collect();
        if open.is_empty() {
            self.dock_ui.letters.clear();
            return;
        }
        self.dock_ui.letters.retain(|uid, _| open.contains(uid));
        if !self.ed.sequence_planned() {
            return;
        }
        for uid in open {
            if self.dock_ui.letters.get(&uid).is_some_and(|l| l.0 == self.ed.replans) {
                continue;
            }
            let Some(i) = self.ed.doc.shapes.iter().position(|s| s.uid == uid) else {
                self.dock_ui.open_texts.remove(&uid);
                continue;
            };
            let visits = self.letter_visits(i);
            self.dock_ui.letters.insert(uid, (self.ed.replans, std::rc::Rc::new(visits)));
        }
    }

    /// Text `i`'s sewing, letter by letter: each stretch of its stitches
    /// that's in one glyph, in the order sewn, and whether the thread is
    /// cut, sewn on or carried from it to the next. (A stitch or two in
    /// another letter's space on the way past isn't a stretch.)
    pub(crate) fn letter_visits(&self, i: usize) -> Vec<LetterVisit> {
        let marks = self.ed.doc.letter_places(i, &[]);
        if marks.is_empty() {
            return Vec::new();
        }
        let text: Vec<char> = self.ed.doc.lettering(i).map(|s| s.text.chars().collect()).unwrap_or_default();
        let boxes = self.ed.doc.glyph_boxes(i);
        let label = |g: usize| -> String {
            boxes
                .get(g)
                .and_then(|b| text.get(b.chars.clone()))
                .map(|c| c.iter().collect::<String>())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("{}", g + 1))
        };
        let d = &self.ed.design;
        let mut out: Vec<LetterVisit> = Vec::new();
        // The glyph being sewn, and how many stitches of it so far.
        let mut cur: Option<(usize, usize)> = None;
        let close = |cur: &mut Option<(usize, usize)>, after: LetterAfter, out: &mut Vec<LetterVisit>| {
            if let Some((g, _)) = cur.take() {
                match out.last_mut() {
                    // (Back in the letter it was in: the same stretch.)
                    Some(last) if last.glyph == g && last.after == LetterAfter::Sewn => last.after = after,
                    _ => out.push(LetterVisit { glyph: g, label: label(g), after }),
                }
            }
        };
        for (b, runs) in d.stitch_shapes.iter().enumerate() {
            for (r, spans) in runs.iter().enumerate() {
                let Some(run) = d.blocks.get(b).and_then(|blk| blk.runs.get(r)) else {
                    continue;
                };
                // (Begun without the text's stitches before it in this
                // block: the run's own cut, or its jump.)
                if cur.is_some() && spans.first().is_some_and(|s| s.1 == i) {
                    let how = if r == 0 || run.trim_before {
                        LetterAfter::Cut
                    } else {
                        LetterAfter::Jump
                    };
                    close(&mut cur, how, &mut out);
                }
                for (k, &(from, shape)) in spans.iter().enumerate() {
                    if shape != i {
                        continue;
                    }
                    let to = spans.get(k + 1).map_or(run.pts.len(), |s| s.0).min(run.pts.len());
                    for &q in run.pts.get(from..to).unwrap_or(&[]) {
                        let Some(g) = zigzag::design::letter_at(&marks, q) else {
                            continue;
                        };
                        match &mut cur {
                            Some((at, n)) if *at == g => *n += 1,
                            // (Passing through: not a stretch of its own.)
                            Some((at, n)) if *n < 3 => (*at, *n) = (g, 1),
                            Some(_) => {
                                close(&mut cur, LetterAfter::Sewn, &mut out);
                                cur = Some((g, 1));
                            }
                            None => cur = Some((g, 1)),
                        }
                    }
                }
            }
        }
        close(&mut cur, LetterAfter::End, &mut out);
        out
    }

    /// The Layers list lists what's sewn first at the top: the Sequence
    /// view, or the panel menu's List in Sewing Order.
    pub(crate) fn layers_sewn(&self) -> bool {
        self.dock_ui.in_sequence || self.dock.layers_sewing_order
    }

    /// The Sequence view's rows: a bar for each color block, and under it
    /// (while it's open) the objects it sews. (From the blocks worked out
    /// for this frame: see [`Self::objects_body`].)
    fn sequence_rows(&self) -> Vec<ObjRow> {
        let n = self.ed.doc.shapes.len();
        let runs = &self.dock_ui.seq_runs;
        let mut rows = Vec::new();
        // An appliqué's steps in one thread are under one bar, numbered as a
        // whole appliqué's is (1–4), rather than the same thread again for
        // each step: the stops between them are marked on their rows.
        let steps = |r: &SeqRun| {
            r.at.is_some() && r.members.iter().all(|&i| self.ed.doc.shapes[i].params.step.is_some())
        };
        let mut bars: Vec<SeqRun> = Vec::with_capacity(runs.len());
        for run in runs {
            match bars.last_mut() {
                Some(b) if run.stop && b.color == run.color && steps(b) && steps(run) => {
                    b.at = b.at.zip(run.at).map(|((a, _), (_, z))| (a, z));
                    b.members.extend(&run.members);
                }
                _ => bars.push(run.clone()),
            }
        }
        for (k, run) in bars.iter().enumerate() {
            let members = &run.members;
            let id = self.ed.doc.shapes[members[0]].uid.to_string();
            let open = !self.dock_ui.closed_blocks.contains(&id);
            // What's listed after the block: the next one's first object.
            let after = bars.get(k + 1).map_or(n, |r| r.members[0]);
            rows.push(ObjRow::Group {
                id,
                depth: 0,
                members: members.clone(),
                part: members.clone(),
                open,
                within: None,
                block: Some(Bar {
                    at: run.at,
                    color: run.color.or(run.hid),
                    stop: run.stop,
                    hid: run.hid.is_some(),
                    first: members[0],
                    after,
                }),
            });
            if open {
                for (j, &i) in members.iter().enumerate() {
                    let below = members.get(j + 1).copied().unwrap_or(after);
                    rows.push(ObjRow::Item {
                        i,
                        depth: 1,
                        within: None,
                        drop: Some((i, below)),
                    });
                    self.push_letters(&mut rows, i, 2);
                }
            }
        }
        rows
    }

    /// A bar's name: the machine's number for its block and its thread
    /// (for an object that sews several, the numbers and the threads).
    /// `short`: without the threads' own numbers.
    fn bar_name(&self, bar: &Bar, short: bool) -> String {
        let thread = |c: [u8; 3]| match self.ed.doc.file_thread(c) {
            Some(t) if short && !t.name.is_empty() => t.name.clone(),
            Some(_) => self.thread_title(c),
            None => {
                let (_, name, number) = crate::threads::named(self.brand, c);
                crate::threads::label(name, number.filter(|_| !short))
            }
        };
        let (Some((a, b)), Some(c)) = (bar.at, bar.color) else {
            // (A hidden block is its thread's still.)
            return match bar.color.filter(|_| bar.hid) {
                Some(c) => thread(c),
                None => tr("Not sewn").to_string(),
            };
        };
        if b > a
            && let Some(blocks) = self.ed.design.blocks.get(a - 1..b)
        {
            let mut names: Vec<String> = blocks.iter().map(|k| thread(k.color)).collect();
            names.dedup();
            return format!("{a}–{b}  {}", names.join(" + "));
        }
        let name = thread(c);
        if bar.stop {
            format!("{a}  {}", tr!("{thread} · stop", thread = name))
        } else {
            format!("{a}  {name}")
        }
    }

    /// Sew the selected objects one after another in the order they were
    /// selected (Wilcom's Sequence by Selects), where the first of them
    /// to be sewn is now.
    pub(crate) fn sequence_by_selection(&mut self) {
        let sel = self.sel_indices();
        if sel.len() < 2 {
            return;
        }
        let blocks = self.sequence_blocks();
        let listed: Vec<usize> = blocks.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        let mut now: Vec<usize> = Vec::with_capacity(listed.len());
        let mut placed = false;
        for &i in &listed {
            if !sel.contains(&i) {
                now.push(i);
            } else if !std::mem::replace(&mut placed, true) {
                now.extend(&sel);
            }
        }
        if !self.sequence_apply(&blocks, now, &sel) {
            self.ws.status = tr("Already sewn in the order selected.").to_string();
        }
    }

    /// The Sequence view's color blocks all closed over their objects (the
    /// colors alone, as Hatch's color list), or all open.
    pub(crate) fn sequence_fold(&mut self, close: bool) {
        self.dock_ui.closed_blocks.clear();
        if close {
            for (_, v) in self.sequence_blocks() {
                let id = self.ed.doc.shapes[v[0]].uid.to_string();
                self.dock_ui.closed_blocks.insert(id);
            }
        }
    }

    /// Show All and Hide All, in the Layers and Sequence menus: every
    /// object and image in the design at once.
    fn visibility_menu_items(&mut self, ui: &mut egui::Ui) {
        let any_hidden = self.ed.doc.shapes.iter().any(|s| s.params.hidden())
            || self.image_placements().iter().any(|i| i.hidden);
        let any_shown = self.ed.doc.shapes.iter().any(|s| !s.params.hidden())
            || self.image_placements().iter().any(|i| !i.hidden);
        let mut hide = None;
        if ui.add_enabled(any_hidden, egui::Button::new(tr("Show All"))).clicked() {
            hide = Some(false);
        }
        if ui.add_enabled(any_shown, egui::Button::new(tr("Hide All"))).clicked() {
            hide = Some(true);
        }
        if let Some(on) = hide {
            self.flag_all(Flag::Hide, on);
            ui.close();
        }
    }

    /// The Sequence panel's commands (its menu, and under a row's).
    fn sequence_menu_items(&mut self, ui: &mut egui::Ui) {
        let n = self.sel_indices().len();
        let fixed = self.ed.doc.settings.hat_order;
        let mut act = None;
        ui.add_enabled_ui(n > 0 && !fixed, |ui| {
            if ui
                .button(tr("Back 1 Color"))
                .on_hover_text(tr("Sew the selection one color block earlier"))
                .clicked()
            {
                act = Some(0);
            }
            if ui
                .button(tr("Forward 1 Color"))
                .on_hover_text(tr("Sew the selection one color block later"))
                .clicked()
            {
                act = Some(1);
            }
        });
        ui.add_enabled_ui(n > 1 && !fixed, |ui| {
            if ui
                .button(tr("Sequence by Selection"))
                .on_hover_text(tr(
                    "Sew the selected layers one after another, in the order you selected them",
                ))
                .clicked()
            {
                act = Some(2);
            }
        });
        match act {
            Some(0) => self.sequence_step_color(-1),
            Some(1) => self.sequence_step_color(1),
            Some(2) => self.sequence_by_selection(),
            _ => return,
        }
        ui.close();
    }

    /// The selected layer one place earlier or later in the Sequence view.
    fn sequence_step(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        let Some(i) = self.sel_index() else { return };
        let n = self.ed.doc.shapes.len();
        let listed: Vec<usize> = self
            .sequence_blocks()
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .collect();
        let Some(k) = listed.iter().position(|&x| x == i) else {
            return;
        };
        // Earlier: before the one before it. Later: before the one two on.
        let before = if delta < 0 {
            match k.checked_sub(1) {
                Some(j) => listed[j],
                None => return,
            }
        } else if k + 1 >= listed.len() {
            return;
        } else {
            listed.get(k + 2).copied().unwrap_or(n)
        };
        self.sequence_move(&[i], before);
    }

    /// Back to the shortest way round: nothing is kept where it was put.
    pub(crate) fn sequence_reset(&mut self) {
        if !self.ed.doc.shapes.iter().any(|s| s.params.keep.is_some()) {
            return;
        }
        let _ = self.structural(|d| {
            for s in &mut d.shapes {
                s.params.keep = None;
            }
            Ok(())
        });
        self.ws.status =
            tr("Layers of one thread are sewn the shortest way round again.").to_string();
    }

    /// The Layers panel's list, or (`sequence`) the Sequence panel's.
    fn objects_body(&mut self, ui: &mut egui::Ui, sequence: bool) {
        self.dock_ui.in_sequence = sequence;
        if sequence {
            // The color blocks, once for the frame (its rows and what's
            // counted under them), and the order they list the objects
            // in, for while a plan is behind.
            let runs = self.sequence_runs();
            if self.ed.sequence_planned() {
                self.ws.sequence_listed = runs
                    .iter()
                    .flat_map(|r| &r.members)
                    .map(|&i| self.ed.doc.shapes[i].uid)
                    .collect();
            }
            self.dock_ui.seq_runs = runs;
        }
        self.objects_list(ui);
        self.dock_ui.in_sequence = false;
    }

    fn objects_list(&mut self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        let body_top = ui.cursor().top();
        // The stack as drawn, or (the Sequence panel) the sequence as
        // sewn. Cap order sews in an order of its own: nothing to drag to.
        let sequence = self.dock_ui.in_sequence;
        let fixed = sequence && self.ed.doc.settings.hat_order;
        self.refresh_letters();
        self.dock_ui.layer_rows.retain(|r| r.1 != sequence);
        self.dock_ui.layer_rows_at[usize::from(sequence)] = ui.ctx().cumulative_frame_nr();
        let rows = self.object_rows();
        // A row the teacher is looking for (see `DockUi::layers_reveal`):
        // where it is among the rows, for the list to be scrolled to; or,
        // under a row that's closed, that row opened (the list is as it
        // was this frame, and has the row the next).
        let mut reveal_row: Option<usize> = None;
        // For Rename, find the field on the group's own row, even when
        // that row is closed. Its member identifies which run to reveal.
        let rename = self.renaming.as_ref().filter(|(_, _, fresh)| !sequence && *fresh);
        let reveal = match rename {
            Some((RenameOf::Object(uid), ..)) => Some((*uid, None)),
            Some((RenameOf::Group(id, uid), ..)) => Some((*uid, Some(id))),
            None => self.dock_ui.layers_reveal.and_then(|(uid, of_sequence, since)| {
                if ui.input(|i| i.time) - since >= 1.5 {
                    self.dock_ui.layers_reveal = None;
                    return None;
                }
                (sequence == of_sequence).then_some((uid, None))
            }),
        };
        if let Some((uid, group)) = reveal {
            let at = self.ed.doc.shapes.iter().position(|s| s.uid == uid);
            let row = at.and_then(|at| {
                rows.iter().position(|r| match r {
                    ObjRow::Item { i, .. } => group.is_none() && *i == at,
                    ObjRow::Group { id, part, .. } => group == Some(id) && part.contains(&at),
                    _ => false,
                })
            });
            let shut = at.filter(|_| row.is_none()).and_then(|at| {
                rows.iter().find_map(|r| match r {
                    ObjRow::Group { id, part, open: false, block, .. } if part.contains(&at) => {
                        Some((id.clone(), block.is_some(), at))
                    }
                    _ => None,
                })
            });
            match shut {
                Some((id, true, _)) => {
                    self.dock_ui.closed_blocks.remove(&id);
                    ui.ctx().request_repaint();
                }
                Some((id, false, at)) => {
                    self.toggle_run(&id, at);
                    ui.ctx().request_repaint();
                }
                None => {
                    reveal_row = row;
                    if rename.is_none() {
                        self.dock_ui.layers_reveal = None;
                    }
                }
            }
        }
        let images_rc = if sequence {
            std::sync::Arc::from([])
        } else {
            self.image_placements()
        };
        let row_count = rows.len() + images_rc.len();
        // (Most designs have no route drawn by hand: then no row has one
        // to look up, each frame, among all the objects.)
        let any_route = self.ed.doc.shapes.iter().any(|s| s.params.via.is_some());
        // A letter's row: what's said of the thread after it.
        let mut letter_cmd: Option<(usize, usize, Option<zigzag::params::Link>)> = None;
        // A stitch type picked from a row's bar, and for which objects.
        let mut kind_cmd: Option<(Vec<usize>, Kind)> = None;
        let mut open_text: Option<usize> = None;
        // The list fills its dock when it's alone there; sharing, it's as
        // tall as its rows, up to a third of the dock (then it scrolls).
        let list_h = match self.dock_ui.current {
            Some(Place::Float) | None => 320.0,
            Some(side) if self.dock_iconic(side) => 320.0,
            // (As tall as its edge was dragged to, less its buttons.)
            Some(_) if self.dock_ui.set_h.is_some() => {
                (self.dock_ui.set_h.unwrap_or(0.0)
                    - self.dock_ui.layers_overhead[usize::from(sequence)])
                .max(26.0)
            }
            Some(side) => {
                let h = self.dock_ui.column_h[side.side()];
                if self.panels_in(side).len() > 1 {
                    (row_count.max(3) as f32 * 26.0 + 8.0).clamp(110.0, (h * 0.36).max(110.0))
                } else {
                    (h - 20.0 - 26.0 - 64.0).max(120.0)
                }
            }
        };
        let cols = RowCols::of(theme::compact(ui.ctx()) || theme::narrow(ui));
        let sel = self.sel_index();
        let mut all_sel: std::collections::HashSet<usize> = self.sel_indices().into_iter().collect();
        let selected_images: std::collections::HashSet<String> = if images_rc.is_empty() {
            std::collections::HashSet::new()
        } else {
            self.selected_images().into_iter().collect()
        };
        // Objects with a warning, found once rather than per row.
        let warned: std::collections::HashSet<usize> = self
            .ed.issues
            .iter()
            .filter(|x| x.level >= Level::Warning)
            .filter_map(|x| x.shape)
            .collect();
        // (Read again only when the document changes.)
        let rev = self.ed.doc.rev();
        let linked = match &self.dock_ui.linked {
            Some((r, l)) if *r == rev => l.clone(),
            _ => {
                let l = std::sync::Arc::new(self.ed.doc.linked_ids());
                self.dock_ui.linked = Some((rev, l.clone()));
                l
            }
        };
        let toggle = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let mut clicked = None;
        let mut group_click: Option<Vec<usize>> = None;
        // A name being typed for an object that's no longer there (another
        // document, an undo) is dropped.
        if self.renaming.as_ref().is_some_and(|r| {
            let shapes = &self.ed.doc.shapes;
            match &r.0 {
                RenameOf::Object(uid) => !shapes.iter().any(|s| s.uid == *uid),
                RenameOf::Group(g, uid) => !shapes.iter().any(|s| s.uid == *uid && s.groups.contains(g)),
            }
        }) {
            self.renaming = None;
        }
        // The name typed, when it's done with: what it's for and the name,
        // or `None` for the name left as it was.
        let mut renamed: Option<Option<(RenameOf, String)>> = None;
        // Only the rows in view are laid out and painted (a traced design
        // has hundreds; each row is text, an icon and a hover check).
        const ROW: f32 = 26.0;
        // The rows' pictures: checked again when the document or its plan
        // changes, left alone during a drag.
        let thumb_stamp = crate::thumbs::Stamp {
            rev: self.ed.doc.rev(),
            plans: self.ed.replans,
        };
        let thumb_hold = self.ed.editing;
        // An eye or a lock clicked: whose, which, and with Option held
        // (then it's everything else's).
        let mut flag_click: Option<(Vec<usize>, Flag, bool)> = None;
        let others = ui.input(|i| i.modifiers.alt);
        // Layers dragged to another place in the sewing order: where the
        // pointer is while some are (the rows under it say where they'd
        // go: before which layer, and the line that shows it, its height
        // and its left end); and a drag begun this frame.
        let over = self
            .dock_ui
            .layer_drag
            .as_ref()
            .and_then(|_| ui.input(|i| i.pointer.interact_pos()));
        let mut drop: Option<LayerDrop> = None;
        // (The layers, what they're called, and the group whose row it is
        // when it's a group's.)
        let mut drag_start: Option<(Vec<usize>, String, Option<String>)> = None;
        let mut image_drop: Option<(String, bool)> = None;
        // What was chosen from a row's bar or menu: whose, and which.
        let mut command: Option<Vec<(usize, RowCommand)>> = None;
        let mut peek = true;
        // Where ZigZag cuts the thread of its own accord, for the rows'
        // dim marks (Show Commands).
        let cuts = self.planned_after();
        // A connection lit on the canvas (under the pointer, or in hand):
        // the objects at both its ends are marked here too (or the closed
        // groups they're in), with a Run after the one it comes from.
        let lit = self.ws.route_ends;
        let lit_from = lit.and_then(|l| l.0);
        let at_end = |uid: usize| lit.is_some_and(|(from, to)| to == uid || from == Some(uid));
        let route_green = {
            let [r, g, b] = crate::tools::ROUTE_RGB;
            Color32::from_rgb(r, g, b)
        };
        // The widest count there is to show: the column the commands
        // stand beside.
        let count_w = {
            let most = self.ed.design.per_shape.iter().copied().max().unwrap_or(0);
            let wide: String = fmt_int(most)
                .chars()
                .map(|c| if c.is_ascii_digit() { '8' } else { c })
                .collect();
            let w = |s: String| {
                ui.painter()
                    .layout_no_wrap(s, egui::FontId::proportional(11.0), Color32::WHITE)
                    .size()
                    .x
            };
            w(wide)
        };
        // A color block's swatch clicked: its objects, and where the
        // thread picker opens.
        let mut swatch_click: Option<(Vec<usize>, Pos2)> = None;
        // Which way up the list is: a row up is a layer later, unless it's
        // in sewing order (then it's a layer earlier).
        let sewn = self.layers_sewn();
        // (A height that was set is the list's height wherever the panel is
        // in its dock: without the least height too, a list low in a dock
        // is cut to what's left of the dock below it.)
        let held = self.dock_ui.set_h.is_some();
        let list_top = ui.cursor().top();
        self.dock_ui.layers_rows_h[usize::from(sequence)] = row_count as f32 * ROW;
        egui::ScrollArea::vertical()
            .id_salt(("objects", sequence))
            .max_height(list_h)
            .min_scrolled_height(if held { list_h } else { 64.0 })
            .auto_shrink([false, false])
            .show_rows(ui, ROW, row_count, |ui, range| {
                // The last layer's row laid out, for a drop below them all.
                let mut last_row: Option<(Rect, f32, Option<String>)> = None;
                let list = ui.clip_rect();
                // (The rows laid out are the ones in view: the first of
                // them is at the top of this `ui`.)
                if let Some(row) = reveal_row {
                    let step = ROW + ui.spacing().item_spacing.y;
                    let top = ui.max_rect().top() + (row as f32 - range.start as f32) * step;
                    ui.scroll_to_rect(
                        Rect::from_min_size(Pos2::new(ui.max_rect().left(), top), Vec2::new(1.0, ROW)),
                        Some(egui::Align::Center),
                    );
                }
                let shown_to_the_end = range.end == row_count;
                if row_count == 0 {
                    ui.add_space(8.0);
                    caption(
                        ui,
                        tr("No layers yet. Open or drop an SVG, add text, or draw with the pen."),
                    );
                }
                // The rows were listed from the document as it was. A row's
                // menu can change it there and then (Delete, Remove Outline):
                // the rows after it are of layers that may be gone, so
                // they wait for the next frame's list.
                let listed = (self.ed.doc.rev(), self.ed.doc.shapes.len(), self.ed.redo_cleared);
                for row_index in range {
                    if (self.ed.doc.rev(), self.ed.doc.shapes.len(), self.ed.redo_cleared) != listed {
                        ui.ctx().request_repaint();
                        break;
                    }
                    if row_index >= rows.len() {
                        let image = &images_rc[images_rc.len() - 1 - (row_index - rows.len())];
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), ROW),
                            Sense::click_and_drag(),
                        );
                        let selected = selected_images.contains(&image.id);
                        let painter = ui.painter();
                        let body = cols.body(rect);
                        let gutter = cols.flag(rect, resp.interact_pointer_pos());
                        let thumb = Rect::from_center_size(
                            Pos2::new(rect.left() + cols.gutter + cols.picture, rect.center().y),
                            Vec2::splat(THUMB),
                        );
                        let badge = cols.badge(
                            thumb,
                            resp.interact_pointer_pos(),
                            image.hidden,
                            image.locked,
                        );
                        if !cols.compact {
                            eye_and_lock(
                                painter,
                                rect,
                                resp.hover_pos(),
                                image.hidden,
                                image.locked,
                                &p,
                            );
                        }
                        if selected || resp.hovered() {
                            painter.rect_filled(
                                body,
                                5.0,
                                if selected { p.accent } else { p.hover },
                            );
                        }
                        let fg = if selected { p.on_accent() } else { p.text };
                        let fg2 = if selected {
                            fg.gamma_multiply_u8(200)
                        } else {
                            p.secondary
                        };
                        let label = image.label.as_deref().unwrap_or_else(|| tr("Image"));
                        // (On white, as the layers' pictures are.)
                        self.paint_image_thumb(painter, thumb, image, Color32::WHITE);
                        if let Some(kind) = cols.kind {
                            let at = Pos2::new(rect.left() + cols.gutter + kind, rect.center().y);
                            crate::widgets::draw_reference_icon(painter, at, fg2);
                        }
                        let mut right = rect.right() - 8.;
                        // Its menu, as a layer's.
                        let more = cols
                            .compact
                            .then(|| {
                                let id = ui.make_persistent_id(("image-menu", &image.id));
                                row_menu_button(ui, rect, id, fg)
                            })
                            .flatten();
                        // (In a compact row what's hidden or locked says so
                        // over its picture, as a layer's does.)
                        if cols.compact {
                            paint_flags(
                                painter,
                                thumb,
                                image.hidden,
                                image.locked,
                                resp.hover_pos(),
                            );
                            right -= compact_end(0.0, more.is_some());
                        } else if !image.hidden {
                            // Where a layer's count is, how strongly it's
                            // drawn: a click sets it, locked or not.
                            let galley = painter.layout_no_wrap(
                                format!("{}%", self.image_percent(image)),
                                egui::FontId::proportional(11.),
                                fg2,
                            );
                            let size = galley.size();
                            let at = Rect::from_min_max(
                                Pos2::new(right - size.x - 4., rect.top() + 3.),
                                Pos2::new(right + 4., rect.bottom() - 3.),
                            );
                            let id = ui.make_persistent_id(("image-opacity", &image.id));
                            let chip = ui
                                .interact(at, id, Sense::click())
                                .on_hover_text(tr("Opacity"));
                            chip.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    tr("Image opacity"),
                                )
                            });
                            if chip.hovered() {
                                painter.rect_filled(at, 5., fg.gamma_multiply(0.16));
                            }
                            painter.galley(
                                Pos2::new(right - size.x, rect.center().y - size.y / 2.),
                                galley,
                                fg2,
                            );
                            right -= size.x + 6.;
                            egui::Popup::menu(&chip)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    let ids = [image.id.clone()];
                                    self.image_strength_slider(ui, image, &ids);
                                });
                        } else {
                            let galley = painter.layout_no_wrap(
                                tr("hidden").into(),
                                egui::FontId::proportional(11.),
                                fg2,
                            );
                            right -= galley.size().x;
                            painter.galley(
                                Pos2::new(right, rect.center().y - galley.size().y / 2.),
                                galley,
                                fg2,
                            );
                            right -= 6.;
                        }
                        row_name(
                            painter,
                            Rect::from_min_max(
                                Pos2::new(rect.left() + cols.gutter + cols.name, rect.top()),
                                Pos2::new(right, rect.bottom()),
                            ),
                            label,
                            if image.hidden { fg2 } else { fg },
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, label)
                        });
                        if resp.drag_started_by(egui::PointerButton::Primary)
                            && gutter.is_none()
                            && !image.locked
                            && !image.hidden
                        {
                            self.dock_ui.image_drag = Some(image.id.clone());
                            if !selected {
                                self.select_image(image.id.clone(), false);
                            }
                        }
                        if let Some(moving) = self.dock_ui.image_drag.as_ref()
                            && moving != &image.id
                            && images_rc
                                .iter()
                                .any(|i| &i.id == moving && i.parent_start == image.parent_start)
                            && let Some(q) = ui
                                .input(|i| i.pointer.interact_pos())
                                .filter(|q| rect.contains(*q))
                        {
                            let above = q.y < rect.center().y;
                            image_drop = Some((image.id.clone(), above));
                            let y = if above { rect.top() } else { rect.bottom() };
                            painter.line_segment(
                                [Pos2::new(body.left(), y), Pos2::new(list.right() - 4., y)],
                                Stroke::new(2., p.accent),
                            );
                        }
                        if resp.clicked() {
                            match gutter.or(badge) {
                                Some(flag) => {
                                    let lock = flag == Flag::Lock;
                                    let on = if lock { !image.locked } else { !image.hidden };
                                    self.flag_images(&[image.id.clone()], lock, on);
                                }
                                None if !image.locked && !image.hidden => {
                                    self.select_image(image.id.clone(), toggle)
                                }
                                None => {}
                            }
                        } else if !selected
                            && gutter.is_none()
                            && !image.locked
                            && !image.hidden
                            && (resp.secondary_clicked()
                                || more.as_ref().is_some_and(|m| m.clicked()))
                        {
                            self.select_image(image.id.clone(), false);
                        }
                        // (Open while its slider's dragged: its rows close
                        // it themselves.)
                        let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
                        if let Some(more) = &more {
                            egui::Popup::menu(more)
                                .close_behavior(stay)
                                .show(|ui| scrolled(ui, |ui| self.image_menu_items(ui, image)));
                        }
                        egui::Popup::context_menu(&resp)
                            .close_behavior(stay)
                            .show(|ui| scrolled(ui, |ui| self.image_menu_items(ui, image)));
                        continue;
                    }
                    let row = &rows[row_index];
                    let drop_at: Option<(usize, usize)>;
                    let (i, depth, within) = match row {
                        ObjRow::Group {
                            id,
                            depth,
                            members: whole,
                            part,
                            open: is_open,
                            within,
                            block,
                        } => {
                            // The row is of the layers under it, and so is
                            // everything done with it (selected, hidden,
                            // locked, dragged): a group listed in runs is,
                            // here, a group for each, since that's what the
                            // list shows. (`whole`: all of it, for the tip.)
                            let members = part;
                            // A color block is called by its number and its
                            // thread; a group by its name.
                            let name = match block {
                                Some(bar) => self.bar_name(bar, false),
                                None => self.group_label(id),
                            };
                            // (A thread without its number, for the room.)
                            let shown_name = match block {
                                Some(bar) if cols.compact => self.bar_name(bar, true),
                                _ => name.clone(),
                            };
                            let indent = *depth as f32 * cols.nest + cols.gutter;
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), ROW),
                                Sense::click_and_drag(),
                            );
                            let body = cols.body(rect);
                            let gutter = cols.flag(rect, resp.interact_pointer_pos());
                            // Dragged: the group's layers go (with the rest
                            // of the selection, when they're all in it).
                            if resp.drag_started_by(egui::PointerButton::Primary)
                                && gutter.is_none()
                            {
                                let mut moving = members.clone();
                                if members.iter().all(|m| all_sel.contains(m)) {
                                    moving.extend(all_sel.iter().filter(|m| !members.contains(m)));
                                }
                                drag_start = Some((
                                    moving,
                                    name.clone(),
                                    block.is_none().then(|| id.clone()),
                                ));
                            }
                            // Dragged over: above the group, or below it
                            // (at the top of it, while it's open).
                            if let Some(q) = over.filter(|q| rect.contains(*q)) {
                                let open = *is_open;
                                let (first, last) = (
                                    members.iter().copied().min().unwrap_or(0),
                                    members.iter().copied().max().unwrap_or(0),
                                );
                                let (above, below) = if sewn {
                                    (first, last + 1)
                                } else {
                                    (last + 1, first)
                                };
                                // Above it or below it, beside it in the
                                // group it's in; or into it: at the top of
                                // it while it's open, and shut, on the
                                // middle of its row (which lights up).
                                let line = |before, y, x, group: &Option<String>| LayerDrop {
                                    before,
                                    y,
                                    x,
                                    group: group.clone(),
                                    onto: None,
                                };
                                let third = rect.height() / 3.0;
                                let inside = Some(id.clone());
                                drop = Some(if let Some(Bar { first, after, .. }) = block {
                                    // A color block: before it, at the top
                                    // of it (open), or after it.
                                    if q.y < rect.center().y {
                                        line(*first, rect.top(), rect.left() + indent, &None)
                                    } else if open {
                                        line(*first, rect.bottom(), rect.left() + indent + cols.nest, &None)
                                    } else {
                                        line(*after, rect.bottom(), rect.left() + indent, &None)
                                    }
                                } else if open && q.y >= rect.center().y {
                                    line(above, rect.bottom(), rect.left() + indent + cols.nest, &inside)
                                } else if open || q.y < rect.top() + third {
                                    line(above, rect.top(), rect.left() + indent, within)
                                } else if q.y > rect.bottom() - third {
                                    line(below, rect.bottom(), rect.left() + indent, within)
                                } else {
                                    LayerDrop {
                                        onto: Some(body),
                                        ..line(below, rect.center().y, rect.left() + indent, &inside)
                                    }
                                });
                            }
                            let (hidden, locked) = (
                                self.flagged(members, Flag::Hide),
                                self.flagged(members, Flag::Lock),
                            );
                            if !cols.compact {
                                eye_and_lock(ui.painter(), rect, resp.hover_pos(), hidden, locked, &p);
                            }
                            // Its picture (a block's, its thread), and
                            // whether a click is on the mark over it.
                            let picture = Rect::from_center_size(
                                Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                Vec2::splat(if block.is_some() { 14.0 } else { THUMB }),
                            );
                            let badge =
                                cols.badge(picture, resp.interact_pointer_pos(), hidden, locked);
                            let marked = cols.compact && (hidden || locked);
                            let open = *is_open;
                            let label = name;
                            let all = members.iter().all(|m| all_sel.contains(m));
                            let some = members.iter().any(|m| all_sel.contains(m));
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::ListItem, true, all, &label)
                            });
                            let painter = ui.painter();
                            if all {
                                painter.rect_filled(body, 5.0, p.accent);
                            } else if resp.hovered() {
                                painter.rect_filled(body, 5.0, p.hover);
                            } else if some {
                                painter.rect_filled(body, 5.0, p.accent.gamma_multiply(0.18));
                            }
                            if !open && members.iter().any(|&m| at_end(self.ed.doc.shapes[m].uid)) {
                                paint_route_end(painter, body, route_green);
                            }
                            let fg = if all { p.on_accent() } else { p.text };
                            let fg2 = if all {
                                fg.gamma_multiply_u8(200)
                            } else {
                                p.secondary
                            };
                            let chev = Rect::from_center_size(
                                Pos2::new(rect.left() + indent + cols.arrow, rect.center().y),
                                Vec2::splat(9.0),
                            );
                            icons::paint(
                                painter,
                                chev,
                                if open {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                },
                                fg2,
                            );
                            // The objects under this row together (those
                            // shown): the group's, or this run of them.
                            let shown: Vec<&zigzag::svg::Shape> = part
                                .iter()
                                .map(|&m| &self.ed.doc.shapes[m])
                                .filter(|s| !s.params.hidden())
                                .collect();
                            if let Some(Bar { at, color, .. }) = block {
                                // The block's thread, as the Threads panel
                                // shows it. A click on it changes it.
                                let sw = Rect::from_center_size(
                                    Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                    Vec2::splat(14.0),
                                );
                                if let Some(c) = color {
                                    painter.rect_filled(sw, 3.0, crate::canvas::color32(*c));
                                }
                                let swr = ui
                                    .interact(
                                        sw.expand(2.0),
                                        ui.make_persistent_id(("block-swatch", id)),
                                        // (Under a mark, a click is the
                                        // mark's: the row's to take.)
                                        if marked { Sense::hover() } else { Sense::click() },
                                    )
                                    .on_hover_text(match (marked, hidden) {
                                        (true, true) => tr("Show"),
                                        (true, false) => tr("Unlock"),
                                        _ => tr("Change this block's thread"),
                                    });
                                swr.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        !marked,
                                        tr!(
                                            "Thread of block {n}",
                                            n = at.map_or(String::new(), |(a, b)| {
                                                if a == b {
                                                    a.to_string()
                                                } else {
                                                    format!("{a}–{b}")
                                                }
                                            })
                                        ),
                                    )
                                });
                                ui.painter().rect_stroke(
                                    sw,
                                    3.0,
                                    Stroke::new(
                                        if swr.hovered() { 1.5 } else { 1.0 },
                                        if swr.hovered() {
                                            p.text
                                        } else {
                                            Color32::from_black_alpha(50)
                                        },
                                    ),
                                    egui::StrokeKind::Middle,
                                );
                                if swr.clicked() {
                                    // Just left of the dock, level with the row.
                                    let w = crate::threads::PICKER_W + 2.0 * theme::space::M;
                                    swatch_click = Some((
                                        members.clone(),
                                        Pos2::new(
                                            list.left() - theme::space::M - theme::space::S - w,
                                            rect.top() - theme::space::M,
                                        ),
                                    ));
                                }
                            } else {
                                self.dock_ui.thumbs.paint(
                                    painter,
                                    Rect::from_center_size(
                                        Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                                        Vec2::splat(THUMB),
                                    ),
                                    // (A row of its own for each run.)
                                    crate::thumbs::Key::Group(
                                        id.clone(),
                                        part.first().map_or(0, |&m| self.ed.doc.shapes[m].uid),
                                    ),
                                    &shown,
                                    thumb_stamp,
                                    thumb_hold,
                                );
                            }
                            let stitches: usize = part
                                .iter()
                                .map(|&m| self.ed.design.per_shape.get(m).copied().unwrap_or(0))
                                .sum();
                            let right = rect.right() - 8.0;
                            let more = cols
                                .compact
                                .then(|| {
                                    let id = ui.make_persistent_id(("row-menu", self.dock_ui.in_sequence, id, part.first()));
                                    row_menu_button(ui, rect, id, fg)
                                })
                                .flatten();
                            let painter = ui.painter();
                            let galley = painter.layout_no_wrap(
                                if cols.compact {
                                    // (No count: the Threads panel has it.)
                                    String::new()
                                } else {
                                    fmt_int(stitches)
                                },
                                egui::FontId::proportional(11.0),
                                fg2,
                            );
                            let mut cw = galley.size().x + 6.0;
                            if more.is_none() {
                                painter.galley(
                                    Pos2::new(right + 6.0 - cw, rect.center().y - galley.size().y / 2.0),
                                    galley,
                                    fg2,
                                );
                            }
                            if cols.compact {
                                cw = compact_end(0.0, more.is_some());
                                paint_flags(painter, picture, hidden, locked, resp.hover_pos());
                            }
                            let name_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + indent + cols.group_name, rect.top()),
                                Pos2::new(right - cw, rect.bottom()),
                            );
                            // (Its name, or "Group" for one nobody named,
                            // as Illustrator has "<Group>". How many layers,
                            // and how many of them are under this row, is
                            // in its tooltip.)
                            let struck = block.is_some_and(|b| b.hid);
                            let quiet = struck || (cols.compact && hidden);
                            // (A group's row being renamed: the one over
                            // the object it was asked from.)
                            let editing = block.is_none()
                                && self.renaming.as_ref().is_some_and(|r| match &r.0 {
                                    RenameOf::Group(g, uid) => {
                                        g == id && members.iter().any(|&m| self.ed.doc.shapes[m].uid == *uid)
                                    }
                                    RenameOf::Object(_) => false,
                                });
                            if let Some((target, text, fresh)) = self.renaming.as_mut().filter(|_| editing) {
                                let field = Rect::from_min_max(
                                    Pos2::new(name_rect.left() - 4.0, rect.top() + 2.0),
                                    Pos2::new(name_rect.right(), rect.bottom() - 2.0),
                                );
                                if let Some(keep) = name_field(ui, field, text, fresh) {
                                    renamed = Some(keep.then(|| (target.clone(), text.clone())));
                                }
                            } else {
                                row_name_as(painter, name_rect, &shown_name, if quiet { fg2 } else { fg }, struck);
                            }
                            let on_chevron = resp
                                .interact_pointer_pos()
                                .is_some_and(|q| q.x < rect.left() + indent + cols.arrow + 8.0);
                            // A double-click on a group's name renames it, as
                            // an object's does; on the rest of its row it
                            // opens or closes it.
                            let on_name = resp
                                .interact_pointer_pos()
                                .is_some_and(|q| name_rect.contains(q));
                            if let Some(flag) = gutter {
                                if resp.clicked() {
                                    flag_click = Some((members.clone(), flag, others));
                                }
                            } else if let Some(flag) = badge.filter(|_| resp.clicked()) {
                                flag_click = Some((members.clone(), flag, false));
                            } else if resp.double_clicked()
                                && on_name
                                && block.is_none()
                                && !toggle
                                && !editing
                                && let Some(&m) = members.first()
                            {
                                self.renaming = Some((
                                    RenameOf::Group(id.clone(), self.ed.doc.shapes[m].uid),
                                    self.group_label(id),
                                    true,
                                ));
                            } else if (resp.clicked() && on_chevron) || resp.double_clicked() {
                                if block.is_some() {
                                    if !self.dock_ui.closed_blocks.remove(id) {
                                        self.dock_ui.closed_blocks.insert(id.clone());
                                    }
                                } else if let Some(&m) = members.first() {
                                    // (This row: not the group's other runs.)
                                    self.toggle_run(id, m);
                                }
                            } else if resp.clicked() {
                                let free: Vec<usize> =
                                    members.iter().copied().filter(|&m| self.free(m)).collect();
                                if !free.is_empty() {
                                    group_click = Some(free);
                                }
                            } else if !all
                                && (resp.secondary_clicked()
                                    || more.as_ref().is_some_and(|m| m.clicked()))
                            {
                                // (With all that can be selected, selected
                                // already, whatever else is stays so.)
                                let free: Vec<usize> =
                                    members.iter().copied().filter(|&m| self.free(m)).collect();
                                if !free.iter().all(|m| all_sel.contains(m)) {
                                    self.set_selection(&free);
                                    all_sel = free.into_iter().collect();
                                }
                            }
                            let menu = |ui: &mut egui::Ui, s: &mut Studio| {
                                // Locked or hidden children aren't selected, but
                                // Rename still belongs to the group we clicked.
                                let rename = members.iter().min().filter(|_| block.is_none()).map(|&m| {
                                    RenameOf::Group(id.clone(), s.ed.doc.shapes[m].uid)
                                });
                                if cols.compact {
                                    let of = menu_of(members, &all_sel);
                                    s.row_menu_items(ui, &of, rename, &[]);
                                } else {
                                    s.object_menu_items(ui, rename);
                                }
                                // (In a compact row's, they're left to the
                                // panel's menu.)
                                if block.is_some() && !cols.compact {
                                    ui.separator();
                                    s.sequence_menu_items(ui);
                                }
                            };
                            if let Some(more) = &more {
                                egui::Popup::menu(more).show(|ui| scrolled(ui, |ui| menu(ui, self)));
                            }
                            resp.on_hover_text(if block.is_some() {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select what this thread sews here.",
                                    "{label}: {n} layers, {stitches} stitches. Click to select what this thread sews here.",
                                    n = members.len(),
                                    label = label,
                                    stitches = fmt_int(stitches)
                                )
                            } else if part.len() < whole.len() {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select them. (In the file they're grouped with {more} more, listed apart: other layers are sewn between.)",
                                    "{label}: {n} layers, {stitches} stitches. Click to select them. (In the file they're grouped with {more} more, listed apart: other layers are sewn between.)",
                                    n = part.len(),
                                    label = label,
                                    stitches = fmt_int(stitches),
                                    more = whole.len() - part.len()
                                )
                            } else {
                                trn!(
                                    "{label}: {n} layer, {stitches} stitches. Click to select the group.",
                                    "{label}: {n} layers, {stitches} stitches. Click to select the group.",
                                    n = members.len(),
                                    label = label,
                                    stitches = fmt_int(stitches)
                                )
                            })
                            .context_menu(|ui| {
                                if cols.compact {
                                    scrolled(ui, |ui| menu(ui, self));
                                } else {
                                    menu(ui, self);
                                }
                            });
                            continue;
                        }
                        ObjRow::Item {
                            i,
                            depth,
                            within,
                            drop,
                        } => {
                            drop_at = *drop;
                            (*i, *depth, within)
                        }
                        ObjRow::Letter { i, depth, visit } => {
                            // Its name (the letter), and the place for what
                            // the thread does after it, in the column the
                            // objects' are in.
                            let (i, depth) = (*i, *depth);
                            let (rect, resp) = ui
                                .allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
                            let indent = depth as f32 * cols.nest + cols.gutter;
                            let painter = ui.painter();
                            if resp.hovered() {
                                painter.rect_filled(cols.body(rect), 5.0, p.hover);
                            }
                            let said = self.ed.doc.shapes.get(i).and_then(|s| {
                                s.params.letters.as_ref()?.iter().find(|l| l.0 == visit.glyph).map(|l| l.1)
                            });
                            let slot = Rect::from_center_size(
                                Pos2::new(rect.right() - 8.0 - count_w - 6.0 - 9.0, rect.center().y),
                                Vec2::new(18.0, ROW - 4.0),
                            );
                            row_name(
                                painter,
                                Rect::from_min_max(
                                    Pos2::new(rect.left() + indent + cols.letter, rect.top()),
                                    Pos2::new(slot.left() - 4.0, rect.bottom()),
                                ),
                                &visit.label,
                                p.secondary,
                            );
                            // (The last of the text sewn: what's after it
                            // is the text's own to say, on its row.)
                            if visit.after != LetterAfter::End {
                                use zigzag::params::Link;
                                let uid = self.ed.doc.shapes.get(i).map_or(0, |s| s.uid);
                                let place = ui
                                    .interact(
                                        slot,
                                        ui.scope_id().with(("letter", sequence, uid, visit.glyph, row_index)),
                                        Sense::click(),
                                    )
                                    .on_hover_text(match (said, visit.after) {
                                        (Some(Link::Trim), _) => tr("The thread is cut after this letter"),
                                        (Some(Link::Jump), _) => tr("The thread jumps to the next letter, uncut"),
                                        (Some(Link::Run), _) => tr("The thread is sewn on to the next letter, uncut"),
                                        (None, LetterAfter::Cut) => tr("ZigZag cuts the thread after this letter"),
                                        (None, LetterAfter::Jump) => tr("The thread jumps to the next letter, uncut"),
                                        (None, _) => tr("ZigZag sews the thread on to the next letter"),
                                    });
                                place.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, tr("After this letter"))
                                });
                                if place.hovered() {
                                    painter.rect_filled(slot.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                                }
                                let quiet = if place.hovered() { p.text } else { p.secondary };
                                match (said, visit.after) {
                                    (Some(Link::Trim), _) => paint_mark(painter, slot, Mark::Trim, p.accent),
                                    (Some(Link::Jump), _) => paint_mark(painter, slot, Mark::Jump, p.accent),
                                    (Some(Link::Run), _) => paint_mark(painter, slot, Mark::Run, p.accent),
                                    (None, LetterAfter::Cut) => paint_mark(painter, slot, Mark::Trim, quiet),
                                    (None, LetterAfter::Jump) => paint_mark(painter, slot, Mark::Jump, quiet),
                                    (None, _) => paint_mark(painter, slot, Mark::Run, quiet),
                                }
                                egui::Popup::menu(&place)
                                    .align(egui::RectAlign::BOTTOM)
                                    .gap(2.0)
                                    .frame(
                                        egui::Frame::popup(ui.style())
                                            .corner_radius(9)
                                            .inner_margin(egui::Margin::same(4)),
                                    )
                                    .show(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            for (how, mark, label) in [
                                                (Link::Trim, Mark::Trim, tr("Trim After")),
                                                (Link::Jump, Mark::Jump, tr("Jump to Next")),
                                                (Link::Run, Mark::Run, tr("Run to Next")),
                                            ] {
                                                let on = said == Some(how);
                                                if mark_button(ui, &p, mark, label, on) {
                                                    letter_cmd = Some((i, visit.glyph, (!on).then_some(how)));
                                                }
                                            }
                                        });
                                    });
                            }
                            continue;
                        }
                    };
                    let indent = depth as f32 * cols.nest + cols.gutter;
                    let (kind, hidden, locked) = {
                        let s = &self.ed.doc.shapes[i];
                        (
                            s.params.stitch_style(),
                            s.params.hidden(),
                            s.params.locked(),
                        )
                    };
                    let count = self.ed.design.per_shape.get(i).copied().unwrap_or(0);
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), ROW),
                        Sense::click_and_drag(),
                    );
                    let label = self.ed.names.get(i).cloned().unwrap_or_default();
                    // A step of an appliqué broken apart: its row says which
                    // step, in words and in its own picture. (Which shape's
                    // it is, its outline beside that shows.)
                    let step = self.ed.doc.shapes[i].params.step.filter(|_| kind == Kind::Applique);
                    let shown = crate::widgets::step_row_name(&label, step);
                    let selected = all_sel.contains(&i);
                    // Dragged over: above this layer, or below it.
                    if let Some(q) = over.filter(|q| rect.contains(*q)) {
                        let (above, below) = match drop_at {
                            Some(at) => at,
                            None if sewn => (i, i + 1),
                            None => (i + 1, i),
                        };
                        // (Beside it: in the group it's in.)
                        let (before, y) = if q.y < rect.center().y {
                            (above, rect.top())
                        } else {
                            (below, rect.bottom())
                        };
                        drop = Some(LayerDrop {
                            before,
                            y,
                            x: rect.left() + indent,
                            group: within.clone(),
                            onto: None,
                        });
                    }
                    last_row = Some((rect, indent, within.clone()));
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &label)
                    });
                    // A text: an arrow to list its letters under it.
                    // (Painted below, over the row's own background.)
                    let mut letters_arrow: Option<(Rect, bool, bool)> = None;
                    if self.ed.doc.is_lettering(i) && !hidden {
                        let uid = self.ed.doc.shapes[i].uid;
                        let open = self.dock_ui.open_texts.contains(&uid);
                        let at = Rect::from_center_size(
                            Pos2::new(rect.left() + indent + cols.arrow, rect.center().y),
                            Vec2::splat(16.0),
                        );
                        let arrow = ui
                            .interact(at, ui.scope_id().with(("letters of", sequence, uid, row_index)), Sense::click())
                            .on_hover_text(tr("List its letters, to set the thread between them"));
                        arrow.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, open, tr("Letters"))
                        });
                        letters_arrow = Some((at, open, arrow.hovered()));
                        if arrow.clicked() {
                            open_text = Some(uid);
                        }
                    }
                    // Its stitch type, to pick another from a small bar
                    // under it, as what the thread does after it is set.
                    // (Not what's locked or hidden, as it can't be
                    // selected. A compact row's is in its menu.)
                    let kind_at = cols.kind.map(|x| {
                        Rect::from_center_size(
                            Pos2::new(rect.left() + indent + x, rect.center().y),
                            Vec2::new(20.0, ROW - 4.0),
                        )
                    });
                    let kind_place = kind_at.filter(|_| !hidden && !locked).map(|at| {
                        // (Its own in each of Layers and Sequence: both can be
                        // showing.)
                        let id = ui
                            .scope_id()
                            .with(("stitch type", self.ed.doc.shapes[i].uid, sequence));
                        let r = ui.interact(at, id, Sense::click());
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Stitch Type"))
                        });
                        // (Its stitches edited by hand: saying so, with
                        // the type they were made as.)
                        if self.ed.doc.edited_by_hand(i) && kind != Kind::Skip {
                            r.on_hover_text(tr!("{kind}: stitches edited by hand", kind = kind_label(kind)))
                        } else {
                            r.on_hover_text(step.map_or_else(|| kind_label(kind), crate::widgets::step_label))
                        }
                    });
                    let kind_open = kind_place.as_ref().is_some_and(|r| {
                        egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(r))
                    });
                    let on_kind = kind_open || kind_place.as_ref().is_some_and(|r| r.hovered());
                    if let Some(place) = &kind_place {
                        let more = place.id.with("more");
                        if !kind_open {
                            // (Afresh, the next time it's opened.)
                            ui.data_mut(|d| d.remove::<bool>(more));
                        }
                        egui::Popup::menu(place)
                            .align(egui::RectAlign::BOTTOM)
                            .gap(2.0)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .frame(
                                egui::Frame::popup(ui.style())
                                    .corner_radius(9)
                                    .inner_margin(egui::Margin::same(4)),
                            )
                            .show(|ui| {
                                // (One of several selected: for them all.)
                                let of = Some(self.subjects())
                                    .filter(|of| of.contains(&i))
                                    .unwrap_or_else(|| vec![i]);
                                if let Some(k) = self.kind_bar(ui, &of, more) {
                                    kind_cmd = Some((of, k));
                                    ui.close();
                                }
                            });
                    }
                    let painter = ui.painter();
                    let body = cols.body(rect);
                    let gutter = cols.flag(rect, resp.interact_pointer_pos());
                    let picture = Rect::from_center_size(
                        Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                        Vec2::splat(THUMB),
                    );
                    let badge = cols.badge(picture, resp.interact_pointer_pos(), hidden, locked);
                    if !cols.compact {
                        eye_and_lock(painter, rect, resp.hover_pos(), hidden, locked, &p);
                    }
                    // (The one the panels show is the full accent; others
                    // selected with it are fainter.)
                    let strength = if Some(i) == sel { 1.0 } else { 0.55 };
                    if selected {
                        let c = p.accent.gamma_multiply(strength);
                        painter.rect_filled(body, 5.0, c);
                    } else if resp.hovered() || on_kind || self.ws.hovered == Some(i) {
                        painter.rect_filled(body, 5.0, p.hover);
                    }
                    if at_end(self.ed.doc.shapes[i].uid) {
                        paint_route_end(painter, body, route_green);
                    }
                    let fg = if selected { p.on_faded_accent(strength) } else { p.text };
                    let fg2 = if selected {
                        fg.gamma_multiply_u8(200)
                    } else {
                        p.secondary
                    };
                    if let Some((at, open, hot)) = letters_arrow {
                        icons::paint(
                            painter,
                            Rect::from_center_size(at.center(), Vec2::splat(9.0)),
                            if open { Icon::ChevronDown } else { Icon::ChevronRight },
                            if hot { fg } else { fg2 },
                        );
                    }
                    // Its outline in its thread color (in a column with the
                    // groups' pictures, their arrows to the left of it),
                    // then its stitch type.
                    self.dock_ui.thumbs.paint(
                        painter,
                        Rect::from_center_size(
                            Pos2::new(rect.left() + indent + cols.picture, rect.center().y),
                            Vec2::splat(THUMB),
                        ),
                        crate::thumbs::Key::Shape(self.ed.doc.shapes[i].uid),
                        &[&self.ed.doc.shapes[i]],
                        thumb_stamp,
                        thumb_hold,
                    );
                    if let Some(at) = kind_at {
                        if on_kind {
                            painter.rect_filled(at.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                        }
                        let icon = Rect::from_center_size(at.center(), Vec2::splat(13.0));
                        // (Stitches edited by hand: their mark, in blue,
                        // where its stitch type's picture is otherwise.)
                        if self.ed.doc.edited_by_hand(i) && kind != Kind::Skip {
                            crate::stitch_edit::draw_edited_icon(
                                painter,
                                icon,
                                if selected { fg } else { crate::stitch_edit::EDITED_BLUE },
                            );
                        } else if let Some(step) = step {
                            crate::widgets::draw_step_icon(painter, icon, step, if on_kind { fg } else { fg2 });
                        } else {
                            draw_kind_icon(painter, icon, kind, if on_kind { fg } else { fg2 });
                        }
                    }
                    // (Off, or hidden: dimmed, and saying which.)
                    let name_color = if kind == Kind::Skip || hidden {
                        fg2
                    } else {
                        fg
                    };
                    let right = rect.right() - 8.0;
                    let count_text = if cols.compact && (hidden || kind != Kind::Skip) {
                        // (No count: the Threads panel has it, and the
                        // Stitch panel the selected object's. What's hidden
                        // has an eye crossed out over its picture.)
                        String::new()
                    } else if hidden {
                        tr("hidden").to_string()
                    } else if kind == Kind::Skip {
                        tr("off").to_string()
                    } else {
                        fmt_int(count)
                    };
                    let galley =
                        painter.layout_no_wrap(count_text, egui::FontId::proportional(11.0), fg2);
                    let cw = galley.size().x;
                    let more = cols
                        .compact
                        .then(|| {
                            let id = ui.make_persistent_id(("row-menu", self.dock_ui.in_sequence, self.ed.doc.shapes[i].uid, depth));
                            row_menu_button(ui, rect, id, fg)
                        })
                        .flatten();
                    if more.is_none() {
                        painter.galley(
                            Pos2::new(right - cw, rect.center().y - galley.size().y / 2.0),
                            galley,
                            fg2,
                        );
                    }
                    let warn = warned.contains(&i);
                    let mut on_warning = false;
                    // (The commands in one column down the list, whatever
                    // the counts beside them come to.)
                    let mut name_right = right
                        - if cols.compact {
                            compact_end(cw, more.is_some())
                        } else {
                            cw.max(count_w) + 6.0
                        };
                    if cols.compact {
                        paint_flags(painter, picture, hidden, locked, resp.hover_pos());
                    }
                    let mut after_bar: Option<AfterBar> = None;
                    // (Of several selected, any of whose rows this is: what's
                    // chosen here is for them all, as Hide and Lock are.)
                    let several = selected && all_sel.len() > 1;
                    // What the thread does after this object (a cut, a
                    // stop, on to the next), beside its count: what the
                    // person set, always; the rest when the row's pointed
                    // at or selected, or (the panel's menu) always too.
                    // (Its room is the row's always, so a name doesn't
                    // shift as the pointer passes.)
                    let always = if self.dock_ui.in_sequence {
                        self.dock.sequence_commands
                    } else {
                        self.dock.layers_commands
                    };
                    if !hidden && kind != Kind::Skip {
                        let uid = self.ed.doc.shapes[i].uid;
                        let bar = self.after_bar_of(i, &cuts, any_route);
                        let AfterBar { own, next_cut, thread_end, by_agent, .. } = bar;
                        let explicit = own || next_cut.is_some();
                        // Not asked for, and cut all the same: the plan's.
                        let cut = !explicit && cuts.cut.contains(&uid);
                        // Or sewn on to the next all the same.
                        let sewn = !explicit && cuts.sewn.contains(&uid);
                        // Or the last of its block (the thread changes),
                        // or of the design.
                        let change = cuts.change.get(&uid).copied().filter(|_| !explicit);
                        let last = !explicit && cuts.end == Some(uid);
                        // (The canvas's connection, lit: where it begins.)
                        let from_here = lit_from == Some(uid);
                        // (The last of its thread, nothing set: nothing to
                        // choose, so its mark only says so.)
                        let choices = !thread_end || explicit;
                        after_bar = choices.then_some(bar);
                        // (In a compact row there's a place for it only
                        // while something's shown: what's shown at rest, and
                        // the rest under the pointer, beside the ⋮, or while
                        // it's being set. A finger sets it from the row's
                        // menu.)
                        let end_id = ui.scope_id().with(("end command", sequence, uid, row_index));
                        let setting = egui::Popup::is_id_open(ui.ctx(), end_id.with("popup"));
                        let pointed = cols.compact && (more.is_some() || setting);
                        if !cols.compact || pointed || always || from_here || (explicit && !by_agent) {
                            if cols.compact {
                                // (Left of the ⋮ whether or not that's there:
                                // it doesn't move as the pointer comes to it.)
                                name_right = right - compact_end(0.0, true);
                            }
                            // The same actions as the pop-up, in its order. Stop is
                            // independent of how the thread travels. A second mark takes
                            // space from this name only, keeping the count and ⋮ fixed.
                            let actions = explicit.then(|| self.after_choices(&[bar]));
                            let active = || {
                                actions.iter().flatten().filter(|c| c.on).map(|c| (c.mark, c.label))
                            };
                            let first = active().next().map(|(mark, _)| mark);
                            let count = active().count();
                            let step = if cols.compact { 12.0 } else { 14.0 };
                            let extra = count.saturating_sub(1) as f32 * step;
                            let mut end_r = Rect::from_center_size(
                                Pos2::new(name_right - 9.0, rect.center().y),
                                Vec2::new(18.0, ROW - 4.0),
                            );
                            end_r.min.x -= extra;
                            let end = ui.interact(
                                end_r,
                                end_id,
                                if choices { Sense::click() } else { Sense::hover() },
                            );
                            let end = if count > 1 {
                                end.on_hover_text(active().map(|(_, label)| label).collect::<Vec<_>>().join(" · "))
                            } else {
                                end.on_hover_text(match first {
                                    Some(Mark::Stop) => tr("The machine stops after this object"),
                                    Some(Mark::Jump) => tr("The thread jumps to the next object, uncut"),
                                    Some(Mark::Run) => tr("The thread is sewn on to the next object, uncut"),
                                    Some(_) => tr("The thread is cut after this object"),
                                    None if cut => tr("ZigZag cuts the thread after this object"),
                                    None if sewn => tr("ZigZag sews the thread on to the next object"),
                                    None if change.is_some() => tr("The thread changes after this object"),
                                    None if last => tr("The last object sewn"),
                                    None => tr("After this object: left to ZigZag"),
                                })
                            };
                            end.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, choices, tr("After this object"))
                            });
                            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&end));
                            // Pointed at (or being set): where that is, on
                            // the canvas.
                            if end.hovered() || open {
                                // (Of several, while it's set for them
                                // all: each of the places.)
                                self.dock_ui.link_shown = if open && several {
                                    self.links_after(&menu_of(&[i], &all_sel))
                                } else {
                                    self.link_at(i, true).into_iter().collect()
                                };
                            }
                            let offered = resp.hovered() || end.hovered() || open || pointed;
                            let set = if by_agent {
                                fg2
                            } else if selected {
                                fg
                            } else {
                                p.accent
                            };
                            let faint = if selected {
                                fg.gamma_multiply_u8(120)
                            } else {
                                p.tertiary
                            };
                            if from_here {
                                painter.rect_filled(
                                    end_r.shrink2(Vec2::new(0.0, 1.0)),
                                    5.0,
                                    route_green.gamma_multiply(0.28),
                                );
                            }
                            // At rest a row shows only what the person set
                            // (blue). What ZigZag decided, or an agent set, is
                            // there when the row's pointed at or its object is
                            // selected: a row's worth at a time, not a column
                            // of marks down the list.
                            let mine = !by_agent;
                            let shown = offered || selected || always;
                            // Under the pointer: lit, with its mark brighter,
                            // to say it's to be clicked.
                            let hot = choices && end.hovered();
                            if hot {
                                painter.rect_filled(end_r.shrink2(Vec2::new(0.0, 1.0)), 5.0, p.hover);
                            }
                            let quiet = if hot { fg } else { fg2 };
                            match first {
                                Some(_) if mine || shown => {
                                    for (k, (mark, _)) in active().enumerate() {
                                        let x = end_r.left() + 9.0 + k as f32 * step;
                                        let center = Pos2::new(x, end_r.center().y);
                                        let slot = Rect::from_center_size(center, Vec2::splat(step));
                                        paint_mark(painter, slot, mark, set);
                                    }
                                }
                                Some(_) => {}
                                None if from_here => paint_mark(painter, end_r, Mark::Run, route_green),
                                None if cut && shown => paint_mark(painter, end_r, Mark::Trim, quiet),
                                None if sewn && shown => paint_mark(painter, end_r, Mark::Run, quiet),
                                None if cut || sewn => {}
                                // (The next thread, as a dot of its color.)
                                None if change.is_some() && shown => {
                                    let c = change.unwrap_or_default();
                                    painter.circle_filled(end_r.center(), 4.0, crate::canvas::color32(c));
                                    painter.circle_stroke(end_r.center(), 4.0, Stroke::new(1.0, fg2));
                                }
                                None if last && shown => paint_mark(painter, end_r, Mark::End, quiet),
                                None if change.is_some() || last => {}
                                None if offered => {
                                    paint_mark(painter, end_r, Mark::After, if end.hovered() { fg } else { faint })
                                }
                                None => {}
                            }
                            if choices && self.dock_ui.peek_command && std::mem::take(&mut peek) {
                                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&end));
                            }
                            // What can be set, as a small bar under the place.
                            egui::Popup::menu(&end)
                                .align(egui::RectAlign::BOTTOM)
                                .gap(2.0)
                                .frame(
                                    egui::Frame::popup(ui.style())
                                        .corner_radius(9)
                                        .inner_margin(egui::Margin::same(4)),
                                )
                                .show(|ui| {
                                    let bars = if several {
                                        self.after_bars(&menu_of(&[i], &all_sel))
                                    } else {
                                        vec![bar]
                                    };
                                    if let Some(c) = self.after_bar(ui, &bars) {
                                        command = Some(c);
                                    }
                                });
                            name_right -= COMMANDS_W + extra;
                        }
                    }
                    if warn {
                        // (Clear of the mark beside it.)
                        let wr = Rect::from_center_size(
                            Pos2::new(name_right - 10.0, rect.center().y),
                            Vec2::splat(11.0),
                        );
                        icons::paint(
                            painter,
                            wr,
                            Icon::Warning,
                            if selected { fg } else { p.warning },
                        );
                        // Pointed at, it says what's wrong, as Issues does.
                        let id = ui.scope_id().with(("warning of", sequence, self.ed.doc.shapes[i].uid));
                        let mark = ui.interact(wr.expand2(Vec2::new(4.0, (ROW - wr.height()) / 2.0)), id, Sense::hover());
                        on_warning = mark.hovered();
                        if on_warning {
                            // (Each thing once: a text's letters can share
                            // one. And the first few, where there are many.)
                            const MOST: usize = 5;
                            let mut said: Vec<std::borrow::Cow<'_, str>> = Vec::new();
                            for x in self.ed.issues.iter().filter(|x| x.shape == Some(i) && x.level >= Level::Warning) {
                                let m = zigzag::checks::display_message(&x.message);
                                if !said.contains(&m) {
                                    said.push(m);
                                }
                            }
                            if said.len() > MOST {
                                said.truncate(MOST);
                                said.push("…".into());
                            }
                            mark.on_hover_text(said.join("\n\n"));
                        }
                        name_right -= 20.0;
                    }
                    if linked.contains(&self.ed.doc.shapes[i].id) {
                        // A shape put around a design follows it: what
                        // it's around, pointed at.
                        let lr = Rect::from_center_size(
                            Pos2::new(name_right - 10.0, rect.center().y),
                            Vec2::splat(11.0),
                        );
                        icons::paint(painter, lr, Icon::Link, if selected { fg } else { p.accent });
                        let id = ui.scope_id().with(("link of", sequence, self.ed.doc.shapes[i].uid));
                        let mark = ui.interact(lr.expand2(Vec2::new(4.0, (ROW - lr.height()) / 2.0)), id, Sense::hover());
                        if mark.hovered() {
                            let names = self.linked_names(&[i]);
                            mark.on_hover_text(if names.is_empty() {
                                tr("Linked, but the objects it was around are gone: it stays as it is.").to_string()
                            } else if self.ed.doc.drawn_around(i) {
                                tr!("Goes around {objects}", objects = names.join(", "))
                            } else {
                                tr!("Follows {objects}", objects = names.join(", "))
                            });
                        }
                        name_right -= 20.0;
                    }
                    let name_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + indent + cols.name, rect.top()),
                        Pos2::new(name_right, rect.bottom()),
                    );
                    let uid = self.ed.doc.shapes[i].uid;
                    if list.contains(rect.center()) {
                        let on_name = Pos2::new(name_rect.left() + (name_rect.width() * 0.5).clamp(0.0, 36.0), rect.center().y);
                        self.dock_ui.layer_rows.push((uid, sequence, rect, on_name));
                    }
                    let editing = self.renaming.as_ref().is_some_and(|r| r.0 == RenameOf::Object(uid));
                    let mut cut = false;
                    if let Some((_, text, fresh)) = self.renaming.as_mut().filter(|_| editing) {
                        // The name as a field to type in, where it was.
                        let field = Rect::from_min_max(
                            Pos2::new(name_rect.left() - 4.0, rect.top() + 2.0),
                            Pos2::new(name_rect.right(), rect.bottom() - 2.0),
                        );
                        if let Some(keep) = name_field(ui, field, text, fresh) {
                            renamed = Some(keep.then(|| (RenameOf::Object(uid), text.clone())));
                        }
                    } else {
                        cut = row_name(painter, name_rect, shown, name_color) && cols.compact;
                    }
                    // A double-click on the name itself renames it (as in
                    // Illustrator's Layers). One click only selects, however
                    // soon after another; so does a double-click anywhere
                    // else on the row, or one with Shift or ⌘ held.
                    let on_name = resp
                        .interact_pointer_pos()
                        .is_some_and(|q| name_rect.contains(q));
                    if resp.double_clicked() && on_name && !toggle && !editing && gutter.is_none() {
                        let name = label.strip_suffix(" (outline)").unwrap_or(&label);
                        self.renaming = Some((RenameOf::Object(uid), name.to_string(), true));
                    }
                    // What's locked or hidden can't be selected, here
                    // either (as in Illustrator's Layers): its eye and
                    // lock are what a click on its row is for.
                    // Dragged: this layer, or the selected ones when it's
                    // one of several (as VectorCraft's Layers, and
                    // Illustrator's): to another place in the sewing order.
                    if resp.drag_started_by(egui::PointerButton::Primary)
                        && gutter.is_none()
                        && !editing
                    {
                        drag_start = Some(if selected && all_sel.len() > 1 {
                            (
                                all_sel.iter().copied().collect(),
                                trn!("{n} layer", "{n} layers", n = all_sel.len()),
                                None,
                            )
                        } else {
                            (vec![i], label.clone(), None)
                        });
                    }
                    if let Some(flag) = gutter {
                        if resp.clicked() {
                            flag_click = Some((vec![i], flag, others));
                        }
                    } else if let Some(flag) = badge.filter(|_| resp.clicked()) {
                        flag_click = Some((vec![i], flag, false));
                    } else if !hidden && !locked {
                        if resp.clicked() {
                            clicked = Some(i);
                        } else if !selected
                            && (resp.secondary_clicked() || more.as_ref().is_some_and(|m| m.clicked()))
                        {
                            self.set_selection(&[i]);
                            all_sel = std::iter::once(i).collect();
                        }
                    }
                    let mut menu = |ui: &mut egui::Ui, s: &mut Studio| {
                        let rename = Some(RenameOf::Object(uid));
                        if cols.compact {
                            let of = menu_of(&[i], &all_sel);
                            let bars = if several {
                                s.after_bars(&of)
                            } else {
                                after_bar.into_iter().collect()
                            };
                            if let Some(c) = s.row_menu_items(ui, &of, rename, &bars) {
                                command = Some(c);
                            }
                        } else {
                            s.object_menu_items(ui, rename);
                        }
                        if sequence && !cols.compact {
                            ui.separator();
                            s.sequence_menu_items(ui);
                        }
                    };
                    if let Some(more) = &more {
                        egui::Popup::menu(more).show(|ui| scrolled(ui, |ui| menu(ui, self)));
                    }
                    // (A name cut short is said in full.)
                    let resp = if cut && !editing && !on_warning { resp.on_hover_text(&label) } else { resp };
                    resp.context_menu(|ui| {
                        if cols.compact {
                            scrolled(ui, |ui| menu(ui, self));
                        } else {
                            menu(ui, self);
                        }
                    });
                }
                // (A little below the list counts: one as tall as its rows
                // has nowhere under the last of them to drop on.)
                if let Some(q) = over.filter(|q| {
                    list.x_range().contains(q.x) && q.y >= list.top() && q.y <= list.bottom() + 28.0
                }) {
                    // Below the last row: under them all (sewn first, or
                    // in sewing order last).
                    if drop.is_none()
                        && shown_to_the_end
                        && let Some((rect, indent, within)) =
                            last_row.clone().filter(|(r, ..)| q.y >= r.bottom())
                    {
                        let end = if sewn { self.ed.doc.shapes.len() } else { 0 };
                        // Under them all, as the last row is: in its
                        // group, if it's in one. Left of where that row
                        // starts: out of every group, at the top.
                        let out = within.is_some() && q.x < rect.left() + indent;
                        drop = Some(LayerDrop {
                            before: end,
                            y: rect.bottom(),
                            x: rect.left() + if out { cols.gutter } else { indent },
                            group: if out { None } else { within },
                            onto: None,
                        });
                    }
                    match &drop {
                        // Into a group: its row, outlined.
                        Some(LayerDrop { onto: Some(r), .. }) => {
                            ui.painter().rect_stroke(
                                *r,
                                5.0,
                                Stroke::new(2.0, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        Some(d) => {
                            ui.painter().line_segment(
                                [Pos2::new(d.x, d.y), Pos2::new(list.right() - 4.0, d.y)],
                                Stroke::new(2.0, p.accent),
                            );
                        }
                        None => {}
                    }
                    // Near the top or bottom of the list, it scrolls.
                    let edge = 22.0;
                    let by = if q.y < list.top() + edge {
                        6.0
                    } else if q.y > list.bottom() - edge {
                        -6.0
                    } else {
                        0.0
                    };
                    if by != 0.0 {
                        ui.scroll_with_delta(Vec2::new(0.0, by));
                        ui.ctx().request_repaint();
                    }
                }
            });
        let list_drawn = ui.cursor().top() - list_top;
        if fixed {
            (drag_start, drop) = (None, None);
        }
        if let Some((members, at)) = swatch_click {
            // The picker edits the selection: everything the block sews.
            (group_click, clicked) = (None, None);
            self.set_selection(&members);
            self.open_picker(at, None);
        }
        self.layer_drag(ui, drag_start, drop);
        if !sequence && let Some(moving) = self.dock_ui.image_drag.clone() {
            let (down, released, escape) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(egui::Key::Escape)));
            if escape || !down && !released {
                self.dock_ui.image_drag = None;
            } else if released {
                self.dock_ui.image_drag = None;
                if let Some((target, above)) = image_drop {
                    let siblings: Vec<_> = images_rc.iter().rev().filter(|i| images_rc.iter().any(|m| m.id == moving && m.parent_start == i.parent_start)).map(|i| i.id.as_str()).collect();
                    let from = siblings.iter().position(|i| *i == moving);
                    let to = siblings.iter().position(|i| *i == target);
                    if let (Some(a), Some(b)) = (from, to)
                        && !((above && a + 1 == b) || (!above && b + 1 == a))
                    {
                        if let Err(e) = self.structural(|d| { d.reorder_image(&moving, &target, above)?; Ok(()) }) {
                            self.ws.status = tr!("Couldn't change it: {error}", error = e);
                        }
                    }
                }
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
            }
        }
        if let Some(i) = clicked {
            if toggle {
                self.toggle_selected(i);
            } else if !(ui.input(|i| i.pointer.secondary_released()) && all_sel.contains(&i)) {
                self.set_selection(&[i]);
            }
        }
        if let Some((of, flag, others)) = flag_click {
            // Option-click: every other object instead (Illustrator's Hide
            // Others and Lock Others), or all of them back when they
            // already are.
            let of: Vec<usize> = if others {
                (0..self.ed.doc.shapes.len())
                    .filter(|i| !of.contains(i))
                    .collect()
            } else {
                of
            };
            let on = !self.flagged(&of, flag);
            self.set_flag(&of, flag, on);
        }
        // A command from a row's bar: set on the object as the Stitch
        // panel sets it, in one undo step. The list stays as it is: an
        // object with a cut, a stop or a join said of it is no longer
        // moved to shorten the thread's way (see `design::shorten_travel`),
        // which would sew its block in another order, and put another
        // object after it than the one the command was meant for. So its
        // block is kept in the order listed (`keep=1`), as when it's put
        // in order by hand.
        if let Some(uid) = open_text
            && !self.dock_ui.open_texts.remove(&uid)
        {
            self.dock_ui.open_texts.insert(uid);
        }
        if let Some((of, k)) = kind_cmd {
            self.set_kind_of(&of, k);
        }
        // What a letter says of the thread after it: kept on its text.
        if let Some((i, glyph, how)) = letter_cmd
            && i < self.ed.doc.shapes.len()
        {
            let _ = self.structural(|d| {
                let mut said = d.shapes[i].params.letters.take().unwrap_or_default();
                said.retain(|l| l.0 != glyph);
                if let Some(how) = how {
                    said.push((glyph, how));
                    said.sort_by_key(|l| l.0);
                }
                d.shapes[i].params.letters = (!said.is_empty()).then_some(said);
                Ok(())
            });
        }
        if let Some(set) = command.filter(|c| c.iter().all(|&(i, _)| i < self.ed.doc.shapes.len())) {
            let of: Vec<usize> = set.iter().map(|&(i, _)| i).collect();
            let pin = self.block_pin(&self.sequence_order(), &of);
            // (Anything but a run there takes the place of the route the
            // thread went on by, and so does nothing set.)
            let routes: Vec<usize> = set
                .iter()
                .filter_map(|&(i, what)| match what {
                    RowCommand::Before(_) => Some(i),
                    RowCommand::Trim(_) | RowCommand::Join(None | Some(Join::Jump)) => self.route_to_take_off(i),
                    RowCommand::Join(Some(Join::Run)) | RowCommand::Stop(_) => None,
                })
                .collect();
            let done = self.structural(|d| {
                for j in routes {
                    d.shapes[j].params.via = None;
                }
                for (i, what) in set {
                    let s = &mut d.shapes[i];
                    match what {
                        // (Off, in a group that asks for it: said, so it's off.)
                        RowCommand::Before(on) => s.params.trim_before = s.trim_before_setting(on),
                        // (A cut, or on to the next uncut: not both.)
                        RowCommand::Trim(on) => {
                            s.params.trim = on.then_some(true);
                            if on {
                                s.params.join = None;
                            }
                        }
                        RowCommand::Join(join) => {
                            s.params.join = join;
                            if join.is_some() {
                                s.params.trim = None;
                            }
                        }
                        RowCommand::Stop(on) => {
                            s.params.stop = on.then_some(true);
                            s.params.piece_stop = false;
                        }
                    }
                    // (Set by hand now, whoever set them before.)
                    s.params.agent_set = None;
                }
                pin.apply(d);
                Ok(())
            });
            if done.is_ok() {
                self.ws.sequence_listed = pin.uids;
            }
        }
        if let Some(done) = renamed {
            self.renaming = None;
            match done {
                Some((RenameOf::Object(uid), name)) => self.rename_object(uid, &name),
                Some((RenameOf::Group(g, _), name)) => self.rename_group(&g, &name),
                None => {}
            }
        }
        if let Some(members) = group_click {
            if toggle {
                let mut cur = self.sel_indices();
                if members.iter().all(|m| cur.contains(m)) {
                    cur.retain(|m| !members.contains(m));
                } else {
                    cur.extend(members.iter().filter(|m| !all_sel.contains(m)));
                }
                self.set_selection(&cur);
            } else {
                self.set_selection(&members);
            }
        }
        // Bottom bar, like a Mac source list.
        theme::hline(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let add = icon_button(ui, Icon::Plus, tr("Add"), false, theme::PANEL_ICON);
            egui::Popup::menu(&add).show(|ui| {
                if ui.button(tr("Add Text…")).clicked() {
                    self.open_text_window();
                }
                if ui.button(tr("Import…")).clicked() {
                    self.run_action(crate::commands::Action::Place);
                }
                if ui.button(tr("Draw with Pen")).clicked() {
                    self.set_tool(Tool::Pen);
                }
            });
            let has_shapes = !self.sel_indices().is_empty();
            ui.add_enabled_ui(has_shapes || (!sequence && self.has_selection()), |ui| {
                if icon_button(ui, Icon::Minus, tr("Delete"), false, theme::PANEL_ICON).clicked() {
                    self.delete_selection();
                }
            });
            ui.add_enabled_ui(has_shapes, |ui| {
                ui.add_space(theme::space::S);
                // Up the list is up the stack, sewn later; in sewing
                // order it's sewn earlier.
                let (up, down) = if self.layers_sewn() {
                    ((tr("Sew earlier"), -1), (tr("Sew later"), 1))
                } else {
                    ((tr("Sew later"), 1), (tr("Sew earlier"), -1))
                };
                let mut step = None;
                if icon_button(ui, Icon::ArrowUp, up.0, false, theme::PANEL_ICON).clicked() {
                    step = Some(up.1);
                }
                if icon_button(ui, Icon::ArrowDown, down.0, false, theme::PANEL_ICON).clicked() {
                    step = Some(down.1);
                }
                match step {
                    Some(d) if sequence && !fixed => self.sequence_step(d),
                    Some(d) if !sequence => self.move_selected(d),
                    _ => {}
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = self.ed.doc.shapes.len() + images_rc.len();
                let layers = trn!("{n} layer", "{n} layers", n = n);
                if fixed {
                    caption(ui, tr("Cap order")).on_hover_text(tr(
                        "Cap order decides the sequence (Document panel): nothing to drag to.",
                    ));
                } else if sequence {
                    // (The Sequence panel counts what it lists: its color
                    // blocks, and the trims (as the Threads panel had them).
                    // (The machine's count, when the plan is of the
                    // document as it is.)
                    let k = if self.ed.sequence_planned() {
                        self.ed.design.blocks.len()
                    } else {
                        self.dock_ui.seq_runs.iter().filter(|r| r.at.is_some()).count()
                    };
                    let blocks = trn!("{n} color block", "{n} color blocks", n = k);
                    let trims = trn!("{n} trim", "{n} trims", n = self.ed.design.trim_count());
                    let changes = trn!(
                        "{n} change",
                        "{n} changes",
                        n = self.ed.design.blocks.len().saturating_sub(1)
                    );
                    // (The trims: a click keeps every row's showing, or
                    // lets them go again. Right to left: last first.)
                    let on = self.dock.sequence_commands;
                    let blocks = format!("{blocks} ·");
                    // (Where there isn't room for both, the blocks are in
                    // the trims' hover text; nor for that, it's cut short.)
                    let font = egui::FontId::proportional(11.0);
                    let long = |s: &str| {
                        ui.painter()
                            .layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                    };
                    let both = long(&trims) + ui.spacing().item_spacing.x + long(&blocks)
                        <= ui.available_width();
                    let text = egui::RichText::new(trims).size(11.0).color(if on {
                        pal_ui(ui).text
                    } else {
                        pal_ui(ui).secondary
                    });
                    let toggle = ui
                        .add(egui::Label::new(text).truncate().sense(Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if on {
                            tr("Click to show planned actions only on hover or selection.")
                        } else {
                            tr("Click to show planned actions on every row.")
                        });
                    if toggle.clicked() {
                        self.dock.sequence_commands = !on;
                        self.dock.save();
                    }
                    let more = format!("{} · {}", layers, changes);
                    if both {
                        caption(ui, blocks).on_hover_text(more);
                    } else {
                        toggle.on_hover_text([blocks, more].join(" "));
                    }
                } else {
                    let text = egui::RichText::new(layers).size(11.0).color(pal_ui(ui).secondary);
                    ui.add(egui::Label::new(text).truncate());
                }
            });
        });
        // (Less the list as it was drawn, not as it was asked for.)
        self.dock_ui.layers_overhead[usize::from(sequence)] =
            (ui.cursor().top() - body_top - list_drawn + theme::pad().sum().y).max(0.0);
    }

    /// Layers dragged in the Layers list (after VectorCraft's): `start`
    /// begins a drag of those objects, called `label`; while one's under
    /// way a dimmed copy of the row follows the pointer; and when the
    /// button's let go they move to `drop` (before the object numbered so
    /// in the sewing order, which in the list is under its row; the line
    /// there shows where), as one undo step. Escape, or
    /// letting go anywhere else, leaves them where they were.
    fn layer_drag(
        &mut self,
        ui: &egui::Ui,
        start: Option<(Vec<usize>, String, Option<String>)>,
        drop: Option<LayerDrop>,
    ) {
        if let Some((moving, label, group)) = start {
            let uids = moving
                .iter()
                .filter_map(|&i| self.ed.doc.shapes.get(i))
                .map(|s| s.uid)
                .collect();
            self.dock_ui.layer_drag = Some((uids, label, group));
            self.dock_ui.drag_in_sequence = self.dock_ui.in_sequence;
        }
        // (A drag in the other list, when both are showing, is its own.)
        if self.dock_ui.drag_in_sequence != self.dock_ui.in_sequence {
            return;
        }
        let Some((uids, label, dragged_group)) = self.dock_ui.layer_drag.clone() else {
            return;
        };
        let (down, released, escape, at) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.key_pressed(egui::Key::Escape),
                i.pointer.interact_pos(),
            )
        });
        if escape || (!down && !released) {
            self.dock_ui.layer_drag = None;
            return;
        }
        if released {
            self.dock_ui.layer_drag = None;
            if let Some(d) = drop.as_ref().filter(|_| self.dock_ui.in_sequence) {
                // (The Sequence panel: where they're sewn, and no more.)
                let moving = self.uid_indices(&uids);
                self.sequence_move(&moving, d.before);
            } else if let Some(d) = drop {
                let moving = self.uid_indices(&uids);
                // Into another group than they're in (or out of theirs):
                // that, and where they're sewn; else only where.
                let regroup = match &dragged_group {
                    // A group's row: its layers join another group it's
                    // dropped in or on (the two are merged). Dropped
                    // anywhere else it's moved as it is, still a group.
                    Some(g) => d.group.as_ref().is_some_and(|to| {
                        to != g
                            && !moving
                                .iter()
                                .any(|&i| self.ed.doc.shapes[i].groups.contains(to))
                    }),
                    None => moving.iter().any(|&i| self.shown_group(i) != d.group),
                };
                if regroup {
                    if self.drop_layers(&moving, d.before, d.group.as_deref()) {
                        // (Dropped among a group's layers, they show there.)
                        if let (Some(g), Some(&i), None) = (
                            d.group.as_deref(),
                            self.uid_indices(&uids).first(),
                            d.onto,
                        ) && !self.run_open(g, i)
                        {
                            self.toggle_run(g, i);
                        }
                    }
                } else {
                    self.move_layers(&moving, d.before);
                }
            }
            return;
        }
        // The copy at the pointer.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(at) = at {
            let p = pal_ui(ui);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("layer-drag-ghost"),
            ));
            let galley =
                painter.layout_no_wrap(label, egui::FontId::proportional(13.0), p.on_faded_accent(0.75));
            let r = Rect::from_min_size(
                at + Vec2::new(12.0, -11.0),
                galley.size() + Vec2::new(16.0, 8.0),
            );
            painter.rect_filled(r, 5.0, p.accent.gamma_multiply(0.75));
            painter.galley(r.min + Vec2::new(8.0, 4.0), galley, p.on_faded_accent(0.75));
        }
        ui.ctx().request_repaint();
    }

    /// Stitch type and editing commands for the selection (context menus).
    /// Give the object with this uid the name typed for it in the Objects
    /// list (one undo step). Nothing typed, or the name it has: no change.
    pub(crate) fn rename_object(&mut self, uid: usize, name: &str) {
        let Some(i) = self.ed.doc.shapes.iter().position(|s| s.uid == uid) else {
            return;
        };
        let name = name.trim();
        let had = self.ed.names.get(i).cloned().unwrap_or_default();
        if name.is_empty() || name == had.strip_suffix(" (outline)").unwrap_or(&had) {
            return;
        }
        match self.structural(|d| d.rename(i, name)) {
            Ok(()) => {
                // (Writing the name can move objects in the list.)
                if let Some(at) = self.ed.doc.shapes.iter().position(|s| s.uid == uid) {
                    self.set_selection(&[at]);
                }
                self.ed.names = self.ed.doc.object_names();
                self.ws.status = tr!("Renamed to {name}.", name = name);
            }
            Err(e) => self.ws.status = tr!("Couldn't rename it: {error}.", error = e),
        }
    }

    /// What Rename (F2, and the menus') is for: the one object selected (or
    /// it and its own outline), or the group selected whole (as a click on
    /// its row or on the canvas selects it: the run of it that's listed).
    pub(crate) fn rename_target(&self) -> Option<RenameOf> {
        let subjects = self.subjects();
        let shapes = &self.ed.doc.shapes;
        if let [i] = subjects[..] {
            return Some(RenameOf::Object(shapes.get(i)?.uid));
        }
        let mut sel = self.sel_indices();
        sel.sort_unstable();
        let &first = sel.first()?;
        // (The innermost first: a group inside another is renamed when
        // it's what's selected.)
        shapes[first]
            .groups
            .iter()
            .rev()
            .filter(|g| !zigzag::editor::selection::one_thing(shapes, &self.group_members(g)))
            .find(|g| self.group_run(g, first) == sel)
            .map(|g| RenameOf::Group(g.clone(), shapes[first].uid))
    }

    /// Rename (F2, and the menus'): the name of what's selected as a field
    /// in Layers, to type a new one in. (Layers is brought out for it.)
    pub(crate) fn start_rename(&mut self) {
        if let Some(target) = self.rename_target() {
            self.start_rename_of(target);
        }
    }

    fn start_rename_of(&mut self, target: RenameOf) {
        let name = match &target {
            RenameOf::Object(uid) => {
                let Some(i) = self.ed.doc.shapes.iter().position(|s| s.uid == *uid) else {
                    return;
                };
                let label = self.ed.names.get(i).cloned().unwrap_or_default();
                label.strip_suffix(" (outline)").unwrap_or(&label).to_string()
            }
            RenameOf::Group(g, _) => self.group_label(g),
        };
        self.renaming = Some((target, name, true));
        self.dock.reveal(PanelId::Objects);
        let place = self.dock.place_of(self.dock.lead_of(PanelId::Objects));
        if place != Place::Float && self.dock_iconic(place) {
            self.dock_ui.flyout = Some(PanelId::Objects);
        }
    }

    /// Give group `g` the name typed for it in Layers (one undo step).
    /// Nothing typed, or the name it has: no change. Its id changes with
    /// its name, so whether its rows are open goes with it.
    pub(crate) fn rename_group(&mut self, g: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == self.group_label(g) {
            return;
        }
        let uids: Vec<usize> = self.sel_indices().iter().map(|&i| self.ed.doc.shapes[i].uid).collect();
        let mut new = String::new();
        match self.structural(|d| {
            new = d.rename_group(g, name)?;
            Ok(())
        }) {
            Ok(()) => {
                self.follow_group_rename(g, &new);
                self.ed.restore_selection(&uids);
                self.ed.names = self.ed.doc.object_names();
                self.ws.status = tr!("Renamed to {name}.", name = name);
            }
            Err(e) => self.ws.status = tr!("Couldn't rename it: {error}.", error = e),
        }
    }

    /// Keep the Layers rows and the group being edited across a rename
    /// in either direction, including Undo and Redo.
    pub(crate) fn follow_group_rename(&mut self, old: &str, new: &str) {
        if old == new {
            return;
        }
        if self.layout.expanded.remove(old) {
            self.layout.expanded.insert(new.to_owned());
        }
        if let Some(open) = self.layout.open_runs.remove(old) {
            self.layout.open_runs.insert(new.to_owned(), open);
        }
        for id in self.ed.isolated.iter_mut().filter(|id| id.as_str() == old) {
            *id = new.to_owned();
        }
    }
    /// What the thread can be told to do after an object, or after each of
    /// several (`bars`): each lit where all of them have it. Chosen, it's
    /// set on those without it, or taken off them all when it's lit.
    fn after_choices(&self, bars: &[AfterBar]) -> [AfterChoice; 4] {
        // (A cut and a stop each their own, as in the Stitch panel: both
        // can be set. The needle carried to the next, or the thread sewn
        // there: one or neither, and not with a cut.)
        [
            (Mark::Trim, tr("Trim After")),
            (Mark::Jump, tr("Jump to Next")),
            (Mark::Run, tr("Run to Next")),
            (Mark::Stop, tr("Stop")),
        ]
        .map(|(mark, label)| {
            let each: Vec<_> = bars.iter().map(|&bar| (bar, self.has_after(bar, mark))).collect();
            let on = !each.is_empty() && each.iter().all(|e| e.1);
            // (The last of its thread has nothing to set: the thread ends
            // there, so a cut or a stop comes to nothing in any file, and
            // there's nothing to go on to. What's set can still be taken
            // off.)
            let ends = |bar: &AfterBar| match mark {
                Mark::Jump | Mark::Run => bar.block_end,
                _ => bar.thread_end,
            };
            let offered = each.iter().any(|(bar, has)| *has || !ends(bar));
            let set = each
                .iter()
                .filter(|(_, has)| *has == on)
                .map(|&(bar, _)| match mark {
                    // (The next object's Trim Before: taken off there.)
                    Mark::Trim => match bar.next_cut {
                        Some(next) if on => (next, RowCommand::Before(false)),
                        _ => (bar.i, RowCommand::Trim(!on)),
                    },
                    Mark::Jump => (bar.i, RowCommand::Join((!on).then_some(Join::Jump))),
                    Mark::Run => (bar.i, RowCommand::Join((!on).then_some(Join::Run))),
                    _ => (bar.i, RowCommand::Stop(!on)),
                })
                .collect();
            AfterChoice { mark, label, on, set: offered.then_some(set) }
        })
    }

    /// Whether what `mark` stands for is set after `bar`'s object.
    fn has_after(&self, bar: AfterBar, mark: Mark) -> bool {
        let pr = &self.ed.doc.shapes[bar.i].params;
        let join = if bar.routed { Some(Join::Run) } else { pr.join };
        match mark {
            Mark::Trim => pr.trim == Some(true) || bar.next_cut.is_some(),
            Mark::Jump => join == Some(Join::Jump),
            Mark::Run => join == Some(Join::Run),
            _ => pr.stop == Some(true),
        }
    }

    /// What's sewn after object `i`, and what's set there.
    fn after_bar_of(&mut self, i: usize, cuts: &PlannedAfter, any_route: bool) -> AfterBar {
        let routed = any_route && self.routed_next(i).is_some();
        let shapes = &self.ed.doc.shapes;
        let (pr, uid) = (&shapes[i].params, shapes[i].uid);
        let own = pr.trim == Some(true) || pr.stop == Some(true) || routed || pr.join.is_some();
        // A cut that's asked for before the object sewn next (its Trim
        // Before): the same cut, shown here, where the thread is cut.
        // Whose it is, is that object's to say.
        let next_cut = cuts
            .cut_by
            .get(&uid)
            .and_then(|next| shapes.iter().position(|s| s.uid == *next))
            .filter(|&j| shapes[j].params.trim_before == Some(true))
            .filter(|_| !own);
        let block_end = cuts.change.contains_key(&uid) || cuts.end == Some(uid);
        // (Its block ends there for its own stop, with more of the same
        // thread after it: that's not the thread's end.)
        let stopped = pr.stop == Some(true) && cuts.change.get(&uid) == Some(&shapes[i].color);
        AfterBar {
            i,
            next_cut,
            routed,
            own,
            block_end,
            thread_end: block_end && !stopped,
            // Set by the person: blue. An agent's: as ZigZag's own (it's
            // the automatic choice made for them), as quiet as the count
            // beside it.
            by_agent: shapes[next_cut.unwrap_or(i)].params.agent_set == Some(true),
        }
    }

    /// [`Self::after_bar_of`] each of `of` that's stitched, in the order
    /// they're listed.
    fn after_bars(&mut self, of: &[usize]) -> Vec<AfterBar> {
        let cuts = self.planned_after();
        let any_route = self.ed.doc.shapes.iter().any(|s| s.params.via.is_some());
        let mut of = of.to_vec();
        of.sort_unstable();
        of.retain(|&i| self.ed.doc.shapes.get(i).is_some_and(|s| s.params.kind != Some(Kind::Skip) && !s.params.hidden()));
        of.into_iter().map(|i| self.after_bar_of(i, &cuts, any_route)).collect()
    }

    /// [`Self::after_choices`] as a small bar of buttons under a row's mark
    /// (as the canvas's bar under a selection): each named when pointed at,
    /// those set lit. What was clicked.
    fn after_bar(&self, ui: &mut egui::Ui, bars: &[AfterBar]) -> Option<Vec<(usize, RowCommand)>> {
        let p = pal_ui(ui);
        let mut command = None;
        let by_agent = bars.iter().all(|b| b.by_agent);
        // The buttons' size and the room between them, and how far in from a
        // button's edge its mark begins.
        const BUTTON: f32 = 26.0;
        const GAP: f32 = 4.0;
        const INK: f32 = 7.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        // Set for several at once: how many, as a heading over the buttons
        // (as over a menu's rows), in line with the first one's mark.
        if bars.len() > 1 {
            let wide = 4.0 * BUTTON + 3.0 * GAP;
            let (head, _) = ui.allocate_exact_size(Vec2::new(wide, 24.0), Sense::hover());
            let inside = head.shrink2(Vec2::new(INK, 0.0));
            let mut line = ui.new_child(
                egui::UiBuilder::new().max_rect(inside).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let words = trn!("{n} object", "{n} objects", n = bars.len());
            line.add(egui::Label::new(egui::RichText::new(words).size(11.0).color(p.secondary)).truncate());
            ui.painter().hline(inside.x_range(), head.bottom(), Stroke::new(1.0, p.separator));
            ui.add_space(GAP);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for AfterChoice { mark, label, on, set } in self.after_choices(bars) {
                let Some(choose) = set else {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::hover());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, false, label)
                    });
                    paint_mark(ui.painter(), r, mark, p.tertiary);
                    resp.on_hover_text(nothing_after());
                    continue;
                };
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, label)
                });
                if on {
                    ui.painter().rect_filled(r, 6.0, p.pressed);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, p.hover);
                }
                let ink = if on && !by_agent {
                    p.accent
                } else if on || resp.hovered() {
                    p.text
                } else {
                    p.secondary
                };
                paint_mark(ui.painter(), r, mark, ink);
                if resp.on_hover_text(label).clicked() {
                    command = Some(choose);
                }
            }
        });
        command
    }

    /// A row's stitch types, as a small bar, for the objects `of`: the
    /// first few that any of them can have, in the order they're kept in
    /// (the one in use always among them), and the rest under "…" (`more`
    /// keeps whether they're showing). The one picked: as in the Stitch
    /// panel, the one in use turns their stitching off.
    fn kind_bar(&self, ui: &mut egui::Ui, of: &[usize], more: egui::Id) -> Option<Kind> {
        const FEW: usize = 4;
        let shapes = || of.iter().filter_map(|&i| self.ed.doc.shapes.get(i));
        let kind = zigzag::editor::objects::shown_kind;
        let first = shapes().next().map(kind)?;
        let current = shapes().all(|s| kind(s) == first).then_some(first);
        let filled = shapes().any(|s| matches!(s.geometry, Geometry::Fill { .. }));
        let can: Vec<Vec<Kind>> = shapes().map(allowed_kinds).collect();
        let kinds: Vec<Kind> = in_order(&ALL_KINDS, &self.dock.stitch_order)
            .into_iter()
            .chain([Kind::Photo])
            .filter(|k| *k != Kind::Skip && can.iter().any(|c| c.contains(k)))
            .collect();
        let all = ui.data(|d| d.get_temp::<bool>(more)).unwrap_or(false);
        // (None put away where that would be only one, in "…"'s place.)
        let folds = kinds.len() > FEW + 1;
        let shown: Vec<Kind> = match kinds.iter().position(|&k| Some(k) == current) {
            _ if all || !folds => kinds.clone(),
            Some(at) if at >= FEW => {
                kinds[..FEW - 1].iter().copied().chain([kinds[at]]).collect()
            }
            _ => kinds[..FEW].to_vec(),
        };
        let mut picked = None;
        let tiles: Vec<Option<Kind>> =
            shown.into_iter().map(Some).chain(folds.then_some(None)).collect();
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for row in tiles.chunks(FEW + 1) {
            ui.horizontal(|ui| {
                for &k in row {
                    let Some(k) = k else {
                        let (icon, label) = if all {
                            (Icon::ChevronLeft, tr("Fewer Stitch Types"))
                        } else {
                            (Icon::More, tr("More Stitch Types"))
                        };
                        if icon_button(ui, icon, label, false, theme::PANEL_ICON).clicked() {
                            ui.data_mut(|d| d.insert_temp(more, !all));
                        }
                        continue;
                    };
                    let on = current == Some(k);
                    let mut r = kind_choice(ui, k, on);
                    if on {
                        r = r.on_hover_ui(|ui| {
                            ui.strong(kind_label(k));
                            ui.label(tr("Click again to turn its stitching off."));
                        });
                    } else {
                        r = r.on_hover_text(kind_help(k, filled));
                    }
                    if r.clicked() {
                        picked = Some(if on { Kind::Skip } else { k });
                    }
                }
            });
        }
        picked
    }

    /// A Compact row's menu (its ⋮, a right-click or a finger held on it):
    /// first what the row itself has no room for, for the layers `of` (its
    /// own, or the selection it's in), then the selection's. `rename`: the
    /// object or group of this row. `bars`: what the thread does after it,
    /// or after each of the selection it's in.
    /// Hidden or locked layers can be shown or unlocked here.
    fn row_menu_items(
        &mut self,
        ui: &mut egui::Ui,
        of: &[usize],
        rename: Option<RenameOf>,
        bars: &[AfterBar],
    ) -> Option<Vec<(usize, RowCommand)>> {
        use crate::flyout::{RowIcon, menu_heading, menu_row, menu_separator};
        ui.spacing_mut().item_spacing.y = 0.0;
        for (flag, set, unset, set_icon, unset_icon) in [
            (Flag::Hide, tr("Hide"), tr("Show"), Icon::EyeOff, Icon::Eye),
            (Flag::Lock, tr("Lock"), tr("Unlock"), Icon::Lock, Icon::Lock),
        ] {
            let on = self.flagged(of, flag);
            let (label, icon) = if on { (unset, unset_icon) } else { (set, set_icon) };
            if menu_row(ui, RowIcon::Icon(icon), label, "", false, true).clicked() {
                self.set_flag(of, flag, !on);
                ui.close();
            }
        }
        let mut command = None;
        let choices = self.after_choices(bars);
        if choices.iter().any(|c| c.set.is_some()) {
            menu_separator(ui);
            menu_heading(ui, if bars.len() > 1 { tr("After each object") } else { tr("After this object") });
            for AfterChoice { mark, label, on, set: choose } in choices {
                let row = menu_row(ui, RowIcon::Mark(mark), label, "", on, choose.is_some());
                match choose {
                    Some(choose) if row.clicked() => {
                        command = Some(choose);
                        ui.close();
                    }
                    Some(_) => {}
                    None => {
                        row.on_hover_text(nothing_after());
                    }
                }
            }
        }
        if of.iter().any(|&i| self.free(i)) {
            menu_separator(ui);
            self.object_menu_items(ui, rename);
        } else if let Some(target) = rename {
            self.rename_row(ui, target);
        }
        command
    }

    fn rename_row(&mut self, ui: &mut egui::Ui, target: RenameOf) {
        use crate::flyout::{RowIcon, menu_row};
        if menu_row(ui, RowIcon::Icon(Icon::Pencil), tr("Rename"), "", false, true).clicked() {
            self.start_rename_of(target);
            ui.close();
        }
    }

    pub(crate) fn object_menu_items(&mut self, ui: &mut egui::Ui, row: Option<RenameOf>) {
        use crate::commands::Action as A;
        use crate::flyout::{RowIcon, menu_heading, menu_row, menu_separator};
        let Some(i) = self.sel_index() else {
            if let Some(target) = row {
                self.rename_row(ui, target);
            } else {
                ui.label(tr("Nothing selected"));
            }
            return;
        };
        ui.set_min_width(240.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        // Stitch types, each with its icon; a square beside the current one.
        menu_heading(ui, tr("Stitch Type"));
        let current = zigzag::editor::objects::shown_kind(&self.ed.doc.shapes[i]);
        for k in allowed_kinds(&self.ed.doc.shapes[i]) {
            if menu_row(ui, RowIcon::Kind(k), kind_label(k), "", current == k, true).clicked() {
                self.set_kind_selected(k);
                ui.close();
            }
        }
        menu_separator(ui);
        self.action_row(
            ui,
            A::Duplicate,
            tr("Duplicate"),
            RowIcon::Icon(Icon::Duplicate),
        );
        self.action_row(ui, A::Copy, tr("Copy"), RowIcon::None);
        self.action_row(ui, A::Paste, tr("Paste"), RowIcon::None);
        menu_separator(ui);
        self.action_row(ui, A::Group, tr("Group"), RowIcon::None);
        self.action_row(ui, A::Ungroup, tr("Ungroup"), RowIcon::None);
        // Show the keyboard shortcut only when it would rename this row.
        if let Some(target) = row.filter(|t| self.rename_target().as_ref() != Some(t)) {
            self.rename_row(ui, target);
        } else {
            self.action_row(ui, A::Rename, tr("Rename"), RowIcon::Icon(Icon::Pencil));
        }
        menu_separator(ui);
        self.action_row(ui, A::FlipH, tr("Flip Horizontal"), RowIcon::Icon(Icon::FlipH));
        self.action_row(ui, A::FlipV, tr("Flip Vertical"), RowIcon::Icon(Icon::FlipV));
        // The arrows point where it goes in the Layers list.
        let (last, first) = if self.layers_sewn() {
            (Icon::ArrowDown, Icon::ArrowUp)
        } else {
            (Icon::ArrowUp, Icon::ArrowDown)
        };
        self.action_row(ui, A::BringToFront, tr("Sew Last"), RowIcon::Icon(last));
        self.action_row(ui, A::SendToBack, tr("Sew First"), RowIcon::Icon(first));
        // Re-read the active selection in case an action above reordered or
        // changed the document.
        let Some(i) = self.sel_index() else {
            return;
        };
        // One path drawing several shapes: offer to split it up.
        let compound = match &self.ed.doc.shapes[i].geometry {
            zigzag::svg::Geometry::Fill { rings, .. } => rings.len() > 1,
            zigzag::svg::Geometry::Stroke { lines, .. } => lines.len() > 1,
        };
        let release = compound && self.ed.doc.lettering(i).is_none();
        let merge = self.action_enabled(A::MergeRuns);
        if release || merge {
            menu_separator(ui);
            if release
                && self.action_row(
                    ui,
                    A::ReleaseCompound,
                    tr("Release Compound Path"),
                    RowIcon::None,
                )
            {
                return;
            }
            if merge
                && self.action_row(ui, A::MergeRuns, tr("Merge Run Segments"), RowIcon::None)
            {
                return;
            }
        }
        // A shape drawn round others: make it go around them.
        if let Some(label) = self.menu_label(A::UseAsShapeAround) {
            menu_separator(ui);
            if self.action_row(ui, A::UseAsShapeAround, &label, RowIcon::Icon(Icon::Link)) {
                return;
            }
        }
        // A shape put around a design: leave it as it is.
        if self.can_unlink() {
            menu_separator(ui);
            if self.action_row(ui, A::UnlinkShape, tr("Unlink Shape"), RowIcon::Icon(Icon::Link)) {
                return;
            }
        }
        // Its stitches, one by one; and, once they've been edited, the way
        // back to the ones its shape and settings give it.
        let edit_stitches = self.can_edit_stitches();
        let discard_stitches = self.has_stitch_edits();
        if edit_stitches || discard_stitches {
            menu_separator(ui);
            if edit_stitches
                && self.action_row(ui, A::EditStitches, tr("Edit Stitches"), RowIcon::None)
            {
                return;
            }
            if discard_stitches
                && self.action_row(
                    ui,
                    A::DiscardStitchEdits,
                    tr("Discard Stitch Edits"),
                    RowIcon::None,
                )
            {
                return;
            }
        }
        if self.ed.doc.shapes[i].outline || self.outline_index(i).is_some() {
            if self.action_row(ui, A::DetachOutline, tr("Detach Outline"), RowIcon::None) {
                return;
            }
        }
        // A filled shape with no outline yet: offer one.
        if self.can_outline(i) {
            menu_separator(ui);
            if self.action_row(
                ui,
                A::AddOutline,
                tr("Add Outline"),
                RowIcon::Icon(Icon::AddOutline),
            ) {
                return;
            }
        } else if self.outline_index(i).is_some() {
            menu_separator(ui);
            if self.action_row(
                ui,
                A::RemoveOutline,
                tr("Remove Outline"),
                RowIcon::Icon(Icon::NoOutline),
            ) {
                return;
            }
        }
        menu_separator(ui);
        if menu_row(ui, RowIcon::Icon(Icon::Close), tr("Delete"), "", false, true).clicked() {
            self.delete_selection();
            ui.close();
        }
    }

    /// The design's issues, a list scrolling within `max_h`: each one's
    /// object (point at it to ring it on the canvas, click it to select it
    /// and bring it into view), what's wrong, and the limit it was
    /// found by, and a link to its page in the guide; dividers between.
    /// (Those hidden with the menu's Hide All aren't listed.)
    pub(crate) fn issues_body(&mut self, ui: &mut egui::Ui, max_h: f32) {
        let p = pal_ui(ui);
        let hidden = if self.dock_ui.show_hidden { self.ed.ignored.clone() } else { Vec::new() };
        if self.ed.issues.is_empty() && hidden.is_empty() {
            let mut show = false;
            egui::Frame::new().inner_margin(ISSUE_PAD).show(ui, |ui| {
                if self.ed.ignored.is_empty() {
                    caption(ui, tr("No problems found."));
                } else {
                    // (Where the ignored ones went, and the way back to them.)
                    ui.horizontal_wrapped(|ui| {
                        caption(ui, trn!("No problems found ({n} ignored).", "No problems found ({n} ignored).", n = self.ed.ignored.len()));
                        show = ui
                            .link(egui::RichText::new(tr("Show")).size(11.5))
                            .on_hover_text(tr("List the issues ignored in this design too, greyed, each with Restore"))
                            .clicked();
                    });
                }
            });
            if show {
                self.dock_ui.show_hidden = true;
            }
            return;
        }
        let mut pick = None;
        let mut to_limits = false;
        let mut guide: Option<&'static str> = None;
        let mut act: Option<(usize, crate::issue_spot::IssueAct)> = None;
        // (Those hidden, when they're shown: after the rest, greyed, each
        // with Restore in place of its fixes.)
        let listed = self.ed.issues.len();
        let mut unhide = None;
        let mut hide = None;
        let mut rows = self.ed.issues.clone();
        rows.extend(hidden);
        let can_ask = self.can_ask_agent(ui.ctx());
        let busy = self.agent.running() || self.dock_ui.auto_fixing.is_some();
        // (What Fix All just did, and that the rest are left to choose for:
        // its button goes once there's nothing more it can fix.)
        if let Some((tab, rev, said)) = &self.dock_ui.fix_said
            && *tab == self.session.rec
            && *rev == self.ed.doc.rev()
            && self.dock_ui.auto_fixing.is_none()
        {
            egui::Frame::new().inner_margin(ISSUE_PAD).show(ui, |ui| {
                ui.set_width(ui.available_width());
                caption(ui, said);
            });
            divider(ui);
        }
        let list = egui::ScrollArea::vertical()
            .id_salt("issues")
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (k, issue) in rows.iter().enumerate() {
                    if k > 0 {
                        divider(ui);
                    }
                    let (c, icon) = match issue.level {
                        Level::Error => (p.error, Icon::Warning),
                        Level::Warning => (p.warning, Icon::Warning),
                        Level::Info => (p.secondary, Icon::Info),
                    };
                    let is_hidden = k >= listed;
                    let stitches = self.issue_stitches(issue);
                    let (c, name_c, text_c) = if is_hidden { (p.tertiary, p.secondary, p.tertiary) } else { (c, p.text, p.secondary) };
                    use crate::issue_spot::IssueAct;
                    // The whole row shows its issue: a wash under it when
                    // pointed at (painted once its size is known). Its
                    // buttons are drawn on it, and take their own clicks.
                    let wash = ui.painter().add(egui::Shape::Noop);
                    let limit = zigzag::checks::limit_for(issue);
                    let page = zigzag::checks::guide_for(issue);
                    let fixes = if is_hidden { Vec::new() } else { self.issue_fixes(issue) };
                    let name = issue
                        .shape
                        .and_then(|i| self.ed.names.get(i).cloned())
                        .unwrap_or_else(|| tr("Design").to_string());
                    let agent = self.agent.kind.name();
                    let row = ui.scope_builder(
                        egui::UiBuilder::new().id_salt(("issue", k)).sense(Sense::click()),
                        |ui| {
                            egui::Frame::new().inner_margin(ISSUE_PAD).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = theme::space::S;
                                    // (As tall as the name's line, whose
                                    // icons set its height: in line with
                                    // the name.)
                                    const LINE: f32 = 20.0;
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(theme::STATUS_ICON, LINE), Sense::hover());
                                    icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(theme::STATUS_ICON)), icon, c);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = theme::space::XS;
                                        // Whose it is, and at the line's end
                                        // what else there is to do about it,
                                        // as icons: see it, ask the agent,
                                        // read about it, move its limit.
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(egui::RichText::new(&name).size(12.5).color(name_c))
                                                    .selectable(false)
                                                    .truncate(),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                const ICON: f32 = 20.0;
                                                if let Some(f) = limit {
                                                    let v = (f.get)(&self.prefs.limits);
                                                    let said = match f.unit {
                                                        None => format!("{} {}", crate::units::field_text(v), crate::units::current().suffix()),
                                                        Some(unit) => format!("{v:.0} {unit}"),
                                                    };
                                                    let r = crate::theme::icon_control(ui, Icon::ViewOptions, tr("Adjust Limit"), false, ICON).on_hover_text(tr!(
                                                        "{name}: {value}. Change where the checks draw the line, in Settings › Checks",
                                                        name = tr(f.label),
                                                        value = said
                                                    ));
                                                    if r.clicked() {
                                                        to_limits = true;
                                                    }
                                                }
                                                if let Some(page) = page {
                                                    let r = crate::theme::icon_control(ui, Icon::Book, tr("About Issue"), false, ICON)
                                                        .on_hover_text(tr("What this is and how to fix it, on zigzag.diy"));
                                                    if r.clicked() {
                                                        guide = Some(page);
                                                    }
                                                }
                                                if can_ask && !is_hidden {
                                                    let r = ui
                                                        .add_enabled_ui(!busy, |ui| {
                                                            theme::icon_control(ui, Icon::Sparkle, &tr!("Ask {agent}", agent = agent), false, ICON)
                                                        })
                                                        .inner
                                                        .on_hover_text(tr!("Ask {agent} to fix this in the design", agent = agent));
                                                    if r.clicked() {
                                                        act = Some((k, IssueAct::Ask));
                                                    }
                                                }
                                                let r = crate::theme::icon_control(ui, Icon::Eye, tr("View Issue"), false, ICON)
                                                    .on_hover_text(tr("Show it on the canvas: what's wrong lit up, the rest faded back"));
                                                if r.clicked() {
                                                    act = Some((k, IssueAct::View));
                                                }
                                            });
                                        });
                                        if let Some(range) = &stitches {
                                            ui.add(egui::Label::new(egui::RichText::new(range)
                                                .font(theme::semibold(12.0)).color(p.accent)).selectable(false));
                                        }
                                        ui.add(
                                            egui::Label::new(egui::RichText::new(zigzag::checks::display_message(&issue.message)).size(12.0).color(text_c))
                                                .wrap()
                                                .selectable(false),
                                        );
                                        // Each way of fixing it, the usual
                                        // one first, on one line.
                                        if is_hidden {
                                            ui.add_space(6.0);
                                            ui.spacing_mut().button_padding = Vec2::new(9.0, 2.0);
                                            if crate::issue_spot::pill(ui, tr("Restore"), 11.5, p.text, p.hover, !busy).on_hover_text(tr("List this issue again")).clicked() {
                                                unhide = Some(k);
                                            }
                                        }
                                        // Each way of fixing it, then Ignore,
                                        // for one it's fine as it is.
                                        if !is_hidden {
                                            ui.add_space(6.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(theme::space::S, theme::space::XS);
                                                ui.spacing_mut().button_padding = Vec2::new(9.0, 2.0);
                                                for (n, (fix, what)) in fixes.iter().enumerate() {
                                                    let main = n == 0 && crate::issue_spot::automatic_fix(issue, &fixes).is_some();
                                                    let (fg, fill) = if main { (p.on_accent(), p.accent) } else { (p.text, p.hover) };
                                                    if crate::issue_spot::pill(ui, &crate::issue_spot::fix_label(*fix), 11.5, fg, fill, !busy).on_hover_text(what).clicked() {
                                                        act = Some((k, IssueAct::Fix(*fix)));
                                                    }
                                                }
                                                if crate::issue_spot::pill(ui, tr("Ignore"), 11.5, p.secondary, p.hover, !busy)
                                                    .on_hover_text(tr("Ignore this issue, in this design: Fix Issues and agents leave it alone"))
                                                    .clicked()
                                                {
                                                    hide = Some(k);
                                                }
                                            });
                                        }
                                    });
                                });
                            });
                        },
                    );
                    let r = row.response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Issue: {name}", name = name)));
                    if r.clicked() {
                        pick = Some(k);
                    }
                    if stitches.is_some() {
                        ui.painter().set(wash, egui::Shape::rect_filled(r.rect, 0.0, p.accent.gamma_multiply(0.09)));
                    }
                    if r.contains_pointer() {
                        ui.painter().set(wash, egui::Shape::rect_filled(r.rect, 0.0, p.hover));
                        self.dock_ui.issue_hovered = Some(issue.clone());
                    }
                }
            });
        // (A list is as tall as its issues were the frame before: when they
        // change, or it's first shown, it's a frame short of them, the last
        // line cut off at the foot. Drawn again at once, at its size.)
        if list.content_size.y.min(max_h) > list.inner_rect.height() + 0.5 {
            ui.ctx().request_repaint();
        }
        if to_limits {
            self.open_settings(crate::settings::Section::Checks);
        }
        if let Some(k) = unhide {
            self.restore_issues(std::slice::from_ref(&rows[k]));
            return;
        }
        if let Some(k) = hide {
            self.ignore_issues(std::slice::from_ref(&rows[k]));
            return;
        }
        if let Some(page) = guide {
            crate::agent::open_web(ui.ctx(), &zigzag::checks::guide_url_in(page, zigzag::i18n::language()));
        } else if let Some((k, a)) = act {
            self.issue_act(ui.ctx(), &rows[k], a);
        } else if let Some(k) = pick {
            self.show_issue(&rows[k]);
        }
    }

    // ------------------------------------------------------------ right dock

    /// What the Stitch panel's header shows: the selection and its stitches.
    /// Whether what's selected has several stitch types (see
    /// `stitch_body`, which has no settings for those).
    fn several_kinds(&self) -> bool {
        if self.sel_indices().len() < 2 {
            return false;
        }
        let kind = |i: usize| self.ed.doc.shapes[i].params.stitch_style();
        let of = self.subjects();
        of.iter().any(|&i| kind(i) != kind(of[0]))
    }

    pub(crate) fn stitch_header(&self) -> Option<(String, String)> {
        let i = self.sel_index()?;
        let mut sel = self.sel_indices();
        let count = sel.len();
        let what = if count > 1 {
            sel.sort_unstable();
            match self.ed.doc.shapes[i]
                .groups
                .iter()
                // (The group, or the run of it that Layers lists as one.)
                .find(|g| self.group_members(g) == sel || self.group_run(g, i) == sel)
            {
                Some(g) => trn!(
                    "{group} · {n} object",
                    "{group} · {n} objects",
                    n = count,
                    group = self.group_label(g)
                ),
                None => trn!("{n} object", "{n} objects", n = count),
            }
        } else {
            self.ed.names.get(i).cloned().unwrap_or_default()
        };
        // (A shape selected with its own outline is the shape.)
        let subjects = self.subjects();
        let what = match self.outline_only(&subjects) {
            Some(o) => {
                sel = vec![o];
                self.ed.names.get(o).cloned().unwrap_or_default()
            }
            None if count > 1 && subjects.len() == 1 => self.ed.names.get(subjects[0]).cloned().unwrap_or_default(),
            _ => what,
        };
        // A single needle is numbered in the whole stitch-out. Otherwise
        // the count belongs to the selected objects, as in Layers.
        let count = match self.ws.picked_stitch(&self.ed) {
            Some(at) => {
                let total = self.ed.design.stitch_count();
                trn!(
                    "{at} of {count} stitch",
                    "{at} of {count} stitches",
                    n = total,
                    at = fmt_int(at),
                    count = fmt_int(total)
                )
            }
            None => {
                let stitches: usize = sel.iter()
                    .map(|&j| self.ed.design.per_shape.get(j).copied().unwrap_or(0))
                    .sum();
                trn!("{count} stitch", "{count} stitches", n = stitches, count = fmt_int(stitches))
            }
        };
        Some((what, count))
    }

    fn stitch_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        let p = pal_ui(ui);
        let subjects = self.stitch_subjects();
        let Some(&i) = subjects.first() else {
            let collapse = self.dock.stitch_types_collapse;
            stitch_type_guide(ui, collapse, &mut self.dock.stitch_order);
            return;
        };
        let selected = self.sel_indices();
        if let Some((index, id)) = selected.iter()
            .find_map(|&j| Some((j, self.ed.doc.trace_id(j)?.to_owned())))
        {
            let single = selected.iter().all(|&j| self.ed.doc.trace_id(j) == Some(&id));
            let photo = self.ed.doc.shapes[index].photo.is_some();
            if single {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Edit Trace")).clicked() {
                        self.edit_trace(index);
                    }
                    if ui.button(tr("Convert to Stitches")).clicked() {
                        self.convert_trace(&id);
                    }
                });
                if !photo {
                    theme::caption(ui, crate::app::live_trace_hint());
                }
            } else {
                theme::caption(ui, tr("Convert to Stitches"));
            }
            if !single || !photo || self.ed.doc.trace_id(index).is_none() {
                return;
            }
        }
        // (The step of an appliqué broken apart that every one selected
        // sews, when they all sew the same one; `None` for mixed.)
        let steps_alike = {
            let first = self.ed.doc.shapes[i].params.step;
            subjects.iter().all(|&j| self.ed.doc.shapes[j].params.step == first).then_some(first)
        };
        let count = subjects.len();
        let shown_kind = |j: usize| zigzag::editor::objects::shown_kind(&self.ed.doc.shapes[j]);
        let current = shown_kind(i);
        // (All selected sewn the same way: then clicking it again turns them
        // off. Mixed, none is the one in use, and any of them makes all
        // those that can be sewn so this type.)
        let all_current = subjects
            .iter()
            .all(|&j| shown_kind(j) == current);
        // The stitch type: the main decision for every object. For multi-
        // selection, count how many selected objects can take each kind.
        let n_fills = subjects
            .iter()
            .filter(|&&j| matches!(self.ed.doc.shapes[j].geometry, Geometry::Fill { .. }))
            .count();
        // (Only what was brought in as a photo can be one: it has the picture.)
        let n_photos = subjects.iter().filter(|&&j| self.ed.doc.shapes[j].photo.is_some()).count();
        let photo_sewn = subjects.iter().any(|&j| {
            let s = &self.ed.doc.shapes[j];
            s.photo.is_some() && s.params.kind == Some(Kind::Photo)
        });
        // A pair of open lines can become a ripple. Put it in the
        // otherwise unavailable Contour slot, both before and after joining.
        let rail_ripple = all_current && current == Kind::Ripple;
        let make_ripple = !rail_ripple && self.ed.doc.can_make_ripple(&subjects);
        let takes = |k: Kind| match k {
            Kind::Satin | Kind::Run | Kind::Blanket | Kind::Couching | Kind::Manual | Kind::Skip => count,
            Kind::Photo => n_photos,
            Kind::Ripple if make_ripple || rail_ripple => count,
            _ => n_fills,
        };
        let filled = matches!(self.ed.doc.shapes[i].geometry, Geometry::Fill { .. });
        let on_its_line = crate::app::satin_on_its_line(&self.ed.doc.shapes[i]);
        let mut kind_clicked = None;
        let how = self.advanced_rows("stitch");
        let fewer_kinds = self.prefs.compact && how == (Advanced::Folded { open: false });
        // Tiles in four even columns that fill the width; three in a
        // narrow panel, so each name has room.
        let gap = theme::space::XS;
        let cols = if theme::narrow(ui) { 3 } else { 4 };
        let tile_w = ((ui.available_width() - (cols - 1) as f32 * gap) / cols as f32).floor();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            // (Every type, always in the same place: the ones this object
            // can't take are dimmed, and say why.)
            // (In the order the row has them, as dragged there. No tile for
            // Off: the stitch type in use, clicked again, turns it off.)
            // (And, last, a photo's own: only where there's one selected.)
            let kinds: Vec<Kind> =
                crate::widgets::in_order(&crate::widgets::ALL_KINDS, &self.dock.stitch_order)
                    .into_iter()
                    .filter(|&k| k != Kind::Skip)
                    .map(|k| if k == Kind::Contour && (make_ripple || rail_ripple) { Kind::Ripple } else { k })
                    .chain((n_photos > 0).then_some(Kind::Photo))
                    .collect();
            // (In the Compact layout, the first two rows of them until More's
            // clicked, the one in use in the last place if it's past it.)
            // (Mixed, the last place is for what says so.)
            let few = if fewer_kinds { 2 * cols } else { kinds.len() };
            let mut shown: Vec<Option<Kind>> = match kinds.iter().position(|&k| k == current) {
                _ if !all_current && fewer_kinds => kinds[..few - 1].iter().copied().map(Some).collect(),
                Some(at) if at >= few => {
                    kinds[..few - 1].iter().copied().chain([current]).map(Some).collect()
                }
                _ => kinds[..few.min(kinds.len())].iter().copied().map(Some).collect(),
            };
            if !all_current {
                shown.push(None);
            }
            for row in shown.chunks(cols) {
                ui.horizontal(|ui| {
                    for &k in row {
                        let Some(k) = k else {
                            crate::widgets::several_kinds_tile(ui, tile_w, 52.0).on_hover_text(tr(
                                "The selected objects have different stitch types. Pick one to use it for all of them.",
                            ));
                            continue;
                        };
                        let n = takes(k);
                        if n == 0 {
                            kind_tile(ui, k, false, false, tile_w, 52.0)
                                .on_hover_text(crate::widgets::kind_unavailable(k));
                        } else {
                            let on = all_current && k == current;
                            let r = kind_tile(ui, k, on, true, tile_w, 52.0);
                            let r = if k == Kind::Ripple && make_ripple && count == 2 {
                                r.on_hover_text(tr("Join both lines into one path using the first thread."))
                            } else if on {
                                r.on_hover_text(format!(
                                    "{}\n{}",
                                    kind_help(k, filled),
                                    tr("Click again to turn its stitching off.")
                                ))
                            } else if n < count {
                                r.on_hover_text(format!(
                                    "{}\n{}",
                                    kind_help(k, filled),
                                    tr!(
                                        "{n} of the {count} selected can have this stitch type.",
                                        n = n,
                                        count = count
                                    )
                                ))
                            } else {
                                r.on_hover_text(kind_help(k, filled))
                            };
                            // (What picking it does to a photo, before it's picked.)
                            let r = if k == Kind::Manual && photo_sewn {
                                r.on_hover_text(tr(
                                    "A photo becomes its needle points, to edit one by one: it's no longer sewn again from its picture.",
                                ))
                            } else {
                                r
                            };
                            if r.clicked() {
                                kind_clicked = Some(if on { Kind::Skip } else { k });
                            }
                        }
                    }
                });
            }
        });
        if all_current && current == Kind::Skip {
            caption(ui, tr("Off: not stitched. Pick a stitch type to stitch it."));
        }
        // A satin that's sewn as a fill (too wide, say) says so here, by the
        // type it's set to, not down among the other notes. (Under its Shape
        // and Direction rows, where it has them: a border has none of it,
        // and a row clicked stays where it is.)
        let satin_said = (all_current && current == Kind::Satin).then(|| self.satin_said(i, count));
        let shape_row = filled && {
            let s = &self.ed.doc.shapes[i];
            s.satin_guides.is_none() || !s.params.is_border()
        };
        if let Some(said) = satin_said.as_ref().filter(|_| !shape_row)
            && said.show(ui)
        {
            self.narrow_to_satin_selected();
            return;
        }
        if let Some(k) = kind_clicked {
            if k == Kind::Ripple && make_ripple {
                self.ripple_selected();
            } else {
                self.set_kind_selected(k);
            }
            return;
        }
        // Mixed, they've no settings in common: a fill's spacing is between
        // its rows, a blanket stitch's between its prongs. (There are more
        // types to pick from, in the Compact layout.) What the thread does
        // between them is the same whatever their types.
        // (Not of those that aren't stitched: no thread comes to them.)
        let sewn: Vec<usize> = subjects
            .iter()
            .copied()
            .filter(|&j| self.ed.doc.shapes[j].params.kind != Some(Kind::Skip))
            .collect();
        if !all_current {
            let left_out = if sewn.is_empty() { 0 } else { self.sewing_rows(ui, &sewn, how) };
            let more = self.prefs.compact
                || left_out > 0
                || (how == (Advanced::Folded { open: true }) && !sewn.is_empty());
            self.show_more(ui, "stitch", how, more);
            return;
        }
        // The thread color is picked from the swatch in the tool strip.
        let f = self.ed.doc.settings.fabric();
        // (An appliqué's step before its cover has no settings here: one
        // line under the stitch types, not two with nothing between.)
        let bare = current == Kind::Applique
            && steps_alike.flatten().is_some_and(|s| s != zigzag::params::AppliqueStep::Cover);
        if !bare {
            theme::section_break(ui);
        }

        // (How far a shape is from the design it was put around, and the
        // gap it leaves round it. An appliqué's: on the whole appliqué.)
        let around = if current != Kind::Applique || steps_alike == Some(None) {
            self.ws.around_distances(&self.ed, &subjects)
        } else {
            Vec::new()
        };
        let gaps = if around.is_empty() { Vec::new() } else { self.ws.around_gaps() };
        // (Only one made by Add Appliqué Around has the appliqué's rows: a
        // shape put around otherwise keeps a shape's, whatever it's sewn as.)
        // (Cut out all the same, as a fill, say: a shape's, so it can be
        // filled again.)
        let applique_around = current == Kind::Applique
            && !around.is_empty()
            && self.ws.around_applique()
            && gaps.iter().all(Option::is_none);
        let background = if around.is_empty() { None } else { self.ws.around_background() };
        let drawn = (!around.is_empty() && self.ws.around_drawn() && background.is_none())
            .then(|| self.linked_names(&subjects).join(", "));
        // (Above everything else, a Pattern Fill's pattern too: the shape's
        // own rows, before how it's sewn.)
        let around_first = current == Kind::Motif && !around.is_empty();
        if around_first {
            let (mut distance, mut gap_to, mut margin_to) = (None, None, None);
            let of: Vec<usize> = subjects.iter().map(|&j| self.ed.doc.shapes[j].uid).collect();
            theme::basic_form(ui, "around-form", (self.active_tab(), of), how, |fm| {
                around_rows(fm, applique_around, &around, &gaps, drawn.as_deref(), background, &mut distance, &mut gap_to, &mut margin_to);
            });
            if let Some(mm) = margin_to {
                self.ws.show_background_margin(&mut self.ed, mm * 10.0);
            }
            if let Some(mm) = distance {
                self.ws.show_around(&mut self.ed, mm * 10.0);
            }
            if let Some(gap) = gap_to {
                self.ws.show_around_gap(&mut self.ed, gap.map(|mm| mm * 10.0));
            }
        }
        if current == Kind::Motif && self.pattern_controls(ui, &subjects) {
            return;
        }
        // The remaining controls depend on how the pattern is sewn.
        let current = self.ed.doc.shapes[i].params.kind.unwrap_or(Kind::Fill);
        let default_width = design::default_satin_width(&self.ed.doc.shapes[i]);
        // Only a satin needs its width (worked out once, not every frame;
        // not at all while its text is being typed, when every keystroke
        // would mean finding the rails of every letter again; and not
        // before its stitches are planned: see `satin_info_shown`).
        let satin_width = if current == Kind::Satin
            && !self.typing_into(i)
            && self.ed.doc.shapes[i].stitches.is_none()
        {
            self.satin_info_shown(i)
                .map_or(default_width, |info| info.mean_width)
        } else if current == Kind::Satin {
            default_width
        } else {
            0.0
        };
        // How many padding layers fit under it, once they're worked out.
        let pads_fit = (count == 1
            && current == Kind::Satin
            && self.ed.doc.shapes[i].params.satin_pads() > 0
            && !self.typing_into(i)
            && self.ed.doc.shapes[i].stitches.is_none())
        .then(|| self.satin_info_shown(i))
        .flatten()
        .filter(|info| !info.rails.is_empty())
        .map(|info| info.pads_fit);
        // (Sewn as a fill, it has none, whatever it's set to.)
        let raisable = current == Kind::Satin && !self.raisable().is_empty();
        let mut pad_outlines = self.ws.view_tools.pad_outlines;
        // (What the settings are of, for where their rows are.)
        let uids: Vec<usize> = subjects.iter().map(|&j| self.ed.doc.shapes[j].uid).collect();
        let of = (self.active_tab(), uids, current);
        let mut to_satin_direction = false;
        // What was chosen in the Row Shape menu.
        let mut laying: Option<RowsChoice> = None;
        // (Not looked for where it isn't shown.)
        let laid = if zigzag::editor::tools::select::sewn_at_an_angle(&self.ed.doc.shapes[i]) {
            let fills: Vec<usize> = std::iter::once(i)
                .chain(self.sewn_alike(i))
                .filter(|&j| zigzag::editor::tools::select::sewn_at_an_angle(&self.ed.doc.shapes[j]))
                .collect();
            self.laid_rows(ui, &fills)
        } else {
            Some(Laid::Straight)
        };
        // (Their angles as they were, to turn the lines of those whose
        // angle is set.)
        let angles_were: Vec<(usize, f64)> =
            subjects.iter().map(|&j| (j, self.ed.doc.shapes[j].params.fill_angle())).collect();
        let color_now = self.ed.doc.shapes[i].color;
        let mixed_threads = subjects.iter().any(|&j| self.ed.doc.shapes[j].color != color_now);
        let mut pick_thread = None;
        // (As it was, to tell what's changed for the rest of the selection.)
        let was = (count > 1).then(|| self.ed.doc.shapes[i].params.clone());
        // (The cloth each photo is for, as it was: its thread goes with it.)
        // (By uid: what's set of their sewing can put them in another order.)
        let cloths_were: Vec<(usize, bool)> = subjects
            .iter()
            .filter(|&&j| current == Kind::Photo && self.ed.doc.shapes[j].params.kind == Some(Kind::Photo))
            .map(|&j| (self.ed.doc.shapes[j].uid, self.ed.doc.shapes[j].params.dark == Some(true)))
            .collect();
        let mixed = {
            let shapes = &self.ed.doc.shapes;
            let rest: Vec<_> = subjects[1..].iter().map(|&j| &shapes[j]).collect();
            Mixed::of(&shapes[i], &rest, &f)
        };
        let guided_satin = self.ed.doc.shapes[i].satin_guides.is_some();
        // (Its stitch directions: one satin's at a time.)
        let directs = count == 1 && self.ws.selected_satin_guides(&self.ed) == Some(i);
        let suggested = directs.then(|| self.ws.suggested_satin_guides(&self.ed, i)).flatten();
        let stored = self.ed.doc.shapes[i].satin_guides.as_ref();
        let line_count = suggested.as_deref().or(stored).map_or(0, |g| g.angle_lines.len());
        let divided = stored.is_some_and(|g| !g.slice_lines.is_empty());
        let resettable = stored.is_some_and(|g| {
            divided || g.hide_joins || !g.angle_lines.is_empty() || g.unread.is_some() || g.invalid
        });
        let drawing = directs && self.ws.active_satin_guide_tool(&self.ed, i) == Some(false);
        let mut direction = None;
        let mut narrow = false;
        let mut satin = SatinControls {
            on_line: on_its_line && !mixed.has(Setting::Border),
            ..Default::default()
        };
        if current == Kind::Satin && (mixed.has(Setting::EdgeA) || mixed.has(Setting::EdgeB)) {
            let first = self.ed.doc.shapes[i].params.satin_edges() != [0.; 2];
            satin.mixed_edges = subjects[1..].iter().any(|&j| {
                (self.ed.doc.shapes[j].params.satin_edges() != [0.; 2]) != first
            });
        }
        // (A contour's own points: one object's at a time.)
        let placed = count == 1 && self.subjects().len() == 1;
        let middle = design::contour_middle(&self.ed.doc.shapes[i])
            .map(|at| design::contour_middle_from(&self.ed.doc.shapes[i], at));
        let bends = design::contour_bends(&self.ed.doc.shapes[i]);
        let joining = self.ws.view_tools.marker_pick == Some(crate::view_tools::Marker::Join);
        let mut place: Option<(crate::view_tools::Marker, bool)> = None;
        // (A Pattern Fill's are above its pattern: see there.)
        let around_here = !around_first;
        let mut distance = None;
        let mut gap_to: Option<Option<f64>> = None;
        let mut margin_to: Option<f64> = None;
        // (A blanket stitch's prongs: the way an open line of them goes, end
        // to end, and which side they're on.)
        let prongs = {
            let s = &self.ed.doc.shapes[i];
            let along = match &s.geometry {
                Geometry::Stroke { lines, .. } if !lines.iter().any(|(l, c)| design::goes_round(l, *c)) => {
                    let ends = lines.first().and_then(|(l, _)| Some((*l.first()?, *l.last()?)));
                    let way = ends.map_or(Vec2::X, |(a, b)| Vec2::new((b.x - a.x) as f32, (b.y - a.y) as f32));
                    Some(if way.length() > 1e-3 { way } else { Vec2::X })
                }
                _ => None,
            };
            let blanket = s.params.kind == Some(Kind::Blanket);
            (along, if blanket { design::prong_side(s) } else { zigzag::params::ProngSide::Inside })
        };
        let pr = &mut self.ed.doc.shapes[i].params;
        let warnings = if matches!(current, Kind::Fill | Kind::Motif) && !mixed.has(Setting::Motif) {
            design::shape_motif(pr).map(|m| {
                zigzag::stitch::motif::warnings(&m, current == Kind::Fill, pr.fill_angle().to_radians())
            }).unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut preset = None;
        let details_id = ui.make_persistent_id(("fill-style-details", &of));
        let underlay_id = ui.make_persistent_id(("underlay-details", &of));
        let satin_id = ui.make_persistent_id(("satin-details", &of));
        if self.capture.is_some() && let Ok(show) = std::env::var("ZIGZAG_CAPTURE_SHOW")
        {
            satin.show_brushes = show == "satin-brushes";
            if satin.show_brushes {
                ui.data_mut(|d| d.insert_temp(satin_id.with("shape"), true));
            }
            satin.show_styles = show == "stitch-styles";
            satin.show_corners = show == "satin-corners";
            if matches!(show.as_str(), "stitch-details" | "satin-options" | "satin-corners" | "satin-edges" | "satin-edge-a" | "satin-edge-b") {
                ui.data_mut(|d| d.insert_temp(satin_id.with("stitch"), true));
            }
            satin.preview = match show.as_str() {
                "satin-edge-a" => Some(Setting::EdgeA),
                "satin-edge-b" => Some(Setting::EdgeB),
                _ => None,
            };
        }
        let mut rows = |fm: &mut Form| {
        if around_here {
            around_rows(fm, applique_around, &around, &gaps, drawn.as_deref(), background, &mut distance, &mut gap_to, &mut margin_to);
        }
        match current {
            Kind::Fill => {
                if fm.basic() {
                    motif_rows(fm, pr, &mixed, &warnings);
                    repeat_spacing(fm, pr, &mixed, &warnings);
                    only_pattern_row(fm, pr, &mixed);
                    // (Above, the pattern's settings; below, the fill's.)
                    if pr.motif.is_some() {
                        fm.divider();
                    }
                    laying = angle_row(fm, pr, &mixed, laid).or(laying.take());
                    motif_warning(fm, &warnings, WarningAt::Angle);
                }
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        f.fill_spacing,
                        0.15..=0.8,
                        " mm",
                        0.01,
                        tr("Row spacing: smaller is denser"),
                    );
                }
                texture_rows(fm, pr, &mixed, &mut preset, details_id);
                if fm.advanced(pr.len.is_some() || pr.pattern_only() || mixed.has(Setting::Len)) {
                    // (A pattern's own needle points break up a row, and
                    // longer stitches between them show it better.)
                    let longest = if pr.motif.is_some() { defaults::PATTERN_LEN } else { 7.0 };
                    let usual = pr.usual_fill_len(&f);
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        usual,
                        1.5..=longest,
                        " mm",
                        0.1,
                        tr("Longest stitch in a row"),
                    );
                }
                if fm.advanced(pr.pull.is_some() || mixed.has(Setting::Pull)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Pull,
                        tr("Pull comp."),
                        &mut pr.pull,
                        f.fill_pull,
                        0.0..=0.6,
                        " mm",
                        0.05,
                        tr("Extends rows at the edges to counter fabric pulling in"),
                    );
                }
                // (A fill that fades sews none: no box to say it does.)
                if !pr.fill_opens() || mixed.has(Setting::Fade) {
                    underlay_rows(fm, &mixed, pr, &f, underlay_id, None);
                }
            }
            // The rows the Trace Image window brings a photo in with.
            Kind::Photo => {
                if fm.basic() {
                    let d = zigzag::photo::FlashOptions::default();
                    set_row(
                        fm,
                        &mixed,
                        Setting::Angle,
                        tr("Angle"),
                        &mut pr.angle,
                        d.angle,
                        -90.0..=90.0,
                        "°",
                        1.0,
                        tr("Which way the rows run across the picture"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        d.spacing_mm,
                        zigzag::photo::SPACING_MM,
                        " mm",
                        0.05,
                        tr("Closer rows show more of the picture, in more stitches"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Contrast,
                        tr("Contrast"),
                        &mut pr.contrast,
                        d.contrast,
                        -100.0..=100.0,
                        "",
                        1.0,
                        tr("Flatter or starker than the picture's own light and dark"),
                    );
                    fm.row(tr("Fabric"), |ui, _| {
                        let mut dark = pr.dark.unwrap_or(d.dark_fabric);
                        if mixed_choice(&mixed, Setting::Sews, |many| theme::segmented_of(
                            ui,
                            "photo-fabric",
                            &mut dark,
                            &[(false, tr("Light")), (true, tr("Dark"))], many)) {
                            pr.dark = Some(dark);
                        }
                    });
                    fm.wide(|ui| {
                        let mut gone = pr.no_background.unwrap_or(d.remove_background);
                        let many = mixed.has(Setting::Background);
                        if theme::check_of(ui, &mut gone, tr("Remove background"), many)
                            .on_hover_text(tr(
                                "Leaves the picture's plain surround, or what's see-through in it, bare: only its subject is sewn",
                            ))
                            .changed()
                        {
                            mixed.set(Setting::Background, true);
                            pr.no_background = Some(gone);
                        }
                    });
                    if pr.no_background == Some(true) && !mixed.has(Setting::Background) {
                        set_row(
                            fm,
                            &mixed,
                            Setting::Tolerance,
                            tr("Tolerance"),
                            &mut pr.tolerance,
                            d.background_tolerance,
                            0.0..=1.0,
                            "",
                            0.05,
                            tr("How much of the picture counts as its background: more, when it isn't quite plain"),
                        );
                    }
                }
            }
            Kind::Motif => {
                if fm.basic() {
                    motif_rows(fm, pr, &mixed, &warnings);
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Stitch length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        tr("Longest stitch along the motif"),
                    );
                    repeat_spacing(fm, pr, &mixed, &warnings);
                }
            }
            Kind::Satin => {
                if fm.basic() {
                    // (Column or Border first: what's only a column's is
                    // under it, so choosing one doesn't move it. One with
                    // directions of its own is a column till they're reset:
                    // the row stays, dimmed, so Add Line doesn't move.)
                    if shape_row {
                        satin_shape_rows(
                            fm,
                            pr,
                            &mixed,
                            satin_id.with("shape"),
                            default_width,
                            (satin.show_brushes, guided_satin),
                        );
                    }
                    if directs {
                        fm.row(tr("Direction"), |ui, _| {
                            // Keep Add Line in the same spot on every press. The
                            // adjacent Angle tool places one at the pointer.
                            let add = ui.button(tr("Add Line")).on_hover_text(tr(
                                "Add a direction in the widest gap. Drag an end to tilt the line or its middle to move it.",
                            ));
                            if add.clicked() {
                                direction = Some(true);
                            }
                            let tip = tr("Click the satin to place a line or drag across it to set the angle (G)");
                            if icon_button(ui, Icon::Angle, tip, drawing, 22.0).clicked() {
                                to_satin_direction = true;
                            }
                            if resettable {
                                let (reset, tip) = if divided {
                                    (tr("Clear All"), tr("Remove both directions and virtual divisions from this satin"))
                                } else {
                                    (tr("Reset"), tr("Restore automatic stitch directions"))
                                };
                                if ui.button(reset).on_hover_text(tip).clicked() {
                                    direction = Some(false);
                                }
                            }
                            if !theme::snug(ui) && line_count > 0 {
                                caption(ui, trn!("{n} line", "{n} lines", n = line_count));
                            }
                        });
                    }
                    if let Some(said) = satin_said.as_ref().filter(|said| shape_row && said.any()) {
                        fm.wide(|ui| narrow |= said.show(ui));
                    }
                }
                // (Always there for a line: it's how it gets a calligraphy
                // pen's thick and thin. A filled shape's border has it
                // among its Shape details.)
                if satin.on_line && (!filled || guided_satin) && fm.basic() {
                    satin_brush_rows(fm, pr, &mixed, satin.show_brushes);
                }
                satin_stitch_rows(fm, pr, &mixed, satin_id.with("stitch"), &mut satin);
                if fm.basic() && raisable {
                    crate::pads::rows(fm, pr, &mixed, pads_fit, &mut pad_outlines, satin_id.with("pads"));
                }
                if fm.advanced(pr.colors.is_some() || mixed.has(Setting::Colors)) {
                    fm.row(tr("Threads"), |ui, _| {
                    // Multicolor satin: the threads across the column (up
                    // to four, smaller where there's less room).
                    if theme::narrow(ui) {
                        ui.spacing_mut().interact_size.x = 16.0;
                    }
                    // (Different ones: said so, to start them
                    // all again, or take them all off.)
                    let many = mixed.has(Setting::Colors);
                    let mut colors = pr.colors.clone().filter(|_| !many).unwrap_or_default();
                    let mut changed = false;
                    if colors.is_empty() {
                        if many || mixed_threads {
                            caption(ui, theme::MIXED);
                        } else {
                            let r = crate::threads::swatch(ui, color_now, 18., false);
                            let label = tr("Thread color");
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                            let at = r.rect.left_bottom();
                            if r.on_hover_text(label).clicked() {
                                pick_thread = Some(at);
                            }
                        }
                    }
                    for c in colors.iter_mut() {
                        changed |= ui.color_edit_button_srgb(c).changed();
                    }
                    if colors.len() < 4
                        && thread_button(ui, Icon::Plus, "+")
                            .on_hover_text(tr("Add a thread: the column is split across its width, one strip per thread"))
                            .clicked()
                    {
                        let last = colors.last().copied().unwrap_or(color_now);
                        if colors.is_empty() {
                            colors.push(color_now);
                        }
                        colors.push([255 - last[0], 255 - last[1], 255 - last[2]]);
                        changed = true;
                    }
                    if (many || !colors.is_empty())
                        && thread_button(ui, Icon::Minus, "−")
                            .on_hover_text(tr("Remove the last thread"))
                            .clicked()
                    {
                        colors.pop();
                        if colors.len() < 2 {
                            colors.clear();
                        }
                        changed = true;
                    }
                    mixed.set(Setting::Colors, changed);
                    if changed {
                        pr.colors = (colors.len() >= 2).then_some(colors);
                    }
                });
                }
                if fm.basic() {
                    // Strokes have no Shape row to open.
                    if (!filled || (guided_satin && pr.is_border())) && !mixed.has(Setting::Border) {
                        satin_dimensions(fm, pr, &mixed, default_width, on_its_line);
                    }
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Density"),
                        &mut pr.spacing,
                        f.satin_spacing,
                        0.2..=1.0,
                        " mm",
                        0.01,
                        tr("Distance between zigzags (auto-adjusted for width unless set)"),
                    );
                }
                if fm.advanced(pr.pull.is_some() || mixed.has(Setting::Pull)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Pull,
                        tr("Pull comp."),
                        &mut pr.pull,
                        f.satin_pull,
                        0.0..=0.6,
                        " mm",
                        0.05,
                        tr("Extra width per side; satins pull in narrower than drawn"),
                    );
                }
                underlay_rows(fm, &mixed, pr, &f, underlay_id, Some(satin_width));
            }
            // (A filled shape's ripple is read as the contour it is.)
            Kind::Contour => {
                use zigzag::stitch::contour::{Follow, RingJoin, Rows};
                use zigzag::stitch::couching::Start;
                if fm.basic() {
                    fm.row(tr("Follow"), |ui, _| {
                        let mut follow = pr.contour_follow();
                        if mixed_choice(&mixed, Setting::Follow, |many| theme::segmented_tips_of(
                            ui,
                            "contour-follow",
                            &mut follow,
                            &[
                                (Follow::Shape, tr("Shape")),
                                (Follow::Echo, tr("Echo")),
                                (Follow::Circle, tr("Circle")),
                                (Follow::Rays, tr("Rays")),
                            ],
                            &[
                                tr("The rows follow the shape's outline"),
                                tr("The rows go round the holes in the shape"),
                                tr("The rows go round in circles, cut off at the outline"),
                                tr("The rows run out from the middle, like rays of the sun"),
                            ],
                            many)) {
                            pr.follow = Some(follow);
                        }
                    });
                    let rays = pr.contour_follow() == Follow::Rays;
                    let echo = pr.contour_follow() == Follow::Echo;
                    let mut spiral = pr.contour_spiral();
                    if !rays {
                        fm.row(tr("Style"), |ui, _| {
                            if mixed_choice(&mixed, Setting::Spiral, |many| theme::segmented_of(
                                ui,
                                "contour-style",
                                &mut spiral,
                                &[(false, tr("Rings")), (true, tr("Spiral"))], many)) {
                                pr.set_spiral(spiral);
                            }
                        });
                    }
                    if pr.contour_round_edges() {
                        fm.row(tr("Rows"), |ui, _| {
                            let mut rows = if pr.contour_flexible() { Rows::Flexible } else { Rows::Even };
                            if mixed_choice(&mixed, Setting::Rows, |many| theme::segmented_tips_of(
                                ui,
                                "contour-rows",
                                &mut rows,
                                &[(Rows::Even, tr("Even")), (Rows::Flexible, tr("Flexible"))],
                                &if echo {
                                    [
                                        tr("The rows are the same distance apart everywhere"),
                                        tr("Each row is a larger copy of the hole. Round more than one hole, or one without a clear middle, the rows are even."),
                                    ]
                                } else {
                                    [
                                        tr("The rows are the same distance apart everywhere"),
                                        tr("Each row is a smaller copy of the outline, closer together where the shape is narrow. A shape without one clear middle, like an H, gets even rows."),
                                    ]
                                },
                                many)) {
                                pr.rows = Some(rows);
                            }
                        });
                    }
                    if spiral {
                        fm.row(tr("Start"), |ui, _| {
                            let mut center = pr.contour_from_center();
                            if mixed_choice(&mixed, Setting::From, |many| theme::segmented_tips_of(
                                ui,
                                "contour-from",
                                &mut center,
                                &[(true, if echo { tr("Holes") } else { tr("Center") }), (false, tr("Edge"))],
                                &if echo {
                                    [
                                        tr("Starts round the holes and winds outward"),
                                        tr("Starts at the outline and winds in to the holes"),
                                    ]
                                } else {
                                    [
                                        tr("Starts in the middle and winds outward"),
                                        tr("Starts at the outline and winds inward"),
                                    ]
                                },
                                many)) {
                                pr.from = Some(if center { Start::Center } else { Start::Edge });
                            }
                        });
                    } else if !rays {
                        fm.row(trc("rings", "Join"), |ui, _| {
                            let mut join = pr.contour_rings();
                            if mixed_choice(&mixed, Setting::Rings, |many| theme::segmented_tips_of(
                                ui,
                                "contour-join",
                                &mut join,
                                &[(RingJoin::Sewn, trc("rings", "Sewn")), (RingJoin::Cut, trc("rings", "Cut"))],
                                &[
                                    tr("A short stitch leads from each ring to the next"),
                                    tr("Each ring is tied off and cut, so nothing shows between them. Takes longer to sew."),
                                ],
                                many)) {
                                pr.rings = Some(join);
                            }
                        });
                    }
                    let many = mixed.has(Setting::Spacing);
                    let (r, set) = theme::spread_row_of(
                        fm,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::CONTOUR_SPACING,
                        defaults::CONTOUR_SPACING_MM,
                        " mm",
                        0.05,
                        tr("Distance between the rows"),
                        many,
                    );
                    if r.changed() && pr.spacing.is_none() {
                        pr.spacing = mixed.unset(defaults::CONTOUR_SPACING);
                    }
                    mixed.set(Setting::Spacing, set);
                }
                if pr.contour_round_edges()
                    && !pr.contour_flexible()
                    && fm.advanced(pr.bends.is_some() || mixed.has(Setting::Bends))
                {
                    use zigzag::stitch::contour::Bends;
                    let echo = pr.contour_follow() == Follow::Echo;
                    fm.row(tr("Corners"), |ui, _| {
                        let mut bends = bends;
                        if mixed_choice(&mixed, Setting::Bends, |many| theme::segmented_tips_of(
                            ui,
                            "contour-bends",
                            &mut bends,
                            &[(Bends::Round, trc("rows", "Round")), (Bends::Sharp, trc("rows", "Sharp"))],
                            &if echo {
                                [
                                    tr("The rows go round the corners of the holes in a curve"),
                                    tr("The rows keep the corners of the holes sharp"),
                                ]
                            } else {
                                [
                                    tr("The rows go round inner corners in a curve, like at the top of a heart"),
                                    tr("The rows keep inner corners sharp. A spiral may divide there, a heart into two."),
                                ]
                            },
                            many)) {
                            pr.bends = Some(bends);
                        }
                    });
                }
                if placed
                    && pr.contour_has_rings()
                    && pr.contour_rings() == RingJoin::Sewn
                    && fm.advanced(pr.join_at.is_some() || joining)
                {
                    fm.row(tr("Join at"), |ui, _| {
                        let mut set = pr.join_at.is_some() || joining;
                        if theme::segmented_tips_of(
                            ui,
                            "contour-join-at",
                            &mut set,
                            &[(false, tr("Auto")), (true, tr("Custom"))],
                            &[
                                tr("Each ring is joined to the next where they're close together"),
                                tr("Click on the outline where the rings should be joined (drag the marker to move it)"),
                            ],
                            false,
                        ) {
                            pr.join_at = None;
                            place = Some((crate::view_tools::Marker::Join, set));
                        }
                    });
                }
                if placed && pr.contour_has_middle() && fm.advanced(pr.middle.is_some()) {
                    fm.row(tr("Center"), |ui, _| {
                        let mut set = pr.middle.is_some();
                        let tips = if pr.contour_follow() == Follow::Rays {
                            [
                                tr("The rays start in the middle of the shape"),
                                tr("Drag the marker in the shape to where the rays should start"),
                            ]
                        } else {
                            [
                                tr("The circles go round the middle of the shape"),
                                tr("Drag the marker in the shape to where the circles should have their center"),
                            ]
                        };
                        if theme::segmented_tips_of(
                            ui,
                            "contour-middle",
                            &mut set,
                            &[(false, tr("Auto")), (true, tr("Custom"))],
                            &tips,
                            false,
                        ) {
                            pr.middle = middle.filter(|_| set);
                            place = Some((crate::view_tools::Marker::Middle, set));
                        }
                    });
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                }
            }
            Kind::Blanket => {
                use zigzag::params::{BlanketStitch, ProngSide};
                if fm.basic() {
                    fm.row(tr("Stitch"), |ui, _| {
                        let mut stitch = pr.blanket_stitch();
                        if mixed_choice(&mixed, Setting::BlanketStitch, |many| theme::segmented_tips_of(
                            ui,
                            "blanket-stitch",
                            &mut stitch,
                            &[(BlanketStitch::E, tr("E stitch")), (BlanketStitch::V, tr("V stitch"))],
                            &[
                                tr("Straight prongs, square to the line"),
                                tr("A V every so often, open at the line"),
                            ],
                            many)) {
                            pr.blanket_stitch = (stitch != BlanketStitch::E).then_some(stitch);
                        }
                    });
                    let (spacing, width) = (pr.blanket_default_spacing(), pr.blanket_default_width());
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        spacing,
                        defaults::BLANKET_SPACING_MM,
                        " mm",
                        0.1,
                        tr("Distance between prongs"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Prong"),
                        &mut pr.width,
                        width,
                        0.8..=6.0,
                        " mm",
                        0.1,
                        tr("Prong length"),
                    );
                    let (along, mut side) = prongs;
                    fm.row(tr("Prong side"), |ui, _| {
                        let (names, tips) = if along.is_some() {
                            (
                                [tr("Normal"), tr("Flipped")],
                                [tr("Prongs on their usual side of the line"), tr("Prongs on the other side of the line")],
                            )
                        } else {
                            ([tr("Inside"), tr("Outside")], [tr("Prongs point into the shape"), tr("Prongs point out of the shape")])
                        };
                        if mixed_choice(&mixed, Setting::ProngSide, |many| theme::segmented_icons_of(
                            ui,
                            "prong-side",
                            &mut side,
                            &[(ProngSide::Inside, names[0]), (ProngSide::Outside, names[1])],
                            &tips,
                            Some(&|p, r, side, c| draw_prong_side(p, r, side, along, c)),
                            many)) {
                            pr.prong_side = Some(side);
                        }
                    });
                }
                if fm.advanced(pr.blanket_passes.is_some() || mixed.has(Setting::BlanketPasses)) {
                    fm.row(tr("Run passes"), |ui, _| {
                        let mut n = pr.blanket_passes.unwrap_or(1);
                        let tip = if pr.blanket_stitch() == BlanketStitch::V {
                            tr("How many times each stitch is sewn before the next, the Vs' too")
                        } else {
                            tr("How many times each stitch along the line is sewn before the next")
                        };
                        if mixed_choice(&mixed, Setting::BlanketPasses, |many| theme::segmented_tips_of(
                            ui,
                            "blanket-passes",
                            &mut n,
                            &[(1, "1×"), (3, "3×"), (5, "5×")],
                            &[tip; 3],
                            many)) {
                            pr.blanket_passes = (n != 1).then_some(n);
                        }
                    });
                }
                if pr.blanket_stitch() == BlanketStitch::E
                    && fm.advanced(pr.prong_strokes.is_some() || mixed.has(Setting::ProngStrokes))
                {
                    fm.row(tr("Stroke passes"), |ui, _| {
                        let mut n = pr.prong_strokes.unwrap_or(1);
                        if mixed_choice(&mixed, Setting::ProngStrokes, |many| theme::segmented_tips_of(
                            ui,
                            "prong-strokes",
                            &mut n,
                            &[(1, "1×"), (2, "2×"), (3, "3×")],
                            &[tr("How many times each prong is sewn, in and back"); 3],
                            many)) {
                            pr.prong_strokes = (n != 1).then_some(n);
                        }
                    });
                }
                if fm.advanced(pr.blanket_pitch.is_some() || mixed.has(Setting::BlanketPitch)) {
                    let (pitch, v) = (pr.blanket_default_pitch(), pr.blanket_stitch() == BlanketStitch::V);
                    set_row(
                        fm,
                        &mixed,
                        Setting::BlanketPitch,
                        tr("Stitch length"),
                        &mut pr.blanket_pitch,
                        pitch,
                        defaults::BLANKET_PITCH_MM,
                        " mm",
                        0.1,
                        if v {
                            tr("The stitches along the line, and how wide each V is at the line")
                        } else {
                            tr("The stitches along the line, between the prongs")
                        },
                    );
                }
            }
            Kind::Couching => {
                if filled {
                    fm.row(tr("Shape"), |ui, _| {
                        let mut fills = pr.couching_fills();
                        if mixed_choice(&mixed, Setting::Border, |many| theme::segmented_tips_of(
                            ui,
                            "couching-shape",
                            &mut fills,
                            &[(false, tr("Outline")), (true, tr("Fill"))],
                            &[
                                tr("Couches one line of yarn round the shape's outline"),
                                tr("Fills the shape with rows of yarn"),
                            ],
                            many)) {
                            pr.border = Some(!fills);
                        }
                    });
                }
                if filled && pr.couching_fills() {
                    use zigzag::stitch::couching::{Sequence, Start};
                    let o = pr.couching_order();
                    fm.row(tr("Sequence"), |ui, _| {
                        let mut q = o.sequence;
                        if mixed_choice(&mixed, Setting::Sequence, |many| theme::segmented_tips_of(
                            ui,
                            "couching-sequence",
                            &mut q,
                            &[(Sequence::Spiral, tr("Spiral")), (Sequence::Zigzag, tr("Zigzag"))],
                            &[
                                tr("The yarn goes round and round, following the outline"),
                                tr("The yarn goes back and forth in straight rows"),
                            ],
                            many)) {
                            // An absent setting would inherit the group's sequence on reopen.
                            pr.sequence = Some(q);
                        }
                    });
                    fm.row(tr("Start"), |ui, _| match o.sequence {
                        Sequence::Spiral => {
                            let mut center = o.start.spiral_from_center();
                            if mixed_choice(&mixed, Setting::From, |many| theme::segmented_tips_of(
                                ui,
                                "couching-from",
                                &mut center,
                                &[(false, tr("Edge")), (true, tr("Center"))],
                                &[
                                    tr("Starts at the outline and winds inward"),
                                    tr("Starts in the middle and winds outward"),
                                ],
                                many)) {
                                pr.from = Some(if center { Start::Center } else { Start::Edge });
                            }
                        }
                        Sequence::Zigzag => {
                            let mut c = o.start.corner();
                            let tip = tr("The corner the first row starts in, as the rows are turned by the angle");
                            if mixed_choice(&mixed, Setting::From, |many| theme::segmented_tips_of(
                                ui,
                                "couching-corner",
                                &mut c,
                                &[
                                    (Start::Auto, tr("Auto")),
                                    (Start::TopLeft, tr("Top left")),
                                    (Start::TopRight, tr("Top right")),
                                    (Start::BottomLeft, tr("Bottom left")),
                                    (Start::BottomRight, tr("Bottom right")),
                                ],
                                &[
                                    tr("Starts at whichever corner lays the least yarn between the shape's parts"),
                                    tip,
                                    tip,
                                    tip,
                                    tip,
                                ],
                                many)) {
                                pr.from = Some(c);
                            }
                        }
                    });
                    if o.sequence == Sequence::Zigzag {
                        laying = angle_row(fm, pr, &mixed, laid).or(laying.take());
                    }
                    fm.row(tr("End"), |ui, _| {
                        let mut back = o.back;
                        let opposite = match o.sequence {
                            Sequence::Spiral if o.start.spiral_from_center() => tr("Ends on the outline, after winding outward"),
                            Sequence::Spiral => tr("Ends in the middle, after winding inward"),
                            Sequence::Zigzag => tr("Ends at the far side of the shape from the first row"),
                        };
                        if mixed_choice(&mixed, Setting::Back, |many| theme::segmented_tips_of(
                            ui,
                            "couching-end",
                            &mut back,
                            &[(false, tr("Opposite")), (true, tr("At start"))],
                            &[opposite, tr("Ends beside where it began, by sewing some rows on the way in and the rest on the way back")],
                            many)) {
                            pr.back = Some(back);
                        }
                    });
                }
                if fm.basic() {
                    // (What's kept from another stitch type is shown as
                    // it's sewn, and changed only by being set here.)
                    let sewn = (
                        pr.spacing.map(|_| pr.couching_spacing()),
                        pr.width.map(|_| pr.couching_width()),
                    );
                    let (mut spacing, mut width) = sewn;
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut spacing,
                        defaults::COUCHING_SPACING,
                        defaults::COUCHING_SPACING_MM,
                        " mm",
                        0.1,
                        tr("Distance between the triangles that hold the yarn down"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Width"),
                        &mut width,
                        defaults::COUCHING_WIDTH,
                        defaults::COUCHING_WIDTH_MM,
                        " mm",
                        0.1,
                        tr("How far the triangles reach across the yarn"),
                    );
                    if spacing != sewn.0 {
                        pr.spacing = spacing;
                    }
                    if width != sewn.1 {
                        pr.width = width;
                    }
                    fm.row("", |ui, _| {
                        let dim = pal_ui(ui).secondary;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(tr(
                                    "Sew with the couching foot \"Y\" and the yarn threaded through it, at 350 stitches a minute. The machine stops before each line.",
                                ))
                                .size(11.0)
                                .color(dim),
                            )
                            .wrap(),
                        );
                    });
                }
            }
            Kind::Applique => {
                // How the piece is held down and its edge covered
                // (PE-Design's tack-down and covering stitches): on a whole
                // appliqué, whose steps they are.
                use zigzag::params::{AppliqueCover, AppliqueStep, AppliqueTack};
                let whole = steps_alike == Some(None);
                // The cover first, with its settings, then what holds the piece
                // down under it.
                if whole && fm.basic() {
                    fm.row(tr("Cover stitch"), |ui, lid| {
                        let many = mixed.has(Setting::AppliqueCover);
                        let now = pr.applique_cover();
                        let name = |c: AppliqueCover| match c {
                            AppliqueCover::Satin => tr("Satin"),
                            AppliqueCover::E => tr("E stitch"),
                            AppliqueCover::V => tr("V stitch"),
                        };
                        let label = if many { theme::MIXED } else { name(now) };
                        egui::ComboBox::from_id_salt("applique-cover")
                            .selected_text(theme::value_text(ui, label))
                            .width(ui.available_width().min(ui.spacing().combo_width))
                            .truncate()
                            .show_ui(ui, |ui| {
                                for c in AppliqueCover::ALL {
                                    if ui.selectable_label(!many && now == c, name(c)).clicked() {
                                        if c != now {
                                            // (A satin's width and density
                                            // aren't a line of prongs'.)
                                            pr.width = None;
                                            pr.spacing = None;
                                        }
                                        pr.applique_cover = (c != AppliqueCover::Satin).then_some(c);
                                        mixed.set(Setting::AppliqueCover, true);
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .labelled_by(lid)
                            .on_hover_text(tr("The stitch over the fabric's raw edge. Satin: a dense column. E stitch and V stitch: a line along the edge with prongs into the piece, which hold it down themselves, so there is no tack-down."));
                    });
                }
                let cover = steps_alike.is_none_or(|s| s.is_none_or(|s| s == AppliqueStep::Cover));
                let satin = pr.applique_cover() == AppliqueCover::Satin;
                if cover && !satin && fm.basic() {
                    let (w, sp) = match pr.applique_cover() {
                        AppliqueCover::V => {
                            (defaults::APPLIQUE_V_WIDTH, defaults::APPLIQUE_V_SPACING)
                        }
                        _ => (defaults::APPLIQUE_E_WIDTH, defaults::APPLIQUE_E_SPACING),
                    };
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Reach"),
                        &mut pr.width,
                        w,
                        defaults::APPLIQUE_PRONG_WIDTH_MM,
                        " mm",
                        0.1,
                        tr("How far the prongs reach into the piece"),
                    );
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        sp,
                        defaults::APPLIQUE_PRONG_SPACING_MM,
                        " mm",
                        0.1,
                        tr("How far apart the prongs are along the edge"),
                    );
                }
                if cover && satin && fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Width,
                        tr("Width"),
                        &mut pr.width,
                        defaults::APPLIQUE_WIDTH,
                        1.5..=6.0,
                        " mm",
                        0.1,
                        tr("Satin cover width"),
                    );
                }
                // (A little off the cut edge, inside or out: never so far
                // that the raw edge or the tack-down shows.)
                if cover
                    && satin
                    && fm.advanced(pr.satin_position.is_some() || mixed.has(Setting::Position))
                {
                    let range = pr.applique_position_range();
                    set_row(
                        fm,
                        &mixed,
                        Setting::Position,
                        tr("Position"),
                        &mut pr.satin_position,
                        zigzag::params::defaults::SATIN_POSITION_PCT,
                        range,
                        " %",
                        1.0,
                        tr("Where the cover sits on the cut edge: under 50 more outside, over 50 more inside. It always covers the raw edge and the tack-down"),
                    );
                }
                if cover
                    && satin
                    && fm.advanced(pr.spacing.is_some() || mixed.has(Setting::Spacing))
                {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Density"),
                        &mut pr.spacing,
                        f.satin_spacing,
                        0.2..=1.0,
                        " mm",
                        0.01,
                        "",
                    );
                }
                if cover && satin && fm.advanced(!pr.underlay_on() || mixed.has(Setting::Underlay))
                {
                    fm.row(tr("Underlay"), |ui, _| {
                        let many = mixed.has(Setting::Underlay);
                        let clicked = underlay_box(ui, pr, tr("Under the cover"), many);
                        mixed.set(Setting::Underlay, clicked);
                    });
                }
                if whole && fm.basic() && pr.applique_cover().tacks() {
                    fm.row(tr("Tack-down"), |ui, lid| {
                        let many = mixed.has(Setting::AppliqueTack);
                        let now = pr.applique_tack.unwrap_or_default();
                        let name = |t: AppliqueTack| match t {
                            AppliqueTack::Off => tr("Off"),
                            AppliqueTack::Zigzag => tr("Zigzag"),
                            AppliqueTack::E => tr("E stitch"),
                            AppliqueTack::V => tr("V stitch"),
                            AppliqueTack::Run => tr("Run"),
                        };
                        let label = if many { theme::MIXED } else { name(now) };
                        egui::ComboBox::from_id_salt("applique-tack")
                            .selected_text(theme::value_text(ui, label))
                            .width(ui.available_width().min(ui.spacing().combo_width))
                            .truncate()
                            .show_ui(ui, |ui| {
                                for t in AppliqueTack::ALL {
                                    if ui.selectable_label(!many && now == t, name(t)).clicked() {
                                        pr.applique_tack = (t != AppliqueTack::Zigzag).then_some(t);
                                        mixed.set(Setting::AppliqueTack, true);
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .labelled_by(lid)
                            .on_hover_text(tr("What holds the piece down before you trim it, with a stop after it. Run is sewn a little inside the edge so it always catches the piece. Off: cut the piece to shape before you lay it down."));
                    });
                }
                // Two extras, off until they're ticked: a placement line
                // that's easier to see, and PE-Design's Appliqué material
                // step.
                if whole && fm.basic() {
                    fm.row(tr("Placement line"), |ui, _| {
                        let mut on = pr.applique_place_twice == Some(true);
                        let many = mixed.has(Setting::AppliquePlaceTwice);
                        if theme::check_of(ui, &mut on, tr("Sew twice"), many)
                            .on_hover_text(tr("Sews the placement line there and back, so it's easier to see."))
                            .changed()
                        {
                            mixed.set(Setting::AppliquePlaceTwice, true);
                            pr.applique_place_twice = on.then_some(true);
                        }
                    });
                    fm.row(tr("Cutting guide"), |ui, _| {
                        let mut on = pr.applique_material == Some(true);
                        let many = mixed.has(Setting::AppliqueMaterial);
                        if theme::check_of(ui, &mut on, tr("Sew on the appliqué fabric first"), many)
                            .on_hover_text(tr("First sews the outline on the appliqué fabric, then stops: take the fabric out and cut the piece on that line, so it fits the placement line."))
                            .changed()
                        {
                            mixed.set(Setting::AppliqueMaterial, true);
                            pr.applique_material = on.then_some(true);
                        }
                    });
                }
            }
            Kind::Manual => {}
            Kind::Meander => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        defaults::MEANDER_SPACING,
                        1.0..=8.0,
                        " mm",
                        0.1,
                        tr("How close the wandering line comes to itself"),
                    );
                }
                if fm.advanced(pr.len.is_some() || mixed.has(Setting::Len)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                }
            }
            Kind::Ripple => {
                if fm.basic() {
                    set_row(fm, &mixed, Setting::RippleRows, tr("Rows"), &mut pr.ripple_lines,
                        8., 2.0..=100., "", 1., tr("Includes both edges."));
                    fm.row(tr("Direction"), |ui, _| {
                        let mut reverse = pr.ripple_reverse.unwrap_or(false);
                        if mixed_choice(&mixed, Setting::RippleReverse, |many|
                            ripple_direction(ui, &mut reverse, many)) {
                            pr.ripple_reverse = Some(reverse);
                        }
                    });
                    set_row(fm, &mixed, Setting::Len, tr("Length"), &mut pr.len,
                        f.run_len, 1.0..=5., " mm", 0.1, tr("Running stitch length"));
                }
            }
            Kind::Cross => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Cell,
                        tr("Cell"),
                        &mut pr.cell,
                        defaults::CROSS_CELL,
                        1.0..=8.0,
                        " mm",
                        0.1,
                        tr("Size of each X"),
                    );
                }
            }
            Kind::Tartan => {
                let sett_mixed = mixed.has(Setting::Sett);
                if sett_mixed && fm.basic() {
                    fm.row(tr("Stripes"), |ui, _| {
                        caption(ui, theme::MIXED)
                            .on_hover_text(tr("The selected objects have different stripes"));
                    });
                }
                if !sett_mixed && fm.basic() {
                    // The sett: a colour and width per stripe (mirrored into a
                    // symmetric pattern), one row each.
                    let mut sett = pr.tartan_sett(color_now);
                    let mut changed = false;
                    let mut remove = None;
                    let n = sett.len();
                    for (k, (c, w)) in sett.iter_mut().enumerate() {
                        fm.row(if k == 0 { tr("Stripes") } else { "" }, |ui, _| {
                            changed |= ui.color_edit_button_srgb(c).changed();
                            changed |= {
                            let field = crate::units::field_mm(ui, w, 0.5..=30.0, 0.1);
                            theme::number(ui, field)
                        }.changed();
                            if n > 1
                                && ui
                                    .add(egui::Button::new("−").small())
                                    .on_hover_text(tr("Remove this stripe"))
                                    .clicked()
                            {
                                remove = Some(k);
                            }
                        });
                    }
                    fm.row("", |ui, _| {
                        if sett.len() < 8
                            && ui
                                .add(egui::Button::new(tr("+ Stripe")).small())
                                .on_hover_text(tr("The stripes repeat mirrored: a b c b a b c…"))
                                .clicked()
                        {
                            let last = sett.last().map(|s| s.0).unwrap_or(color_now);
                            sett.push(([255 - last[0], 255 - last[1], 255 - last[2]], 2.0));
                            changed = true;
                        }
                    });
                    if let Some(k) = remove {
                        sett.remove(k);
                        changed = true;
                    }
                    if changed {
                        pr.sett = Some(sett);
                    }
                }
                if fm.rare(pr.angle.is_some() || mixed.has(Setting::Angle)) {
                    fm.row(tr("Angle"), |ui, lid| {
                        let mut v = pr.angle.unwrap_or(0.0);
                        let many = mixed.has(Setting::Angle);
                        let (r, typed) =
                            theme::number_of(ui, &mut v, many, "°", |d| d.range(-90.0..=90.0));
                        let r = r.labelled_by(lid);
                        mixed.set(Setting::Angle, typed);
                        if r.changed() || (many && typed) {
                            pr.angle = Some(v);
                        }
                    });
                }
                if fm.advanced(pr.spacing.is_some() || mixed.has(Setting::Spacing)) {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Spacing,
                        tr("Spacing"),
                        &mut pr.spacing,
                        f.fill_spacing,
                        0.2..=0.8,
                        " mm",
                        0.01,
                        tr("Row spacing within each stripe"),
                    );
                }
            }
            Kind::Run => {
                if fm.basic() {
                    set_row(
                        fm,
                        &mixed,
                        Setting::Len,
                        tr("Length"),
                        &mut pr.len,
                        f.run_len,
                        1.0..=5.0,
                        " mm",
                        0.1,
                        "",
                    );
                    fm.row(tr("Passes"), |ui, _| {
                        let mut r = pr.run_repeats();
                        if mixed_choice(&mixed, Setting::Repeats, |many| theme::segmented_of(ui, "passes", &mut r, &[(1, tr("Single")), (2, tr("Double")), (3, tr("Triple"))], many)) {
                            pr.repeats = Some(r);
                        }
                    });
                }
            }
            Kind::Skip => {
                if fm.basic() {
                    fm.wide(|ui| {
                        caption(ui, tr("This object won't be stitched."));
                    });
                }
            }
        }
        };
        let left_out = theme::basic_form(ui, "stitch-form", &of, how, &mut rows);
        if how == (Advanced::Folded { open: true }) && left_out > 0 {
            theme::advanced_form(ui, "stitch-form", &mut rows);
        }
        self.ws.view_tools.pad_outlines = pad_outlines;
        if count == 1 {
            self.dock_ui.satin_edge = satin.preview;
        }
        if let Some(at) = pick_thread {
            let owner = self.thread_pair().and_then(|(fill, edge)| {
                (edge == Some(i)).then_some(self.ed.doc.shapes[fill].uid)
            });
            self.open_picker(at, owner);
        }
        if let Some(was) = was
            && (self.ed.doc.shapes[i].params != was || mixed.was_set().is_some())
        {
            let now = self.ed.doc.shapes[i].params.clone();
            for j in self.sewn_alike(i) {
                crate::app::share_changes_with(
                    &mut self.ed.doc.shapes[j],
                    &was,
                    &now,
                    mixed.was_set(),
                    mixed.tile_axis(),
                );
            }
        }
        if let Some(random) = satin.chosen_edge {
            // Change the mode as one edit, keeping each object's own amounts.
            for &j in &subjects {
                let shape = &mut self.ed.doc.shapes[j];
                let key = (self.session.rec, shape.uid);
                let p = &mut shape.params;
                if random == (p.satin_edges() != [0.; 2]) {
                    continue;
                }
                if random {
                    [p.edge_a, p.edge_b] = self.dock_ui.satin_amounts.get(&key)
                        .copied().unwrap_or([Some(15.); 2]);
                } else {
                    self.dock_ui.satin_amounts.insert(key, [p.edge_a, p.edge_b]);
                    [p.edge_a, p.edge_b] = [mixed.unset(0.); 2];
                }
            }
        }
        if let Some(texture) = preset {
            // All texture settings, even when the first shape already has
            // the chosen preset and the other shapes differ.
            for &j in &subjects {
                self.ed.doc.shapes[j].params.set_fill_texture(texture);
            }
        }
        if let Some(mm) = distance {
            self.ws.show_around(&mut self.ed, mm * 10.0);
        }
        if let Some(gap) = gap_to {
            self.ws.show_around_gap(&mut self.ed, gap.map(|mm| mm * 10.0));
        }
        if let Some(mm) = margin_to {
            self.ws.show_background_margin(&mut self.ed, mm * 10.0);
        }
        if let Some((m, set)) = place {
            use crate::view_tools::Marker;
            self.ws.view_tools.marker_pick = (set && m == Marker::Join).then_some(m);
            self.ws.status = match m {
                _ if !set => String::new(),
                Marker::Join => tr("Click on the object's outline where its rings should be joined. Esc cancels.").into(),
                _ => tr("Drag the marker to move the center.").into(),
            };
        }
        if matches!(laying, Some(RowsChoice::Straight)) {
            for j in std::iter::once(i).chain(self.sewn_alike(i)) {
                self.ed.doc.shapes[j].params.straighten_rows();
            }
        }
        // A fill's line goes round with its angle: laid again, or turned.
        for (j, from) in angles_were {
            let p = &self.ed.doc.shapes[j].params;
            if p.guide.is_some() && p.fill_angle() != from {
                self.ed.doc.turn_line(j, from);
            }
        }
        if let Some(add) = direction {
            self.satin_direction_asked(i, add);
        }
        if to_satin_direction {
            self.activate_satin_editor(false);
        }
        match laying {
            Some(RowsChoice::Follow) => self.follow_shape_selected(),
            Some(RowsChoice::Lay(shape)) => self.lay_rows_selected(shape, false),
            Some(RowsChoice::Flip(shape)) => self.lay_rows_selected(shape, true),
            Some(RowsChoice::Straight) | None => {}
        }
        let sewing = current != Kind::Skip;
        let left_out = left_out
            + if sewing {
                self.sewing_rows(ui, &sewn, how)
            } else {
                0
            };
        for issue in self.ed.issues.iter().filter(|x| {
            // (Said already, under the stitch types.)
            x.shape == Some(i)
                && !x.message.starts_with(zigzag::checks::SAID_FILLED)
                && !x.message.starts_with(zigzag::checks::SAID_ROWS)
                && !warnings.iter().any(|(_, message)| *message == x.message)
        }) {
            let (c, icon) = if issue.level >= Level::Warning {
                (p.warning, Icon::Warning)
            } else {
                (p.secondary, Icon::Info)
            };
            // (Open or not by what it's about, whatever its numbers come
            // to as the object's changed.)
            let about: String = zigzag::checks::brief(&issue.message)
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect();
            let of = (self.ed.doc.shapes[i].uid, about);
            theme::callout_brief(ui, of, c, icon, &zigzag::checks::display_message(&issue.message));
        }
        // (In the controls' column, under the rows it resets, not out in
        // the labels'. Where all it says doesn't fit there, it's only
        // "Reset".)
        let indent = theme::control_indent(ui);
        let room = ui.available_width() - indent;
        let name = tr("Reset to Defaults");
        let label = if theme::small_button_w(ui, name) <= room { name } else { tr("Reset") };
        let reset = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                let r = ui.add(egui::Button::new(label).small().truncate());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                r.on_hover_text(tr("Back to the fabric's defaults for this stitch type"))
                    .clicked()
            })
            .inner;
        // (Off, there's nothing more to set, but for the types themselves
        // in the Compact layout. Any other type has its Sewing, which is
        // open with the rest.)
        let more = self.prefs.compact
            || left_out > 0
            || (how == (Advanced::Folded { open: true }) && sewing);
        self.show_more(ui, "stitch", how, more);
        if reset {
            // What the panel shows goes back: how they're stitched, and
            // their Sewing (its points for one object: they're not shown for
            // several).
            for j in std::iter::once(i).chain(self.sewn_alike(i)) {
                let shape = &mut self.ed.doc.shapes[j];
                crate::app::reset_settings(shape);
                let pr = &mut shape.params;
                if count == 1 {
                    pr.start = None;
                    pr.end = None;
                }
                pr.trim = None;
                pr.trim_before = None;
                pr.stop = None;
                pr.piece_stop = false;
                pr.join = None;
                if pr.letters.is_none() {
                    pr.agent_set = None;
                }
                // (And the route it's gone on from by.)
                if let Some(next) = self.route_to_take_off(j) {
                    self.ed.doc.shapes[next].params.via = None;
                }
            }
        }
        // A photo set for the other cloth (here, or by being reset) takes
        // the thread that shows on it, as the Trace Image window gives it:
        // unless it's been given one of its own.
        for (uid, was) in cloths_were {
            let Some(shape) = self.ed.doc.shapes.iter_mut().find(|s| s.uid == uid) else { continue };
            let now = shape.params.dark == Some(true);
            let thread = |dark: bool| {
                if dark { zigzag::photo::LIGHT_THREAD } else { zigzag::photo::FlashOptions::default().thread }
            };
            if now != was && shape.color == thread(was) {
                shape.color = thread(now);
            }
        }
        if narrow {
            self.narrow_to_satin_selected();
        }
    }

    /// What's said of satin `i` (of `count` selected) that isn't sewn as
    /// one stitch across: once, however many of its parts are (each letter
    /// of a text, say). What's said of each is there when it's opened.
    fn satin_said(&self, i: usize, count: usize) -> SatinSaid {
        use zigzag::checks::{SAID_FILLED, SAID_ROWS, display_message};
        let of = |start: &'static str| {
            self.ed.issues.iter().filter(move |x| x.shape == Some(i) && x.message.starts_with(start))
        };
        let mut said: Vec<&str> = Vec::new();
        for issue in of(SAID_FILLED) {
            if !said.contains(&issue.message.as_str()) {
                said.push(&issue.message);
            }
        }
        SatinSaid {
            uid: self.ed.doc.shapes[i].uid,
            filled: said.into_iter().map(display_message).collect::<Vec<_>>().join("\n"),
            rows: of(SAID_ROWS).next().map(|x| display_message(&x.message).into_owned()),
            // (Not lettering, whose letters are its font's; nor several
            // objects at once.)
            narrows: count == 1 && self.ed.doc.lettering(i).is_none(),
        }
    }

    /// Where an object starts and ends sewing, and what happens before and
    /// after it (Ink/Stitch's start, end, trim and stop commands). Of
    /// several (`of`), what the thread does before and after each, set for
    /// them all at once: where one starts and ends is its own.
    /// An advanced row: returns 1 when it's left out (Basic, nothing set).
    fn sewing_rows(
        &mut self,
        ui: &mut egui::Ui,
        of: &[usize],
        how: Advanced,
    ) -> usize {
        use crate::view_tools::Marker;
        #[derive(Clone, Copy, PartialEq)]
        enum Connection {
            Auto,
            Trim,
            Join(Join),
        }
        let advanced = matches!(how, Advanced::Shown | Advanced::Folded { open: true });
        // The one object, where only one is selected (not one of several,
        // the rest of them not stitched: its points are set on the canvas,
        // for what's selected).
        let one = match of {
            [i] if self.subjects().len() == 1 => Some(*i),
            _ => None,
        };
        let routed = self.routed_after(of);
        let shapes = &self.ed.doc.shapes;
        // Each setting: whether all of them have it, and whether any does.
        let having = |has: &dyn Fn(usize) -> bool| {
            let n = of.iter().filter(|&&j| has(j)).count();
            (n > 0 && n == of.len(), n > 0)
        };
        let connection = |j: usize| {
            let pr = &shapes[j].params;
            if pr.trim == Some(true) {
                Connection::Trim
            } else if routed.contains(&j) {
                Connection::Join(Join::Run)
            } else {
                pr.join.map_or(Connection::Auto, Connection::Join)
            }
        };
        let start = one.is_some_and(|i| shapes[i].params.start.is_some());
        let end = one.is_some_and(|i| shapes[i].params.end.is_some());
        let before = having(&|j| shapes[j].params.trim_before == Some(true));
        let trim = having(&|j| connection(j) == Connection::Trim);
        let jump = having(&|j| connection(j) == Connection::Join(Join::Jump));
        let run = having(&|j| connection(j) == Connection::Join(Join::Run));
        let stop = having(&|j| shapes[j].params.stop == Some(true));
        // (None of them: they differ.)
        let current = of.first().map(|&j| connection(j)).filter(|c| of.iter().all(|&j| connection(j) == *c));
        // (Said at all, if only to be off.)
        let set = start
            || end
            || !routed.is_empty()
            || of.iter().any(|&j| {
                let pr = &shapes[j].params;
                pr.trim.is_some() || pr.join.is_some() || pr.trim_before.is_some() || pr.stop.is_some()
            });
        let by_agent = of.iter().all(|&j| shapes[j].params.agent_set == Some(true));
        if !advanced && !set {
            return 1;
        }
        theme::section_break(ui);
        let p = pal_ui(ui);
        let picking = self.ws.view_tools.marker_pick;
        let mut pick: Option<Option<Marker>> = None;
        let mut clear: Option<Marker> = None;
        // What's chosen, for all of them.
        let (mut set_before, mut set_connection, mut set_stop) = (None, None, None);
        form_for(ui, "sewing-form", advanced, |fm| {
            fm.advanced(set);
            // Where it starts and how the thread comes to it; where it ends
            // and how the thread goes on from it: a menu of each, as a
            // Layers row's menu has them, the marks of what's set beside
            // its name (lit as the Layers bar lights them: an agent's as
            // quiet as ZigZag's own; and dim, what only some of them have).
            fm.row(tr("Sewing"), |ui, lid| {
                use crate::flyout::{RowIcon, menu_row, menu_row_told};
                let lit = if by_agent { p.text } else { p.accent };
                type Has = (bool, bool);
                let shown = |marks: &[(Has, Mark)]| -> Vec<(Mark, Color32)> {
                    marks
                        .iter()
                        .filter(|((_, any), _)| *any)
                        .map(|&((all, _), m)| (m, if all { lit } else { p.tertiary }))
                        .collect()
                };
                let started = shown(&[((start, start), Mark::SewStart), (before, Mark::Trim)]);
                let ended = shown(&[
                    ((end, end), Mark::SewEnd),
                    (trim, Mark::Trim),
                    (jump, Mark::Jump),
                    (run, Mark::Run),
                    (stop, Mark::Stop),
                ]);
                // (Each mark in a slot of its own.)
                const SLOT: f32 = 14.0;
                let marks = |set: Vec<(Mark, Color32)>| {
                    move |pt: &egui::Painter, r: Rect, _: Color32| {
                        for (k, &(m, ink)) in set.iter().enumerate() {
                            let slot = Rect::from_min_size(r.min + Vec2::new(k as f32 * SLOT, 0.0), Vec2::new(SLOT, r.height()));
                            paint_mark(pt, slot, m, ink);
                        }
                    }
                };
                let start_marks = marks(started.clone());
                let end_marks = marks(ended.clone());
                let font = egui::TextStyle::Button.resolve(ui.style());
                let wide = |words: &str, n: usize| {
                    ui.painter().layout_no_wrap(words.to_string(), font.clone(), p.text).size().x
                        + if n > 0 { n as f32 * SLOT + 4.0 } else { 0.0 }
                        + ui.spacing().icon_width
                        + 3.0 * ui.spacing().button_padding.x
                };
                let (start_word, end_word) = (trc("marker", "Start"), tr("End"));
                let (start_w, end_w) = (wide(start_word, started.len()), wide(end_word, ended.len()));
                // (Pointed at, where they differ, it says so.)
                let told = |word: &str, differ: bool| {
                    if differ { format!("{word} · {}", tr("Mixed")) } else { word.to_string() }
                };
                let differs = |(all, any): Has| any && !all;
                let start_told = told(start_word, differs(before));
                let end_told = told(end_word, current.is_none() || differs(stop));
                // Point placement, trimming before and stopping are independent.
                // Only the connection to the next object is a single choice.
                theme::checks_menu(
                    ui,
                    "start-menu",
                    lid,
                    start_word,
                    &start_told,
                    (!started.is_empty()).then_some((started.len() as f32 * SLOT, &start_marks as &dyn Fn(&egui::Painter, Rect, Color32))),
                    start_w,
                    |ui| {
                        if one.is_some() {
                            if menu_row_told(ui, RowIcon::Mark(Mark::SewStart), tr("Set Start Point"), "", start || picking == Some(Marker::Start), true, tr("Click on the outline where this object should start sewing (drag the marker to move it)"))
                                .clicked()
                            {
                                pick = Some(Some(Marker::Start));
                                ui.close();
                            }
                            if start && menu_row(ui, RowIcon::Mark(Mark::Planned), tr("Clear Start Point"), "", false, true).clicked() {
                                clear = Some(Marker::Start);
                                pick = Some(None);
                                ui.close();
                            }
                            ui.separator();
                        }
                        let mut cut = before.0;
                        if theme::check_of(ui, &mut cut, tr("Trim Before"), differs(before))
                            .on_hover_text(tr("Cut before this object if a thread is running; turn off to let the planner decide"))
                            .changed()
                        {
                            set_before = Some(cut);
                            ui.close();
                        }
                    },
                );
                theme::checks_menu(
                    ui,
                    "end-menu",
                    lid,
                    end_word,
                    &end_told,
                    (!ended.is_empty()).then_some((ended.len() as f32 * SLOT, &end_marks as &dyn Fn(&egui::Painter, Rect, Color32))),
                    end_w,
                    |ui| {
                        if one.is_some() {
                            if menu_row_told(ui, RowIcon::Mark(Mark::SewEnd), tr("Set End Point"), "", end || picking == Some(Marker::End), true, tr("Click on the outline where this object should finish (the thread goes on from there)"))
                                .clicked()
                            {
                                pick = Some(Some(Marker::End));
                                ui.close();
                            }
                            if end && menu_row(ui, RowIcon::Mark(Mark::Planned), tr("Clear End Point"), "", false, true).clicked() {
                                clear = Some(Marker::End);
                                pick = Some(None);
                                ui.close();
                            }
                            ui.separator();
                        }
                        ui.strong(tr("Connection"));
                        for (choice, label, tip) in [
                            (Connection::Auto, tr("Automatic"), tr("Let the planner choose the connection to the next object")),
                            (Connection::Trim, tr("Trim After"), tr("Cut the thread after this object, even if the next one is close")),
                            (Connection::Join(Join::Jump), tr("Jump to Next"), tr("Never cut after this object: the needle is carried to the next one, leaving a loose thread (tied at both ends) to snip by hand")),
                            (Connection::Join(Join::Run), tr("Run to Next"), tr("Never cut after this object: the thread is sewn straight to the next one. It shows unless something sewn later covers it")),
                        ] {
                            let on = Some(choice) == current;
                            if ui.radio(on, label).on_hover_text(tip).clicked() {
                                if !on {
                                    set_connection = Some(choice);
                                }
                                ui.close();
                            }
                        }
                        ui.separator();
                        let mut pause = stop.0;
                        if theme::check_of(ui, &mut pause, tr("Stop"), differs(stop))
                            .on_hover_text(tr("Pause the machine after this object (to lay foam, or trim appliqué fabric)"))
                            .changed()
                        {
                            set_stop = Some(pause);
                            ui.close();
                        }
                    },
                );
            });
        });
        if let (Some(m), Some(i)) = (clear, one) {
            let pr = &mut self.ed.doc.shapes[i].params;
            match m {
                Marker::Start => pr.start = None,
                Marker::End => pr.end = None,
                Marker::Join => pr.join_at = None,
                Marker::Middle => pr.middle = None,
            }
            pr.agent_set = None;
        }
        if set_before.is_some() || set_connection.is_some() || set_stop.is_some() {
            // (A route's taken off with what it's changed for.)
            let mut unroute: Vec<usize> = Vec::new();
            if set_before.is_some() {
                unroute.extend(of.iter().filter(|&&j| self.ed.doc.shapes[j].params.via.is_some()));
            }
            if set_connection.is_some_and(|c| c != Connection::Join(Join::Run)) {
                for &j in of {
                    unroute.extend(self.route_to_take_off(j));
                }
            }
            let mut said: Vec<(usize, Params)> = Vec::new();
            for &j in of {
                let shape = &self.ed.doc.shapes[j];
                let mut pr = shape.params.clone();
                if let Some(on) = set_before {
                    // (Off, in a group that asks for it: said, so it's off.)
                    pr.trim_before = shape.trim_before_setting(on);
                }
                if let Some(choice) = set_connection {
                    pr.trim = (choice == Connection::Trim).then_some(true);
                    pr.join = match choice {
                        Connection::Join(j) => Some(j),
                        _ => None,
                    };
                }
                if let Some(on) = set_stop {
                    pr.stop = on.then_some(true);
                    pr.piece_stop = false;
                }
                let thread = |q: &Params| (q.trim, q.trim_before, q.stop, q.join);
                if thread(&pr) != thread(&shape.params) {
                    // (Set by hand now, whoever set them before.)
                    pr.agent_set = None;
                    said.push((j, pr));
                }
            }
            // Made as a row's bar in Layers makes it, their blocks kept in
            // the order listed (see `Self::block_pin`), in one undo step.
            if !said.is_empty() || !unroute.is_empty() {
                let pin = self.block_pin(&self.sequence_order(), of);
                let done = self.structural(|d| {
                    for (j, pr) in said {
                        d.shapes[j].params = pr;
                    }
                    for j in unroute {
                        d.shapes[j].params.via = None;
                    }
                    pin.apply(d);
                    Ok(())
                });
                if done.is_ok() {
                    self.ws.sequence_listed = pin.uids;
                }
            }
        }
        if let Some(m) = pick {
            self.ws.view_tools.marker_pick = m;
            if let Some(m) = m {
                self.ws.status = match m {
                    Marker::Start => {
                        tr("Click on the object's outline where it should start sewing. Esc cancels.")
                    }
                    Marker::End => {
                        tr("Click on the object's outline where it should finish. Esc cancels.")
                    }
                    // (From their own rows.)
                    Marker::Join | Marker::Middle => "",
                }
                .into();
            }
        }
        0
    }

    fn document_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        let fabric = self.ed.doc.settings.fabric();
        let how = self.advanced_rows("document");
        let usual = zigzag::document::Settings::default();
        let of = self.active_tab();
        let mut rows = |fm: &mut Form| {
            if fm.basic() {
                self.machine_rows(fm);
                // (`FABRICS`' names and notes are the library's: translated here.)
                fm.row(tr("Fabric"), |ui, lid| {
                    theme::document_menu(ui, "fabric")
                        .selected_text(theme::value_text(ui, if theme::snug(ui) {
                            before_note(tr(fabric.name))
                        } else {
                            tr(fabric.name)
                        }))
                        .show_value(ui, |ui| {
                            for f in FABRICS {
                                ui.selectable_value(
                                    &mut self.ed.doc.settings.fabric,
                                    f.id.to_string(),
                                    tr(f.name),
                                )
                                .on_hover_text(tr(f.about));
                            }
                        })
                        .response
                        .labelled_by(lid)
                        .on_hover_text(tr(fabric.about));
                });
                // The hoops to choose from: the machine's, then the standard
                // ones. Any other size is a custom hoop.
                let here = self.ed.doc.settings.hoop();
                let listed_label = (!self.hoop_custom)
                    .then(|| self.hoop_selected_label())
                    .flatten();
                let custom = self.hoop_custom || listed_label.is_none();
                fm.row(tr("Hoop"), |ui, lid| {
                    theme::document_menu(ui, "hoop")
                        .selected_text(theme::value_text(ui, match listed_label.as_deref() {
                            Some(name) if theme::snug(ui) => before_note(name),
                            Some(name) => name,
                            None => trc("hoop", "Custom"),
                        }))
                        .height(520.0)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show_value(ui, |ui| {
                            let hoops = self.hoop_menu();
                            let preset = self.ed.doc.settings.hoop_preset.clone();
                            let listed = hoops
                                .iter()
                                .position(|x| x.0.shape == here.shape && zigzag::machine::profile::same_hoop(x.0.size(), here.size()));
                            for (k, (hoop, name, rule)) in hoops.iter().enumerate() {
                                if *rule {
                                    ui.separator();
                                }
                                let on = !custom && preset.is_none() && listed == Some(k);
                                if ui.selectable_label(on, name).clicked() {
                                    self.ed.doc.settings.set_hoop(*hoop, None);
                                    self.hoop_custom = false;
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if let Some((id, hoop)) = self.accessory_hoop_menu(ui, custom) {
                                self.ed.doc.settings.set_hoop(hoop, Some(id));
                                self.hoop_custom = false;
                            }
                            ui.separator();
                            if ui
                                .selectable_label(custom, trc("hoop", "Custom"))
                                .on_hover_text(tr(
                                    "Any other frame: type its sewing field's width and height",
                                ))
                                .clicked()
                            {
                                // (A plain rectangle, as its size is all
                                // that's typed.)
                                self.hoop_custom = true;
                                self.ed.doc.settings.set_hoop(zigzag::hoop::Hoop::rect(here.w, here.h), None);
                                ui.close();
                            }
                        })
                        .response
                        .labelled_by(lid);
                });
                if custom {
                    // The sewing field of any other frame, width by height.
                    fm.row(tr("Size"), |ui, lid| {
                        let mut edited = false;
                        let (w, h) = &mut self.ed.doc.settings.hoop;
                        let side = zigzag::document::HOOP_SIDE_MM;
                        edited |= {
                            let field = crate::units::field_mm(ui, w, side.clone(), 1.0);
                            theme::number(ui, field)
                        }
                            .labelled_by(lid)
                            .on_hover_text(tr("Width of the hoop's sewing field"))
                            .changed();
                        ui.label("×");
                        let hr = {
                            let field = crate::units::field_mm(ui, h, side, 1.0);
                            theme::number(ui, field)
                        }
                        .on_hover_text(tr("Height of the hoop's sewing field"));
                        edited |= hr.changed();
                        hr.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::SpinButton, true, tr("Hoop height"))
                        });
                        if edited {
                            let (w, h) = self.ed.doc.settings.hoop;
                            self.ed.doc.settings.set_hoop(zigzag::hoop::Hoop::rect(w, h), None);
                        }
                    });
                }
            }
            fm.group(tr("Sewing"), |fm| {
                if fm.advanced(self.ed.doc.settings.remove_overlaps != usual.remove_overlaps) {
                    fm.item(tr("Layers"), |ui| {
                        ui.checkbox(&mut self.ed.doc.settings.remove_overlaps, tr("Remove overlaps"))
                            .on_hover_text(tr!(
                                "Don't fill areas that objects on top will cover (keeps {overlap} of overlap)",
                                overlap = crate::units::fmt_mm(0.5)
                            ));
                    });
                }
                // (Only when off: on is what nearly everyone wants, and hand
                // moves in the Sequence view stay put either way.)
                if fm.only_changed(self.ed.doc.settings.group_colors != usual.group_colors) {
                    fm.item(tr("Threads"), |ui| {
                        ui.checkbox(&mut self.ed.doc.settings.group_colors, tr("Group threads"))
                            .on_hover_text(tr(
                                "Sew each thread in as few goes as the layering allows, so there are fewer thread changes. Off: sewn exactly in the order listed. Objects moved by hand in the Sequence view stay where they're put either way.",
                            ));
                    });
                }
                if fm.rare(self.ed.doc.settings.hat_order) {
                    fm.item(tr("Order"), |ui| {
                        ui.checkbox(&mut self.ed.doc.settings.hat_order, tr("Cap order"))
                            .on_hover_text(tr("Sew from the center out and the bottom up, grouping colors, so puckering is pushed away"));
                    });
                }
                if fm.advanced(self.ed.doc.settings.over_sewn != usual.over_sewn) {
                    fm.item(tr("Travel"), |ui| {
                        ui.checkbox(&mut self.ed.doc.settings.over_sewn, tr("Sew over fill"))
                            .on_hover_text(tr(
                                "Where the thread can't get from one part of an object to the next out of sight (under stitches still to come, or under what's sewn on top): off, it's cut; on, it's sewn over the fill already there. On saves cuts, and the running stitch shows on top of the fill.",
                            ));
                    });
                }
            });
            if fm.basic() {
                // (Connect and Blend, which trade cuts for thread that shows,
                // are in Stitch › Simplify Design…, with what they save.)
                fm.row(tr("Preview on"), |ui, lid| {
                    ui.color_edit_button_srgb(&mut self.ed.doc.settings.cloth)
                        .labelled_by(lid)
                        .on_hover_text(tr("Your hat's color, for the preview (saved with the design; doesn't change the stitches)"));
                    if crate::cloth_view::picker(ui, &mut self.ed.doc.settings, &mut self.prefs.fabric_list) {
                        self.prefs.save();
                    }
                });
            }
            // (How narrow a satin may be is the person's, for every
            // design: Settings › Checks.)
        };
        let left_out = theme::basic_form(ui, "doc-form", of, how, &mut rows);
        if how == (Advanced::Folded { open: true }) && left_out > 0 {
            theme::advanced_form(ui, "doc-form", &mut rows);
        }
        self.show_more(ui, "document", how, left_out > 0);
    }

    /// What becomes of `panel`'s advanced rows: below the others, where
    /// the panel's More opens them (each panel's as it was left), or
    /// with Settings › General's Show advanced settings, among them. (In
    /// the Compact layout, always the first: it's for less on screen.)
    pub(crate) fn advanced_rows(&self, panel: &str) -> Advanced {
        if self.prefs.advanced && !self.prefs.compact {
            return Advanced::Shown;
        }
        let open = self.prefs.fold_open(&format!("more-{panel}"), false);
        Advanced::Folded { open }
    }

    /// Which of the Stitch panel's heights it has: 0 with its advanced
    /// rows put away, 1 with them showing.
    fn stitch_rows_shown(&self) -> usize {
        usize::from(self.advanced_rows("stitch") != Advanced::Folded { open: false })
    }

    /// At the bottom of `panel`, when it has `more` rows than it shows (or
    /// would, shut): the button that opens them or puts them away. Where
    /// the panel scrolls, it's under that instead (see `panel_with`).
    pub(crate) fn show_more(
        &mut self,
        ui: &mut egui::Ui,
        panel: &'static str,
        how: Advanced,
        more: bool,
    ) {
        let Advanced::Folded { open } = how else { return };
        if !more {
            return;
        }
        if self.dock_ui.body_max.is_some() {
            self.dock_ui.foot_more = Some((panel, open));
            return;
        }
        // (As far under the last row, however close together they are.)
        ui.add_space((theme::space::M - ui.spacing().item_spacing.y).max(0.0));
        let clicked = ui.scope(|ui| theme::more_button(ui, open)).inner;
        if clicked {
            self.prefs.set_fold(&format!("more-{panel}"), !open);
        }
    }

    // ------------------------------------------------------------ transform

    fn transform_body(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = theme::space::S;
        if !self.has_selection() {
            caption(ui, tr("Nothing selected."));
            return;
        }
        // (A Background's place and size are the hoop's: to read, not set.)
        let movable = !self.ed.background_alone();
        let how = self.advanced_rows("transform");
        let more = ui.add_enabled_ui(movable, |ui| self.layout_panel(ui, how)).inner;
        self.show_more(ui, "transform", how, more);
    }
}

/// Under the Connect bar (Simplify Design's): the cuts there are, and how
/// many it saved.
pub(crate) fn connect_note(connect_mm: f64, cuts: usize, bridged: usize) -> String {
    if bridged > 0 {
        // (In words: the app's font has no arrow.)
        trn!("{n} cut down to {cuts}", "{n} cuts down to {cuts}", n = cuts + bridged, cuts = cuts)
    } else if connect_mm > 0.0 && cuts > 0 {
        trn!("{n} cut: none this short", "{n} cuts: none this short", n = cuts)
    } else if cuts > 0 {
        trn!(
            "{n} cut: drag to sew across the short ones",
            "{n} cuts: drag to sew across the short ones",
            n = cuts
        )
    } else {
        tr("No cuts").to_string()
    }
}

/// Where layers dragged in the Layers list would go.
#[derive(Clone, Debug)]
struct LayerDrop {
    /// Sewn before the object numbered so (past the last: at the end).
    before: usize,
    /// The line that shows it: its height and its left end.
    y: f32,
    x: f32,
    /// The group they'd be in there (none: at the top, in no group).
    group: Option<String>,
    /// Dropped on a group's row, to go into it: the row, lit instead of
    /// a line.
    onto: Option<Rect>,
}

/// A Layers row's picture of its object, square.
const THUMB: f32 = 18.0;
/// How far a group's layers are set in from it: their pictures clear of
/// its own, their arrows under it (as Illustrator lists them).
const NEST: f32 = THUMB + 10.0;
/// What a Sequence row's menus set on its object.
#[derive(Clone, Copy)]
enum RowCommand {
    /// Cut before it (or leave that to the planner).
    Before(bool),
    /// Cut after it (or leave that to the planner).
    Trim(bool),
    /// Not cut after it: on to the next by a jump or a run (or as planned).
    Join(Option<Join>),
    /// The machine stops after it (or not).
    Stop(bool),
}

/// One choice of a letter's bar: its mark, lit while it's the one set,
/// named when pointed at. True when clicked.
fn mark_button(ui: &mut egui::Ui, p: &theme::Pal, mark: Mark, label: &str, on: bool) -> bool {
    mark_toggle(ui, p, mark, label, label, on)
}

/// [`mark_button`], named `label` and explained by `tip` when pointed at
/// (the Text panel's Link row).
pub(crate) fn mark_toggle(ui: &mut egui::Ui, p: &theme::Pal, mark: Mark, label: &str, tip: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    if on {
        ui.painter().rect_filled(r, 6.0, p.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, p.hover);
    }
    let ink = if on {
        p.accent
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    paint_mark(ui.painter(), r, mark, ink);
    resp.on_hover_text(tip).clicked()
}

/// A mark in a Sequence row's two command places.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mark {
    /// A cut: scissors.
    Trim,
    /// The machine stops: a square.
    Stop,
    /// On to the next object uncut, the needle carried: an arc.
    Jump,
    /// On to the next object uncut, sewn there: a line of stitches.
    Run,
    /// The last object sewn: the thread's end.
    End,
    /// Nothing set before it: the object's start.
    Before,
    /// Nothing set after it: the object's end.
    After,
    /// Where its sewing starts, set: an open dot; where it ends, a filled
    /// one (the Stitch panel's Sewing menus). Neither: a dashed ring,
    /// wherever the planner puts it after clearing the point.
    SewStart,
    SewEnd,
    Planned,
}

/// Paint `mark` in the middle of `r`.
pub(crate) fn paint_mark(painter: &egui::Painter, r: Rect, mark: Mark, c: Color32) {
    let b = Rect::from_center_size(r.center(), Vec2::splat(12.0));
    let at = |x: f32, y: f32| Pos2::new(b.left() + x * b.width(), b.top() + y * b.height());
    let s = Stroke::new(1.2, c);
    match mark {
        Mark::Trim => {
            painter.line_segment([at(0.3, 0.62), at(0.82, 0.08)], s);
            painter.line_segment([at(0.7, 0.62), at(0.18, 0.08)], s);
            painter.circle_stroke(at(0.22, 0.8), 2.0, s);
            painter.circle_stroke(at(0.78, 0.8), 2.0, s);
        }
        Mark::Stop => {
            painter.rect_filled(Rect::from_center_size(b.center(), Vec2::splat(7.0)), 1.5, c);
        }
        Mark::Jump => {
            // From one point over to another.
            let arc: Vec<Pos2> = (0..=10)
                .map(|k| {
                    let u = k as f32 / 10.0;
                    at(0.12 + 0.76 * u, 0.72 - 1.9 * u * (1.0 - u))
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.circle_filled(at(0.12, 0.72), 1.4, c);
            painter.circle_filled(at(0.88, 0.72), 1.4, c);
        }
        Mark::Run => {
            // Stitches from one point to another.
            for x in [0.1, 0.42, 0.74] {
                painter.line_segment([at(x, 0.5), at(x + 0.18, 0.5)], s);
            }
            painter.circle_filled(at(0.05, 0.5), 1.4, c);
            painter.circle_filled(at(0.95, 0.5), 1.4, c);
        }
        Mark::End => {
            painter.line_segment([at(0.15, 0.5), at(0.7, 0.5)], s);
            painter.line_segment([at(0.82, 0.2), at(0.82, 0.8)], Stroke::new(2.0, c));
        }
        // (Smaller than a stop's square: told apart from it at a glance.)
        Mark::SewStart => {
            painter.circle_stroke(b.center(), 2.4, s);
        }
        Mark::SewEnd => {
            painter.circle_filled(b.center(), 2.6, c);
        }
        Mark::Planned => {
            // A ring of short dashes, as big as a stop's square.
            let (o, r) = (b.center(), 3.6);
            for k in 0..6 {
                let a = k as f32 * std::f32::consts::TAU / 6.0;
                let arc: Vec<Pos2> = (0..=4)
                    .map(|j| {
                        let t = a + j as f32 / 4.0 * std::f32::consts::TAU / 12.0;
                        o + Vec2::new(t.cos(), t.sin()) * r
                    })
                    .collect();
                painter.add(egui::Shape::line(arc, s));
            }
        }
        Mark::Before | Mark::After => {
            // The object's start, or its end (as the keys that go to a
            // line's are marked): a bar at that side and an arrow to it.
            let (bar, from, to, wing) = if mark == Mark::Before {
                (0.1, 0.92, 0.32, 0.22)
            } else {
                (0.9, 0.08, 0.68, -0.22)
            };
            painter.line_segment([at(bar, 0.2), at(bar, 0.8)], s);
            painter.line_segment([at(from, 0.5), at(to, 0.5)], s);
            painter.line_segment([at(to + wing, 0.28), at(to, 0.5)], s);
            painter.line_segment([at(to + wing, 0.72), at(to, 0.5)], s);
        }
    }
}

/// The Layers list's eye and lock columns, at the left of every row (as
/// in Illustrator's Layers, and VectorCraft's): how wide each is, and
/// the two together.
const FLAG_COL: f32 = 18.0;
const GUTTER: f32 = 2.0 * FLAG_COL + 2.0;

/// Where things are along a Layers or Sequence row: the first part's
/// width, and the rest measured from where the row's own start (its
/// indent).
#[derive(Clone, Copy)]
struct RowCols {
    /// In the Compact layout, or a narrow panel in either: no eye and lock
    /// (they're in the row's menu), no stitch type's icon and no stitch
    /// count.
    compact: bool,
    /// The eye's and the lock's columns.
    gutter: f32,
    /// How far what's in a group is set in from it.
    nest: f32,
    /// The middles of the arrow, the picture and the stitch type's icon.
    arrow: f32,
    picture: f32,
    kind: Option<f32>,
    /// Where the name starts: a group's, an object's and a letter's.
    group_name: f32,
    name: f32,
    letter: f32,
}

impl RowCols {
    fn of(compact: bool) -> RowCols {
        if compact {
            RowCols {
                compact,
                gutter: 0.0,
                nest: 12.0,
                arrow: 8.0,
                picture: 25.0,
                kind: None,
                group_name: 39.0,
                name: 39.0,
                letter: 18.0,
            }
        } else {
            RowCols {
                compact,
                gutter: GUTTER,
                nest: NEST,
                arrow: 10.0,
                picture: 29.0,
                kind: Some(50.0),
                group_name: 44.0,
                name: 62.0,
                letter: 30.0,
            }
        }
    }

    /// The part of a row to the right of its eye and lock.
    fn body(&self, row: Rect) -> Rect {
        Rect::from_min_max(Pos2::new(row.left() + self.gutter, row.top()), row.max)
    }

    /// Whether the pointer at `at` is on a row's eye or lock.
    fn flag(&self, row: Rect, at: Option<Pos2>) -> Option<Flag> {
        if self.compact { None } else { gutter_flag(row, at) }
    }

    /// What a click at `at` takes off in a Compact row: the mark over its
    /// `picture` (see [`paint_flags`]), if it's on that.
    fn badge(&self, picture: Rect, at: Option<Pos2>, hidden: bool, locked: bool) -> Option<Flag> {
        if !self.compact || !at.is_some_and(|q| picture.contains(q)) {
            None
        } else if hidden {
            Some(Flag::Hide)
        } else {
            locked.then_some(Flag::Lock)
        }
    }
}

/// The arrow of the group whose row (a top one, not in a narrow panel)
/// is at `row`.
#[cfg(test)]
pub(crate) fn group_arrow(ctx: &egui::Context, row: Rect) -> Pos2 {
    let cols = RowCols::of(theme::compact(ctx));
    Pos2::new(row.left() + cols.gutter + cols.arrow, row.center().y)
}

/// A row at one end of the connection lit on the canvas: a green bar
/// down its left edge.
fn paint_route_end(painter: &egui::Painter, body: Rect, green: Color32) {
    let bar = Rect::from_min_size(body.min, Vec2::new(3.0, body.height()));
    painter.rect_filled(bar.shrink2(Vec2::new(0.0, 3.0)), 1.5, green);
}

/// The room a Compact row's ⋮ takes.
const ROW_MENU_W: f32 = 18.0;

/// A Compact row's ⋮, at its right end while a mouse is over the row (or
/// its menu is open). Not for a finger: holding one on the row opens the
/// same menu, as a right-click does.
fn row_menu_button(ui: &egui::Ui, row: Rect, id: egui::Id, ink: Color32) -> Option<egui::Response> {
    let open = egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
    let over = ui.rect_contains_pointer(row) && !ui.input(|i| i.any_touches() || i.pointer.is_decidedly_dragging());
    if !open && !over {
        return None;
    }
    let r = Rect::from_center_size(
        Pos2::new(row.right() - 4.0 - ROW_MENU_W / 2.0, row.center().y),
        Vec2::new(ROW_MENU_W, 22.0),
    );
    let resp = ui.interact(r, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Layer Options")));
    if resp.hovered() || open {
        ui.painter().rect_filled(r, 5.0, ink.gamma_multiply(0.16));
    }
    for k in [-1.0, 0.0, 1.0] {
        ui.painter().circle_filled(r.center() + Vec2::new(0.0, 4.5 * k), 1.4, ink);
    }
    Some(resp)
}

/// The layers a row's menu is for: the row's, or the whole selection when
/// they're in it.
fn menu_of(row: &[usize], selected: &std::collections::HashSet<usize>) -> Vec<usize> {
    if !row.is_empty() && row.iter().all(|i| selected.contains(i)) {
        selected.iter().copied().collect()
    } else {
        row.to_vec()
    }
}

/// A menu that scrolls where it's taller than the window (a tablet's).
fn scrolled(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let most = ui.ctx().content_rect().height() - 4.0 * theme::space::M;
    // (As tall as it needs, up to that: left to itself it opens a few rows
    // high the first time, before it knows what's in it, with a scroll bar.)
    egui::ScrollArea::vertical()
        .max_height(most)
        .min_scrolled_height(most)
        .show(ui, add);
}

/// The room kept clear of the name at a Compact row's right end, with a
/// gap before it: for its word ("off", `text` wide) or its ⋮, whichever's
/// there. Neither: the name has it all.
fn compact_end(text: f32, menu: bool) -> f32 {
    let w = text.max(if menu { ROW_MENU_W - 4.0 } else { 0.0 });
    if w > 0.0 { w + 6.0 } else { 0.0 }
}

/// Over a Compact row's picture (or its thread), dimmed under it to show
/// on any color: a crossed-out eye where it's hidden, or else a padlock
/// where it's locked. (There's room for one: both, it's the eye, which
/// says why it isn't on the canvas. Its menu has both.) A click on it takes it
/// off (see [`RowCols::badge`]), so it's darker under the pointer (at
/// `hover`), and the eye's open, as it would be.
fn paint_flags(
    painter: &egui::Painter,
    picture: Rect,
    hidden: bool,
    locked: bool,
    hover: Option<Pos2>,
) {
    let hot = hover.is_some_and(|q| picture.contains(q));
    let (icon, size) = match (hidden, locked) {
        (true, _) if hot => (Icon::Eye, 14.0),
        (true, _) => (Icon::EyeOff, 14.0),
        (_, true) => (Icon::Lock, 12.0),
        _ => return,
    };
    if hot {
        painter.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.rect_filled(picture, 3.0, Color32::from_black_alpha(if hot { 210 } else { 150 }));
    let at = Rect::from_center_size(picture.center(), Vec2::splat(size));
    icons::paint(painter, at, icon, Color32::WHITE);
}

/// Why an object can't be joined to the next.
fn nothing_after() -> &'static str {
    tr("The last object in this thread: the thread ends here anyway")
}

/// One thing the thread can be told to do after an object, or after each of
/// several (see [`Studio::after_choices`]).
struct AfterChoice {
    mark: Mark,
    label: &'static str,
    /// Set already, for all of them.
    on: bool,
    /// What choosing it sets, and on which. None: nothing to choose.
    set: Option<Vec<(usize, RowCommand)>>,
}

/// What an object's choices of what the thread does after it are made
/// from.
#[derive(Clone, Copy)]
struct AfterBar {
    i: usize,
    /// The object sewn next, when the cut is its Trim Before.
    next_cut: Option<usize>,
    /// The thread goes on by a route that's been drawn for it.
    routed: bool,
    /// It has something set of its own (not the next one's Trim Before).
    own: bool,
    /// It's the last of its thread: nothing to go on to.
    block_end: bool,
    /// It's the last sewn in its thread (not only before its own stop).
    thread_end: bool,
    /// An agent set what's set.
    by_agent: bool,
}

/// Which column of a row the pointer at `at` is in, if either.
fn gutter_flag(row: Rect, at: Option<Pos2>) -> Option<Flag> {
    let x = at?.x - row.left();
    if !(0.0..2.0 * FLAG_COL).contains(&x) {
        None
    } else if x < FLAG_COL {
        Some(Flag::Hide)
    } else {
        Some(Flag::Lock)
    }
}

/// A row's eye (there while it's shown) and lock (there while it's
/// locked; faint under the pointer otherwise, to say it can be).
fn eye_and_lock(
    painter: &egui::Painter,
    row: Rect,
    pointer: Option<Pos2>,
    hidden: bool,
    locked: bool,
    p: &theme::Pal,
) {
    let cell = |k: f32, size: f32| {
        Rect::from_center_size(
            Pos2::new(row.left() + (k + 0.5) * FLAG_COL, row.center().y),
            Vec2::splat(size),
        )
    };
    // (The eye is a wide shape and the padlock a narrow one: drawn in
    // boxes of these sizes they come out about the same height and
    // weight, and neither looks the bigger.)
    const EYE: f32 = 11.0;
    const LOCK: f32 = 13.0;
    let over = gutter_flag(row, pointer);
    if !hidden {
        icons::paint(painter, cell(0.0, EYE), Icon::Eye, p.secondary);
    } else if over == Some(Flag::Hide) {
        icons::paint(painter, cell(0.0, EYE), Icon::Eye, p.tertiary);
    }
    if locked {
        icons::paint(painter, cell(1.0, LOCK), Icon::Lock, p.text);
    } else if over == Some(Flag::Lock) {
        icons::paint(painter, cell(1.0, LOCK), Icon::Lock, p.tertiary);
    }
}

/// In a test: open (or shut) the Stitch panel's Sewing menu `menu`
/// ("Start" or "End").
#[cfg(test)]
fn press_sewing_menu(h: &mut egui_kittest::Harness<'_, Studio>, menu: &str) {
    use egui_kittest::kittest::{NodeT, Queryable};
    let node = h
        .query_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().label().as_deref() == Some("Sewing") && n.accesskit_node().value().as_deref() == Some(menu))
        .unwrap_or_else(|| panic!("no Sewing menu {menu}"));
    node.scroll_to_me();
    h.run_steps(3);
    let at = h
        .query_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().label().as_deref() == Some("Sewing") && n.accesskit_node().value().as_deref() == Some(menu))
        .unwrap()
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
}

/// In a test: whether `row` of the Stitch panel's Sewing menu `menu` is
/// set (checked or selected), the menu opened to see and shut again.
#[cfg(test)]
pub(crate) fn sewing_menu_has(h: &mut egui_kittest::Harness<'_, Studio>, menu: &str, row: &str) -> bool {
    use egui_kittest::kittest::{NodeT, Queryable};
    press_sewing_menu(h, menu);
    let on = h
        .query_all_by_label(row)
        .find(|n| matches!(n.accesskit_node().role(), egui::accesskit::Role::CheckBox | egui::accesskit::Role::RadioButton))
        .unwrap_or_else(|| panic!("no {row} in the {menu} menu"))
        .accesskit_node()
        .toggled()
        == Some(egui::accesskit::Toggled::True);
    press_sewing_menu(h, menu);
    on
}

/// In a test: open the Stitch panel's Sewing menu `menu` ("Start" or
/// "End") and choose `row` in it.
#[cfg(test)]
pub(crate) fn choose_in_sewing_menu(h: &mut egui_kittest::Harness<'_, Studio>, menu: &str, row: &str) {
    use egui_kittest::kittest::{NodeT, Queryable};
    press_sewing_menu(h, menu);
    h.query_all_by_label(row)
        .find(|n| matches!(n.accesskit_node().role(), egui::accesskit::Role::MenuItem
            | egui::accesskit::Role::Button | egui::accesskit::Role::CheckBox | egui::accesskit::Role::RadioButton))
        .unwrap_or_else(|| panic!("no {row} in the {menu} menu"))
        .click();
    h.run_steps(3);
}

impl Studio {
    /// `Editor::block_pin` (in `zigzag::editor::sequence`).
    pub(crate) fn block_pin(&self, listed: &[usize], of: &[usize]) -> BlockPin {
        self.ed.block_pin(listed, of)
    }

    /// `Workspace::sequence_order` (in `zigzag::editor::sequence`).
    pub(crate) fn sequence_order(&self) -> Vec<usize> {
        self.ws.sequence_order(&self.ed)
    }

    /// `Editor::color_runs_hid` (in `zigzag::editor::sequence`).
    #[allow(clippy::type_complexity)]
    #[cfg_attr(not(test), allow(dead_code))]
    fn color_runs_hid(&self, order: &[usize]) -> Vec<(Option<[u8; 3]>, Vec<usize>, Option<[u8; 3]>)> {
        self.ed.color_runs_hid(order)
    }
}

impl Studio {
    /// `Workspace::sequence_runs` (in `zigzag::editor::sequence`), with the window told and answered.
    pub(crate) fn sequence_runs(&self) -> Vec<SeqRun> {
        self.tell_ws();
        self.ws.sequence_runs(&self.ed)
    }

    /// `Workspace::sequence_blocks` (in `zigzag::editor::sequence`), with the window told and answered.
    pub fn sequence_blocks(&self) -> Vec<(Option<[u8; 3]>, Vec<usize>)> {
        self.tell_ws();
        self.ws.sequence_blocks(&self.ed)
    }

    /// `Workspace::sequence_move` (in `zigzag::editor::sequence`), with the window told and answered.
    pub(crate) fn sequence_move(&mut self, moving: &[usize], before: usize) -> bool {
        self.tell_ws();
        let r = self.ws.sequence_move(&mut self.ed, moving, before);
        self.after_ws();
        r
    }

    /// `Workspace::sequence_apply` (in `zigzag::editor::tools::sequence`), with the window told and answered.
    pub fn sequence_apply(
        &mut self,
        blocks: &[(Option<[u8; 3]>, Vec<usize>)],
        now: Vec<usize>,
        moved: &[usize],
    ) -> bool {
        self.tell_ws();
        let r = self.ws.sequence_apply(&mut self.ed, blocks, now, moved);
        self.after_ws();
        r
    }

    /// `Workspace::sequence_step_color` (in `zigzag::editor::tools::sequence`), with the window told and answered.
    pub(crate) fn sequence_step_color(&mut self, delta: isize) {
        self.tell_ws();
        self.ws.sequence_step_color(&mut self.ed, delta);
        self.after_ws();
    }
}

/// What a menu of checkboxes says is on: their names, or none.
fn listed<'a>(on: impl Iterator<Item = &'a str>) -> String {
    let on: Vec<&str> = on.collect();
    if on.is_empty() { tr("None").to_string() } else { on.join(", ") }
}

/// A name without what's said after it: "Standard" of "Standard (twill,
/// denim, patches)", "100 × 100 mm" of "100 × 100 mm · Skitch / PE".
fn before_note(name: &str) -> &str {
    name.split(['(', '（', '·']).next().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(name)
}

/// Center both marks in the button, independent of the font's baseline.
fn thread_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let mark = egui::Atom::paint([8., 15.], move |ui, args| {
        icons::paint(ui.painter(), args.rect, icon, args.fallback_text_color);
    });
    let r = ui.add(egui::Button::new(mark).small());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    r
}

/// See [`Studio::satin_said`].
struct SatinSaid {
    uid: usize,
    /// It's sewn as a fill, and why. Empty when it isn't.
    filled: String,
    /// It's sewn in rows that turn with it: wider than a satin stitch goes.
    rows: Option<String>,
    /// Whether it can be drawn in to a satin stitch's width.
    narrows: bool,
}

impl SatinSaid {
    fn any(&self) -> bool {
        !self.filled.is_empty() || self.rows.is_some()
    }

    /// Say it. Whether Narrow to Satin Width was clicked, the way to a
    /// stitch right across it.
    fn show(&self, ui: &mut egui::Ui) -> bool {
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
fn satin_shape_rows(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    id: egui::Id,
    default_width: f64,
    (show_brushes, fixed): (bool, bool),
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
        fm.details(id, |fm| satin_shape_controls(fm, pr, mixed, default_width, (show_brushes, fixed)));
    }
}

/// A satin line's brush, and the angle a flat or an oval one is held at.
fn satin_brush_rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, show_menu: bool) {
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
            for brush in SatinBrush::ALL {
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
    (show_brushes, fixed): (bool, bool),
) {
    if pr.is_border() {
        satin_brush_rows(fm, pr, mixed, show_brushes);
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

fn satin_dimensions(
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

/// Mirror the arrow and the starting point together. The accessible
/// labels stay the same in a compact dock and a full-width one.
fn ripple_direction(ui: &mut egui::Ui, reverse: &mut bool, mixed: bool) -> bool {
    let p = theme::pal_ui(ui);
    let size = Vec2::new(76.0_f32.min(ui.available_width()), 24.);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(bar, 6., p.control);
    for (back, label) in [(false, tr("Forward")), (true, tr("Reverse"))] {
        let sign = if back { -1. } else { 1. };
        let center = bar.center() - Vec2::new(sign * bar.width() * 0.25, 0.);
        let rect = Rect::from_center_size(center, Vec2::new(bar.width() * 0.5, bar.height()));
        let response = ui.interact(rect, ui.scope_id().with(("ripple-direction", back)), Sense::click())
            .on_hover_text(label);
        let active = !mixed && *reverse == back;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), active, label));
        if active || response.hovered() {
            let fill = if !active { p.hover } else if p.dark { Color32::from_gray(99) } else { Color32::WHITE };
            ui.painter().rect_filled(rect.shrink(2.), 4., fill);
        }
        let ink = if active { p.text } else { p.secondary };
        let dx = Vec2::new(7. * sign, 0.);
        ui.painter().circle_filled(center - dx, 1.9, ink);
        ui.painter().line_segment([center - dx, center + dx], Stroke::new(1.45, ink));
        for dy in [-4., 4.] {
            ui.painter().line_segment([center + dx, center + Vec2::new(3. * sign, dy)], Stroke::new(1.45, ink));
        }
        if response.clicked() && !active {
            *reverse = back;
            return true;
        }
    }
    false
}

/// Bound the closed selector to the slider track. ComboBox::width alone
/// sets a minimum, so long names could push the details button out of line.
fn stitch_menu<R>(
    ui: &mut egui::Ui,
    lid: egui::Id,
    menu: egui::ComboBox<'_>,
    tip: &str,
    items: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let width = theme::length_slider_width(ui);
    ui.scope(|ui| {
        ui.set_width(width);
        if theme::narrow(ui) {
            ui.spacing_mut().button_padding.x = 3.;
            ui.spacing_mut().icon_width = 10.;
        }
        let mut shown = menu.width(width).truncate().show_ui(ui, items);
        shown.response = shown.response.labelled_by(lid).on_hover_text(tip);
        shown
    }).inner
}

#[derive(Default)]
struct SatinControls {
    on_line: bool,
    // Different nonzero amounts still share the Random mode.
    mixed_edges: bool,
    chosen_edge: Option<bool>,
    preview: Option<Setting>,
    show_brushes: bool,
    show_styles: bool,
    show_corners: bool,
}

fn satin_stitch_rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, id: egui::Id, satin: &mut SatinControls) {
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

/// Keep the selector and its details together, including when a custom
/// inset or gap brings the whole group above More in a compact panel.
fn underlay_rows(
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
fn combined_underlay_length(fm: &mut Form, mixed: &Mixed, length: &mut Option<f64>) {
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

/// A [`value_row`] for setting `s` of everything selected (see [`Mixed`]).
/// Returns whether its slider is hovered or being dragged.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_row(
    fm: &mut Form,
    mixed: &Mixed,
    s: Setting,
    label: &str,
    value: &mut Option<f64>,
    default: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    step: f64,
    tip: &str,
) -> bool {
    let many = mixed.has(s);
    let (r, set) =
        theme::value_row_of(fm, label, value, default, range, suffix, step, tip, many);
    // (Let go at its default, the row unsets it: see `Mixed::unset`.)
    if r.changed() && value.is_none() {
        *value = mixed.unset((default / step).round() * step);
    }
    mixed.set(s, set);
    r.hovered() || r.dragged()
}


/// The Angle row Fill has (and couching in zigzag rows): a slider, the
/// value, and the Row Shape menu, how the rows are laid now (`laid`).
/// Returns what was chosen in the menu.
fn angle_row(fm: &mut Form, pr: &mut Params, mixed: &Mixed, laid: Option<Laid>) -> Option<RowsChoice> {
    let mut chosen = None;
    fm.row(tr("Angle"), |ui, lid| {
        let shown = pr.angle.unwrap_or(defaults::FILL_ANGLE);
        let mut v = shown;
        // (Shorter than the others' where there isn't room: past the
        // value is the Row Shape menu. It keeps its place, whatever the
        // value, whose box is always as wide as its widest takes.)
        let value_w = {
            let font = egui::TextStyle::Button.resolve(ui.style());
            let text = ui.painter().layout_no_wrap("-90°".to_string(), font, Color32::WHITE);
            if theme::narrow(ui) {
                text.size().x
            } else {
                (text.size().x + 2.0 * ui.spacing().button_padding.x).max(ui.spacing().interact_size.x)
            }
        };
        let menu_w = theme::icon_menu_w(ui);
        let gap = ui.spacing().item_spacing.x;
        let past = gap + value_w + gap + menu_w;
        ui.spacing_mut().slider_width = (ui.available_width() - past).clamp(24.0, 100.0);
        let many = mixed.has(Setting::Angle);
        let usual = defaults::FILL_ANGLE;
        let (r, back) =
            theme::slider_home(ui, &mut v, many, -90.0..=90.0, 1.0, usual);
        let r = r
            .labelled_by(lid)
            .on_hover_text(tr("Or drag across the shape with the Fill Angle tool (G)"));
        let least = std::mem::replace(&mut ui.spacing_mut().interact_size.x, value_w);
        let (d, typed) = theme::number_of(ui, &mut v, many, "°", |d| d.range(-90.0..=90.0));
        ui.spacing_mut().interact_size.x = least;
        // Only a user's change counts: the slider snaps to whole
        // degrees, and a non-uniform scale leaves fractions.
        let touched = r.dragged()
            || r.clicked()
            || r.has_focus()
            || d.dragged()
            || d.has_focus()
            || d.lost_focus();
        let set = many && (theme::slid(&r) || typed);
        mixed.set(Setting::Angle, set);
        if set || ((r.changed() || d.changed()) && touched && v != shown) {
            // (A line laid across it goes round with it: see `turn_line`.)
            pr.angle = Some(v);
        }
        if back {
            pr.angle = mixed.unset(usual);
            mixed.set(Setting::Angle, many);
        }
        let menu = Rect::from_min_size(
            Pos2::new(r.rect.right() + gap + value_w + gap, d.rect.top()),
            Vec2::new(menu_w, d.rect.height()),
        );
        chosen = row_shape_menu(ui, menu, laid);
        ui.advance_cursor_after_rect(menu);
    });
    chosen
}

/// Whether one was chosen for setting `s` of everything selected, by
/// `choose`, given whether they've different ones (see [`Mixed`]).
fn mixed_choice(mixed: &Mixed, s: Setting, choose: impl FnOnce(bool) -> bool) -> bool {
    let chosen = choose(mixed.has(s));
    mixed.set(s, chosen);
    chosen
}

/// Miniature stitch rows, drawn in the menu's own foreground color.
fn fill_style_icon(t: zigzag::stitch::fill::Texture) -> egui::Atom<'static> {
    egui::Atom::paint([22.0, 14.0], move |ui, args| {
        paint_fill_style(ui.painter(), args.rect, t, args.fallback_text_color);
    })
}

/// A fill style's picture, 22 by 14 points, in the middle of `at`.
pub(crate) fn paint_fill_style(
    painter: &egui::Painter,
    at: Rect,
    t: zigzag::stitch::fill::Texture,
    color: Color32,
) {
    use zigzag::stitch::fill::Texture;
    let rect = Rect::from_center_size(at.center(), Vec2::new(22.0, 14.0));
    let line = |x: f32, y: f32, end: f32, rise: f32| {
        let start = rect.min + egui::vec2(x, y);
        painter.line_segment([start, start + egui::vec2(end - x, -rise)], Stroke::new(1.4, color));
    };
    if t == Texture::STANDARD || t == Texture::NATURAL {
        let splits = if t == Texture::STANDARD { [5., 9., 13., 17.] } else { [14., 6., 17., 9.] };
        for (i, split) in splits.into_iter().enumerate() {
            let y = 2.5 + 3.0 * i as f32;
            line(1., y, split - 1.5, 0.);
            line(split + 1.5, y, 21., 0.);
        }
    } else if t == Texture::FUR {
        for (i, (a, b)) in [(5., 17.), (1., 21.), (4., 15.), (2., 19.)].into_iter().enumerate() {
            line(a, 4.0 + 3.0 * i as f32, b, 3.);
        }
    } else if t == Texture::THREAD_PAINTING {
        for (i, end) in [12., 19., 15., 21., 10.].into_iter().enumerate() {
            line(1., 1.5 + 2.75 * i as f32, end, 0.);
        }
    } else {
        icons::paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(14.0)), Icon::ViewOptions, color);
    }
}

/// How a fill's rows are laid: what the Row Shape menu shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Laid {
    /// At its angle, with no line.
    Straight,
    /// Along the line [`zigzag::document::Document::follow_shape`] lays.
    Follow,
    /// Along one of the shapes' lines, turned over or not.
    Shape(zigzag::document::RowShape, bool),
    /// Along a line of its own, bent by hand.
    Custom,
    /// Along one of those two, which being worked out.
    Line,
}

/// Which fills the Row Shape menu is for and how they were (their lines,
/// the outlines), in hashes.
type LaidKey = (u64, u64, u64);

/// How the rows of the fills the Row Shape menu is for are laid, kept
/// between frames: see [`Studio::laid_rows`].
#[derive(Default)]
pub struct LaidRows {
    known: Option<(LaidKey, Option<Laid>)>,
    /// Whether their lines go down the middles of their shapes, being
    /// worked out on a thread of its own, and for which fills.
    finding: Option<(LaidKey, std::sync::mpsc::Receiver<Option<Laid>>)>,
}

impl Laid {
    fn icon(self) -> Icon {
        use crate::icons::Rows;
        match self {
            Laid::Straight => Icon::Rows(Rows::Straight, false),
            Laid::Follow | Laid::Custom | Laid::Line => Icon::Rows(Rows::Follow, false),
            Laid::Shape(shape, over) => Icon::Rows(row_shape_icon(shape), over),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Laid::Straight => trc("row shape", "Straight"),
            Laid::Follow => tr("Follow Shape"),
            Laid::Shape(shape, _) => row_shape_name(shape),
            Laid::Custom | Laid::Line => tr("Custom Line"),
        }
    }
}

fn row_shape_icon(shape: zigzag::document::RowShape) -> crate::icons::Rows {
    use crate::icons::Rows;
    use zigzag::document::RowShape;
    match shape {
        RowShape::Arc => Rows::Arc,
        RowShape::Peak => Rows::Peak,
        RowShape::Wave => Rows::Wave,
    }
}

fn row_shape_name(shape: zigzag::document::RowShape) -> &'static str {
    use zigzag::document::RowShape;
    match shape {
        RowShape::Arc => tr("Arc"),
        RowShape::Peak => tr("Peak"),
        RowShape::Wave => tr("Wave"),
    }
}

/// What was chosen in the Row Shape menu.
enum RowsChoice {
    Straight,
    Follow,
    Lay(zigzag::document::RowShape),
    Flip(zigzag::document::RowShape),
}

/// The menu at the end of a fill's Angle row, in `rect`: how its rows are
/// laid (`laid`; none where the selected fills' differ), and Flip, to turn
/// an arc, a peak or a wave over. Choosing what it is already does nothing.
fn row_shape_menu(ui: &mut egui::Ui, rect: Rect, laid: Option<Laid>) -> Option<RowsChoice> {
    use crate::flyout::{RowIcon, menu_row_told};
    use zigzag::document::RowShape;
    let now = laid.map_or(tr("Mixed"), Laid::name);
    theme::icon_menu(ui, rect, "row-shape", laid.map(Laid::icon), tr("Row Shape"), now, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut chosen = None;
        let mut row = |ui: &mut egui::Ui, of: Laid, on: bool, tip: &str, choice: Option<RowsChoice>| {
            if menu_row_told(ui, RowIcon::Icon(of.icon()), of.name(), "", on, true, tip).clicked() {
                if !on {
                    chosen = choice;
                }
                ui.close();
            }
        };
        row(
            ui,
            Laid::Straight,
            laid == Some(Laid::Straight),
            tr("Rows straight across at the fill angle, with no line"),
            Some(RowsChoice::Straight),
        );
        row(
            ui,
            Laid::Follow,
            laid == Some(Laid::Follow),
            tr("Lay the line down the middle of the shape: its rows run the way the shape does, round its bends"),
            Some(RowsChoice::Follow),
        );
        let is = |shape: RowShape| matches!(laid, Some(Laid::Shape(s, _)) if s == shape);
        for (shape, tip) in [
            (RowShape::Arc, tr("Rows in arcs: the line laid as an arc of a circle from side to side")),
            (RowShape::Peak, tr("Rows in chevrons: the line laid as two halves meeting in a point")),
            (RowShape::Wave, tr("Rows in an S: the line laid as a wave from side to side")),
        ] {
            row(ui, Laid::Shape(shape, false), is(shape), tip, Some(RowsChoice::Lay(shape)));
        }
        // (Only while it has one: what it is, not something to choose.)
        if laid == Some(Laid::Custom) {
            row(ui, Laid::Custom, true, tr("A line laid or bent by hand, with the Fill Angle tool (G) or the path tools"), None);
        }
        ui.separator();
        let flips = match laid {
            Some(Laid::Shape(shape, _)) => Some(shape),
            _ => None,
        };
        if menu_row_told(ui, RowIcon::None, tr("Flip"), "", false, flips.is_some(), tr("Turn an arc, a peak or a wave over"))
            .clicked()
        {
            chosen = flips.map(RowsChoice::Flip);
            ui.close();
        }
        chosen
    })
    .flatten()
}

impl Studio {
    /// How the rows of `fills` are laid, if all the same way (turned over
    /// only if all of them are). Worked out again only when a line, its
    /// angle or an outline has changed, and not before the pointer's let
    /// go: an arc is searched for. Whether a line is Follow Shape's takes
    /// finding the middle of the shape, off this thread: till then it's
    /// [`Laid::Line`], whose icon is the same.
    fn laid_rows(&mut self, ui: &egui::Ui, fills: &[usize]) -> Option<Laid> {
        let shapes = &self.ed.doc.shapes;
        let (mut which, mut made) = (0xcbf29ce484222325_u64, 0xcbf29ce484222325_u64);
        let mix = |h: &mut u64, v: u64| *h = (*h ^ v).wrapping_mul(0x100000001b3);
        for &j in fills {
            let s = &shapes[j];
            mix(&mut which, s.uid as u64);
            mix(&mut made, s.params.guide.is_some().into());
            if let Some(line) = &s.params.guide {
                mix(&mut made, s.params.fill_angle().to_bits());
                for q in line {
                    for v in [q.x, q.y, q.h_in.0, q.h_in.1, q.h_out.0, q.h_out.1] {
                        mix(&mut made, v.to_bits());
                    }
                }
            }
        }
        let key = (which, self.ed.doc.plan_rev(), made);
        let cache = &mut self.dock_ui.laid_rows;
        if let Some((of, found)) = &cache.finding {
            use std::sync::mpsc::TryRecvError;
            let laid = match found.try_recv() {
                Ok(laid) => Some(laid),
                // (It failed: not to be tried again every frame.)
                Err(TryRecvError::Disconnected) => Some(Some(Laid::Custom)),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(laid) = laid {
                if cache.known.is_some_and(|k| k.0 == *of) {
                    cache.known = Some((*of, laid));
                }
                cache.finding = None;
            }
        }
        let held = ui.input(|i| i.pointer.any_down());
        let known = match cache.known {
            Some((k, laid)) if k == key || (k.0 == which && held) => laid,
            _ => {
                let doc = &self.ed.doc;
                let mut each = fills.iter().map(|&j| {
                    if shapes[j].params.guide.is_none() {
                        Laid::Straight
                    } else {
                        doc.row_shape(j).map_or(Laid::Line, |(shape, over)| Laid::Shape(shape, over))
                    }
                });
                let first = each.next()?;
                let laid = each.try_fold(first, |all, one| match (all, one) {
                    (Laid::Shape(a, x), Laid::Shape(b, y)) if a == b => Some(Laid::Shape(a, x && y)),
                    _ => (all == one).then_some(all),
                });
                cache.known = Some((key, laid));
                laid
            }
        };
        // (One at a time: an outline that's since changed is looked at
        // when the one before is done.)
        if known == Some(Laid::Line) && !held && cache.finding.is_none() {
            let looks: Vec<_> = fills.iter().map(|&j| self.ed.doc.follows_shape(j)).collect();
            let (tell, found) = std::sync::mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let mut each = looks.into_iter().map(|follows| follows());
                let first = each.next();
                let alike = first.filter(|&f| each.all(|one| one == f));
                let _ = tell.send(alike.map(|f| if f { Laid::Follow } else { Laid::Custom }));
                ctx.request_repaint();
            });
            cache.finding = Some((key, found));
        }
        known
    }
}

/// Presets are combinations of the editable values. They never
/// change row direction, spacing, thread color, fade or a drawn pattern.
fn texture_rows(
    fm: &mut Form,
    pr: &mut Params,
    mixed: &Mixed,
    preset: &mut Option<zigzag::stitch::fill::Texture>,
    details_id: egui::Id,
) {
    use zigzag::stitch::fill::Texture;
    let t = pr.fill_texture();
    let many = [Setting::Stagger, Setting::Randomness, Setting::Feather,
        Setting::FeatherSide, Setting::FeatherPosition]
        .into_iter().any(|s| mixed.has(s));
    if !fm.rare(many || t != Texture::STANDARD) {
        return;
    }
    let expanded = fm.row(tr("Fill Style"), |ui, lid| {
        let choices = [
            (Texture::STANDARD, tr("Tatami")),
            (Texture::NATURAL, tr("Natural")),
            (Texture::FUR, tr("Fur")),
            (Texture::THREAD_PAINTING, tr("Thread Painting")),
        ];
        let label = if many {
            theme::MIXED
        } else {
            choices.iter().find(|(v, _)| *v == t).map_or(tr("Custom"), |x| x.1)
        };
        // Keep the disclosure independent of the values. Tuning a slider
        // can change the preset name without closing the controls.
        let mut open = ui.data(|d| d.get_temp::<bool>(details_id).unwrap_or(false));
        let menu = egui::ComboBox::from_id_salt("fill-style");
        let menu = if many || theme::length_slider_width(ui) < 100.0 {
            menu.selected_text(label)
        } else {
            menu.selected_text((fill_style_icon(t), label))
        };
        stitch_menu(ui, lid, menu, label, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (v, name) in choices {
                let icon = crate::flyout::RowIcon::FillStyle(v);
                if crate::flyout::menu_row(ui, icon, name, "", !many && t == v, true).clicked() {
                    if many || t != v {
                        *preset = Some(v);
                        open = false;
                    }
                    ui.close();
                }
            }
        });
        let tip = if open { tr("Hide fill settings") } else { tr("Show fill settings") };
        theme::disclosure_button(ui, tip, tip, &mut open, false);
        ui.data_mut(|d| d.insert_temp(details_id, open));
        open
    });
    if expanded {
        fm.details(details_id, |fm| fill_style_controls(fm, pr, mixed));
    }
}

fn fill_style_controls(fm: &mut Form, pr: &mut Params, mixed: &Mixed) {
    use zigzag::stitch::fill::{FeatherPosition, FeatherSide, Texture};
    let t = pr.fill_texture();
    let stagger = tr("Stagger");
    let repeat_tip = tr("Rows before the needle positions repeat");
    let randomness = tr("Randomness");
    fm.fit_narrow_label(randomness);
    let mut value = pr.stagger.map(f64::from);
    set_row(fm, mixed, Setting::Stagger, stagger, &mut value, 4.0,
        1.0..=Texture::MAX_STAGGER as f64, "", 1.0, repeat_tip);
    pr.stagger = value.map(|v| v.round() as u32);
    set_row(fm, mixed, Setting::Randomness, randomness, &mut pr.randomness, 0.0,
        0.0..=100.0, "%", 1.0, tr("Vary stitch lengths within each row"));
    set_row(fm, mixed, Setting::Feather, tr("Feather"), &mut pr.feather, 0.0,
        0.0..=Texture::MAX_DEPTH, " mm", 0.1,
        tr("Vary how far the row ends reach inside or outside the shape"));
    if t.feather_mm > 0.0 || mixed.has(Setting::Feather) || mixed.has(Setting::FeatherSide)
        || mixed.has(Setting::FeatherPosition)
    {
        fm.row(tr("Edges"), |ui, lid| {
            let many = mixed.has(Setting::FeatherSide);
            let choices = [
                (FeatherSide::Start, trc("marker", "Start")),
                (FeatherSide::End, tr("End")),
                (FeatherSide::Both, tr("Both")),
            ];
            let label = if many { theme::MIXED } else { choices.iter().find(|x| x.0 == t.side).unwrap().1 };
            let menu = egui::ComboBox::from_id_salt("feather-side").selected_text(label);
            let tip = tr("Start and end follow the fill direction");
            stitch_menu(ui, lid, menu, tip, |ui| {
                for (side, name) in choices {
                    if ui.selectable_label(!many && side == t.side, name).clicked() {
                        pr.feather_side = Some(side);
                        mixed.set(Setting::FeatherSide, true);
                    }
                }
            });
        });
        fm.row(tr("Position"), |ui, _| {
            let mut position = t.position;
            if mixed_choice(mixed, Setting::FeatherPosition, |many| {
                theme::segmented_of(
                    ui,
                    "feather-position",
                    &mut position,
                    &[(FeatherPosition::Inside, tr("Inside")), (FeatherPosition::Outside, tr("Outside"))],
                    many,
                )
            }) {
                pr.feather_position = Some(position);
            }
        });
    }
}

fn motif_warning(fm: &mut Form, warnings: &[(WarningAt, String)], at: WarningAt) {
    for (where_, message) in warnings {
        if *where_ == at {
            fm.wide(|ui| {
                let warn = pal_ui(ui).warning;
                if at == WarningAt::Size {
                    theme::callout(ui, warn, Icon::Warning, &tr!("Increase Size or Repeat spacing to at least {size} in both directions.", size = crate::units::fmt_mm(1.5)));
                } else {
                    theme::callout_brief(ui, at, warn, Icon::Warning, &zigzag::checks::display_message(message));
                }
            });
        }
    }
}

/// Size, spacing and layout are shared by both Pattern Fill modes.
fn motif_rows(fm: &mut Form, pr: &mut Params, mixed: &Mixed, warnings: &[(WarningAt, String)]) {
    if mixed.has(Setting::Motif) || design::shape_motif(pr).is_none() {
        return;
    }
    // Size: the motif's longer side, scaled with its tile.
    let lines = pr.motif.clone().unwrap_or_default();
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for &(x, y) in lines.iter().flatten() {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    let width = (hi.0 - lo.0).max(hi.1 - lo.1);
    let mut size = Some(width);
    // (No default to mark or catch at: it's whatever size it is.)
    let r = value_row(
        fm,
        tr("Size"),
        &mut size,
        f64::NAN,
        1.0..=30.0,
        " mm",
        0.1,
        tr("How big the motif is (its longer side)"),
    );
    if r.changed()
        && let Some(v) = size
        && width > 1e-6
        && (v - width).abs() > 1e-6
    {
        let k = v.max(0.5) / width;
        let round = |v: f64| (v * 100.0).round() / 100.0;
        pr.motif = Some(
            lines
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|&(x, y)| (round((x - lo.0) * k), round((y - lo.1) * k)))
                        .collect()
                })
                .collect(),
        );
        pr.tile = pr.tile.map(|(w, h)| (round(w * k), round(h * k)));
    }
    if pr.tile.is_none() {
        motif_warning(fm, warnings, WarningAt::Size);
    }
    // (`Layout::label` is the library's: translated here.)
    fm.row(tr("Layout"), |ui, lid| {
        let now = pr.layout.unwrap_or_default();
        let many = mixed.has(Setting::Layout);
        let shown = if many { theme::MIXED } else { tr(now.label()) };
        let menu = egui::ComboBox::from_id_salt("motif-layout").selected_text(shown);
        stitch_menu(ui, lid, menu, shown, |ui| {
            for l in zigzag::stitch::motif::Layout::ALL {
                if ui.selectable_label(!many && l == now, tr(l.label())).clicked() {
                    mixed.set(Setting::Layout, true);
                    pr.layout = (l != Default::default()).then_some(l);
                }
            }
        });
    });
}

/// Whether a Texture has needle points off its pattern.
fn only_pattern_row(fm: &mut Form, pr: &mut Params, mixed: &Mixed) {
    // (One that fades has no pattern to keep to.)
    if mixed.has(Setting::Motif) || pr.motif.is_none() || pr.fill_fade() != 0.0 {
        return;
    }
    fm.row(tr("Pattern only"), |ui, lid| {
        let mut on = pr.only_pattern == Some(true);
        if theme::check_of(ui, &mut on, "", mixed.has(Setting::OnlyPattern))
            .labelled_by(lid)
            .on_hover_text(tr(
                "Needle points only on the pattern, and where a stitch would be longer than Length",
            ))
            .changed()
        {
            mixed.set(Setting::OnlyPattern, true);
            pr.only_pattern = Some(on);
        }
    });
}

fn repeat_spacing(fm: &mut Form, pr: &mut Params, mixed: &Mixed, warnings: &[(WarningAt, String)]) {
    if mixed.has(Setting::Motif) {
        return;
    }
    let Some(m) = design::shape_motif(pr) else { return };
    fm.row(tr("Repeat spacing"), |ui, lid| {
        let (mut w, mut h) = pr.tile.unwrap_or((m.w / 10.0, m.h / 10.0));
        let many_w = mixed.tile_w_mixed();
        let many_h = mixed.tile_h_mixed();
        let many = mixed.has(Setting::Tile);
        let side = |ui: &mut egui::Ui, v: &mut f64, is_mixed: bool| {
            theme::length_of(ui, v, is_mixed, 1.0..=50.0, 0.1)
        };
        let (a, a_set) = side(ui, &mut w, many_w);
        a.labelled_by(lid)
            .on_hover_text(tr("How far apart the copies are, across"));
        ui.label("×");
        let (b, b_set) = side(ui, &mut h, many_h);
        b.on_hover_text(tr("How far apart the rows of copies are"));
        if a_set {
            mixed.set_tile_axis(0);
            pr.tile = Some((w, h));
        }
        if b_set {
            mixed.set_tile_axis(1);
            pr.tile = Some((w, h));
        }
        if (many || pr.tile.is_some())
            && theme::icon_button(ui, Icon::FitRepeat, tr("Fit spacing to motif"), false, 22.).clicked()
        {
            mixed.set(Setting::Tile, true);
            // A flat line has no natural repeat on one axis. Keep the
            // previous distance on that axis so the tile stays usable.
            let (_, (x, y)) = zigzag::document::patterns::bounds(pr.motif.as_ref().unwrap());
            pr.tile = if x > 0.1 && y > 0.1 {
                None
            } else {
                Some((if x > 0.1 { x } else { w }, if y > 0.1 { y } else { h }))
            };
        }
    });
    if pr.tile.is_some() {
        motif_warning(fm, warnings, WarningAt::Size);
    }
    motif_warning(fm, warnings, WarningAt::Tile);
}

#[cfg(test)]
mod tests;
