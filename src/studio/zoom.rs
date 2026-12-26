//! Zoom that counts from the design's real size: 100% (View › Actual
//! Size) shows a millimetre of the design as a millimetre of the screen,
//! as Wilcom's and Hatch's Zoom 1:1 and Illustrator's (and VectorCraft's)
//! Actual Size with Display Print Size on do.
//!
//! The screen's size is what the system says of the display the window
//! is on (VectorCraft's `screen_density.rs` does the same):
//!
//! - macOS: `CGDisplayScreenSize` against the display's size in points.
//! - Windows: the monitor's raw density (`GetDpiForMonitor`).
//! - Elsewhere, or a display that says nothing believable: 96 of the
//!   system's points to an inch, as Windows counts at 100%.
//!
//! The keys 1, 2 and 3 are zooms to come back to while digitizing: 1 is
//! the real size, 2 and 3 the two zooms set in Settings › General (300%
//! and 600% to start with). A key takes the view there, about the
//! pointer; the same key again goes back to where the view was.

use crate::app::Studio;
use crate::canvas::View;
use eframe::egui::{self, Pos2};
use zigzag::i18n::tr;

/// An inch, in millimetres.
const MM_PER_INCH: f32 = 25.4;

/// What's assumed of a display that doesn't say how large it is: the
/// system's points to a millimetre (96 an inch).
const FALLBACK_POINTS_PER_MM: f32 = 96.0 / MM_PER_INCH;

/// How often the display is looked at again, in seconds (the window may
/// have moved to another one).
const LOOK_EVERY: f64 = 1.0;

/// The zooms the status bar offers, in percent.
pub const STOPS: [f32; 9] = [25.0, 50.0, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0, 800.0];

/// The zooms the keys 2 and 3 start with, in percent.
pub const FIRST_KEYS: [u32; 2] = [300, 600];

/// The zooms a key may be set to, in percent.
pub const KEY_RANGE: std::ops::RangeInclusive<u32> = 25..=2000;

/// Sensible bounds for manual monitor calibration, in pixels per inch.
pub const PPI_RANGE: std::ops::RangeInclusive<f32> = 30.0..=1000.0;

#[derive(Default)]
pub struct Zoom {
    /// The display's device pixels to a millimetre, as last measured:
    /// `None` when it doesn't say (the fallback is used).
    device_per_mm: Option<f32>,
    /// Manual calibration for the current monitor, in device pixels per inch.
    calibrated_ppi: Option<f32>,
    /// Identifier of the monitor the window is currently on.
    monitor_id: String,
    /// The system's device pixels to a point there.
    native: f32,
    /// The window's pixels to a point (with the interface size).
    ppp: f32,
    /// When the display was last looked at.
    looked: Option<f64>,
    /// True when running on a native Wayland surface (monitor tracking comes
    /// from `wl_surface` enter/leave rather than global window coordinates).
    wayland_session: bool,
    /// When the Wayland surface's `wl_output` was last sampled.
    wayland_looked: Option<f64>,
    /// Where the pointer is, as of this frame: what a zoom key zooms
    /// about.
    pointer: Option<Pos2>,
    /// Where the view was before a zoom key took it elsewhere, and the
    /// zoom that key went to: the same key again goes back.
    back: Option<(View, f32)>,
    /// The zoom being typed in the status bar, while it's being typed.
    pub(crate) typed: Option<String>,
}

impl Zoom {
    /// The effective device pixels to a millimetre on the current monitor,
    /// preferring manual calibration when set.
    fn effective_device_per_mm(&self) -> f32 {
        let native = if self.native > 0.0 { self.native } else { 1.0 };
        if let Some(ppi) = self.calibrated_ppi.filter(|p| p.is_finite() && *p > 0.0) {
            return ppi / MM_PER_INCH;
        }
        self.device_per_mm
            .unwrap_or(FALLBACK_POINTS_PER_MM * native)
    }

    /// The automatic (uncalibrated) device pixels to a millimetre.
    fn automatic_device_per_mm(&self) -> f32 {
        let native = if self.native > 0.0 { self.native } else { 1.0 };
        self.device_per_mm
            .unwrap_or(FALLBACK_POINTS_PER_MM * native)
    }

    /// The window's points to a millimetre of the screen.
    fn points_per_mm(&self) -> f32 {
        let ppp = if self.ppp > 0.0 { self.ppp } else { 1.0 };
        self.effective_device_per_mm() / ppp
    }
}

impl Studio {
    /// Sample the native window handle when running under eframe. On Wayland,
    /// global window coordinates do not exist (`outer_rect` is `None`), so we
    /// read the `wl_output` currently entered by the window's `wl_surface`
    /// directly from winit's Wayland state.
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub(crate) fn note_window_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        #[cfg(target_os = "linux")]
        {
            if cfg!(test) {
                return;
            }
            use raw_window_handle::{
                HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
            };
            let (Ok(dh), Ok(wh)) = (frame.display_handle(), frame.window_handle()) else {
                return;
            };
            let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) =
                (dh.as_raw(), wh.as_raw())
            else {
                return;
            };
            self.zoom.wayland_session = true;
            let now = ctx.input(|i| i.time);
            // Poll quickly (every 0.25s, or every frame until the compositor
            // sends the initial `wl_surface.enter`) — purely in-memory.
            if self.zoom.wayland_looked.is_some_and(|t| now - t < 0.25) {
                return;
            }
            let native = ctx
                .input(|i| i.viewport().native_pixels_per_point)
                .unwrap_or(1.0);
            self.zoom.native = native;
            if let Some((name, px_per_mm)) =
                linux::query_wayland(d.display.as_ptr(), w.surface.as_ptr(), native)
            {
                self.zoom.wayland_looked = Some(now);
                let next_id = format!("linux:{name}");
                let changed =
                    self.zoom.monitor_id != next_id || self.zoom.device_per_mm != px_per_mm;
                self.zoom.monitor_id = next_id;
                self.zoom.device_per_mm = px_per_mm;
                self.zoom.calibrated_ppi = self.prefs.display_ppi.get(self.monitor_key()).copied();
                if changed {
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Look at the display the window is on (once a second): how large
    /// it is, so 100% can be the design's real size.
    pub(crate) fn measure_screen(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.zoom.ppp = ctx.pixels_per_point();
        self.zoom.pointer = ctx.pointer_hover_pos();
        // (A test is on no display: the one the tests run beside isn't
        // theirs to measure.)
        if cfg!(test) {
            self.zoom.calibrated_ppi = self.prefs.display_ppi.get(self.monitor_key()).copied();
            return;
        }
        if !self.zoom.wayland_session && self.zoom.looked.is_none_or(|t| now - t >= LOOK_EVERY) {
            self.zoom.looked = Some(now);
            let (native, outer, mon_size) = ctx.input(|i| {
                (
                    i.viewport().native_pixels_per_point,
                    i.viewport().outer_rect,
                    i.viewport().monitor_size,
                )
            });
            let native = native.unwrap_or(1.0);
            self.zoom.native = native;
            // (The window's middle in the system's points: egui's are scaled
            // by the interface size.)
            let at = outer.map(|r| r.center().to_vec2() * ctx.zoom_factor());
            let at_pt = at.map(|v| (v.x as f64, v.y as f64));
            let mon_pt = mon_size.map(|s| (s.x, s.y));
            let (id, px_per_mm) = query_display(at_pt, native, mon_pt);
            self.zoom.monitor_id = id;
            self.zoom.device_per_mm = px_per_mm;
        }
        self.zoom.calibrated_ppi = self.prefs.display_ppi.get(self.monitor_key()).copied();
    }

    /// Identifier of the monitor the window is currently on.
    pub(crate) fn monitor_key(&self) -> &str {
        if self.zoom.monitor_id.is_empty() {
            "default"
        } else {
            &self.zoom.monitor_id
        }
    }

    /// Short human-readable monitor name (e.g. `"HDMI-A-0"`, `"eDP"`), when known.
    pub(crate) fn monitor_display_name(&self) -> Option<&str> {
        let key = self.monitor_key();
        if key == "default" {
            return None;
        }
        let stripped = key
            .strip_prefix("linux:")
            .or_else(|| key.strip_prefix("mac:"))
            .or_else(|| key.strip_prefix(r"win:\\.\"))
            .or_else(|| key.strip_prefix("win:"))
            .unwrap_or(key);
        (!stripped.is_empty()).then_some(stripped)
    }

    /// Whether the display said how large it is or was calibrated manually
    /// (100% is a guess when neither holds).
    pub(crate) fn screen_measured(&self) -> bool {
        self.zoom.calibrated_ppi.is_some() || self.zoom.device_per_mm.is_some()
    }

    /// Whether the current monitor has a manual calibration.
    pub(crate) fn screen_calibrated(&self) -> bool {
        self.zoom.calibrated_ppi.is_some()
    }

    /// Refresh cached calibration after `prefs.display_ppi` changes.
    pub(crate) fn sync_display_calibration(&mut self) {
        self.zoom.calibrated_ppi = self.prefs.display_ppi.get(self.monitor_key()).copied();
    }

    /// Automatic (uncalibrated) physical pixels per inch on the current monitor.
    pub(crate) fn automatic_ppi(&self) -> f32 {
        self.zoom.automatic_device_per_mm() * MM_PER_INCH
    }

    /// The view's zoom in percent: 100 is the design's real size.
    pub(crate) fn zoom_percent(&self) -> f32 {
        self.ws.view.scale / self.zoom.points_per_mm() * 100.0
    }

    /// Zoom to `percent` of the real size, keeping the design point under
    /// `anchor` (the canvas's middle when it's `None`) where it is.
    pub(crate) fn zoom_to_percent(&mut self, percent: f32, anchor: Option<Pos2>) {
        let rect = self.ws.canvas_rect;
        if rect.width() <= 0.0 || !percent.is_finite() || percent <= 0.0 {
            return;
        }
        let want = self.zoom.points_per_mm() * percent / 100.0;
        let at = anchor.filter(|p| rect.contains(*p)).unwrap_or(rect.center());
        self.ws.view.zoom_at(rect, at, want / self.ws.view.scale);
    }

    /// A zoom key (1, 2, 3, or View › Actual Size): to `percent`, about
    /// the pointer; pressed at that zoom, back to where the view was.
    pub(crate) fn zoom_key(&mut self, percent: f32) {
        if let Some((view, went)) = self.zoom.back
            && (went - percent).abs() < 0.01
            && (self.zoom_percent() - percent).abs() < 0.5
        {
            self.ws.view = view;
            self.zoom.back = None;
            return;
        }
        // (Coming back from another key's zoom goes back to the view
        // before either.)
        let from = match self.zoom.back {
            Some((view, went)) if (self.zoom_percent() - went).abs() < 0.5 => view,
            _ => self.ws.view,
        };
        self.zoom_to_percent(percent, self.zoom.pointer);
        self.zoom.back = Some((from, percent));
    }

    /// The zoom of key `n` (1, 2 or 3), in percent.
    pub(crate) fn zoom_key_percent(&self, n: usize) -> f32 {
        match n {
            2 | 3 => self.prefs.zoom_keys[n - 2] as f32,
            _ => 100.0,
        }
    }

    /// A view another tab had: no zoom key's way back applies to it.
    pub(crate) fn forget_zoom_back(&mut self) {
        self.zoom.back = None;
    }

    /// The status bar's zoom: what it is, typed over to set it, and a
    /// menu of the usual ones.
    pub(crate) fn zoom_control(&mut self, ui: &mut egui::Ui) {
        let now = self.zoom_percent();
        let mut open = false;
        let mut chosen: Option<f32> = None;
        let mut fit = false;
        let mut calibrate = false;
        let shown = fmt_percent(now);
        let about = if self.screen_calibrated() {
            tr("Zoom: 100% is your design's real size on this screen (calibrated)")
        } else if self.screen_measured() {
            tr("Zoom: 100% is your design's real size on this screen")
        } else {
            tr("Zoom: this display doesn't say how large it is, so 100% is about the real size")
        };
        let r = egui::ComboBox::from_id_salt("zoom")
            .selected_text(egui::RichText::new(&shown).size(11.0))
            .width(48.0)
            .height(420.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                use crate::flyout::{RowIcon, menu_row, menu_separator};
                open = true;
                ui.set_min_width(200.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // Typed: a number, with or without its %.
                let text = self.zoom.typed.get_or_insert_with(|| format!("{:.0}", now.round()));
                let r = ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width(184.0)
                        .hint_text(tr("Zoom %")),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(v) = parse_percent(text) {
                        chosen = Some(v);
                    }
                    ui.close();
                }
                menu_separator(ui);
                for stop in STOPS.iter().rev() {
                    let key = (1..=3)
                        .find(|&n| (self.zoom_key_percent(n) - stop).abs() < 0.01)
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    let at = (now - stop).abs() < 0.5;
                    if menu_row(ui, RowIcon::None, &fmt_percent(*stop), &key, at, true).clicked() {
                        chosen = Some(*stop);
                        ui.close();
                    }
                }
                // A key's zoom that isn't one of the stops.
                for n in 2..=3 {
                    let k = self.zoom_key_percent(n);
                    if !STOPS.iter().any(|s| (s - k).abs() < 0.01)
                        && menu_row(ui, RowIcon::None, &fmt_percent(k), &n.to_string(), (now - k).abs() < 0.5, true)
                            .clicked()
                    {
                        chosen = Some(k);
                        ui.close();
                    }
                }
                menu_separator(ui);
                let fit_key = self
                    .shortcut_for_action(crate::commands::Action::ZoomFit, Some(crate::commands::Sc {
                        key: egui::Key::Num0, cmd: true, shift: false, alt: false,
                    }))
                    .map(|sc| ui.ctx().format_shortcut(&sc.egui()))
                    .unwrap_or_default();
                if menu_row(ui, RowIcon::None, tr("Zoom to Fit"), &fit_key, false, true).clicked() {
                    fit = true;
                    ui.close();
                }
                menu_separator(ui);
                if menu_row(ui, RowIcon::None, tr("Calibrate Screen…"), "", false, true).clicked() {
                    calibrate = true;
                    ui.close();
                }
            })
            .response
            .on_hover_text(about);
        // (Named for what it is, not for the zoom it shows.)
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Zoom level")));
        // (Closed: what's typed starts from the zoom next time.)
        if !open || chosen.is_some() || fit || calibrate {
            self.zoom.typed = None;
        }
        if let Some(v) = chosen {
            self.zoom_to_percent(v, None);
        } else if fit {
            self.request_fit();
        } else if calibrate {
            self.open_settings(crate::settings::Section::General);
            self.settings_ui.to_screen_size = true;
        }
    }
}


/// A zoom as the status bar shows it: whole percent, or one decimal
/// under 10%.
pub fn fmt_percent(v: f32) -> String {
    if v < 9.95 {
        format!("{v:.1}%")
    } else {
        format!("{:.0}%", v.round())
    }
}

/// A typed zoom: "300", "300%", " 2.5 % " (commas as decimal points too).
pub fn parse_percent(s: &str) -> Option<f32> {
    let t = s.trim().trim_end_matches('%').trim().replace(',', ".");
    t.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// The display the window's middle is on (`at`, in the system's points),
/// in device pixels to a millimetre: `None` when it can't be told.
/// Query both a stable identifier and the automatic physical density (device
/// pixels per millimetre, when the display reports believable physical
/// dimensions) for the monitor containing `at` (in system points).
#[cfg_attr(target_os = "macos", allow(unused_variables))]
fn query_display(
    at: Option<(f64, f64)>,
    native: f32,
    mon_size: Option<(f32, f32)>,
) -> (String, Option<f32>) {
    #[cfg(target_os = "macos")]
    {
        let id = format!("mac:{}", mac::display_id(at));
        let px_per_mm = mac::points_per_mm(at).map(|p| p * native);
        (id, px_per_mm)
    }
    #[cfg(target_os = "windows")]
    {
        let at_px = at.map(|(x, y)| (x * native as f64, y * native as f64));
        let id = win::display_id(at_px)
            .map(|d| format!("win:{d}"))
            .unwrap_or_else(|| fallback_display_id(native, mon_size));
        let px_per_mm = win::pixels_per_mm(at_px);
        (id, px_per_mm)
    }
    #[cfg(target_os = "linux")]
    {
        if let Some((name, px_per_mm)) = linux::query(at, native, mon_size) {
            return (format!("linux:{name}"), px_per_mm);
        }
        (fallback_display_id(native, mon_size), None)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = at;
        (fallback_display_id(native, mon_size), None)
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn fallback_display_id(native: f32, mon_size: Option<(f32, f32)>) -> String {
    match mon_size {
        Some((w, h)) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
            let scale = if native.is_finite() && native > 0.0 {
                (native * 100.0).round() as u32
            } else {
                100
            };
            format!("{}x{}@{}x", (w * native).round() as u32, (h * native).round() as u32, scale)
        }
        _ => "default".to_string(),
    }
}

/// Whether a display's two densities (to a millimetre) are believable:
/// square pixels, and within what screens are made at.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows", target_os = "linux")), allow(dead_code))]
fn believable(x: f64, y: f64, low: f64, high: f64) -> Option<f64> {
    let (a, b) = (x.max(y), x.min(y));
    (x.is_finite() && y.is_finite() && b > low && a < high && (a - b) / a < 0.1).then_some((x + y) / 2.0)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::c_void;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct DrmEdid {
        pub connector: String,
        pub cm_w_mm: f64,
        pub cm_h_mm: f64,
        pub exact_w_mm: f64,
        pub exact_h_mm: f64,
    }

    pub(super) fn parse_edid_dimensions(connector: &str, edid: &[u8]) -> Option<DrmEdid> {
        if edid.len() < 128 || edid[0..8] != [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00] {
            return None;
        }
        let cm_w_mm = edid[21] as f64 * 10.0;
        let cm_h_mm = edid[22] as f64 * 10.0;
        // First Detailed Timing Descriptor (bytes 54..72) carries 1-mm dimensions
        // whereas Wayland compositors often expose bytes 21..22 rounded to whole cm.
        let dtd = &edid[54..72];
        if dtd[0] == 0 && dtd[1] == 0 {
            return None;
        }
        let exact_w_mm = (dtd[12] as u16 | (((dtd[14] as u16) & 0xF0) << 4)) as f64;
        let exact_h_mm = (dtd[13] as u16 | (((dtd[14] as u16) & 0x0F) << 8)) as f64;
        if exact_w_mm <= 0.0 || exact_h_mm <= 0.0 {
            return None;
        }
        if cm_w_mm > 0.0
            && cm_h_mm > 0.0
            && ((exact_w_mm - cm_w_mm).abs() > 15.0 || (exact_h_mm - cm_h_mm).abs() > 15.0)
        {
            return None;
        }
        Some(DrmEdid {
            connector: connector.to_string(),
            cm_w_mm,
            cm_h_mm,
            exact_w_mm,
            exact_h_mm,
        })
    }

    fn norm_connector(s: &str) -> String {
        s.to_ascii_lowercase()
            .replace("-a-", "-")
            .replace("-b-", "-")
    }

    fn connector_family(s: &str) -> &str {
        let lower = s.split('-').next().unwrap_or(s);
        lower
    }

    pub(super) fn refine_mm_with_edids(
        edids: &[DrmEdid],
        name: &str,
        w_mm: f64,
        h_mm: f64,
    ) -> (f64, f64) {
        if w_mm <= 0.0 || h_mm <= 0.0 || edids.is_empty() {
            return (w_mm, h_mm);
        }
        let wanted = norm_connector(name);
        let found = edids
            .iter()
            .find(|e| norm_connector(&e.connector) == wanted)
            .or_else(|| {
                let fam = connector_family(&wanted);
                edids.iter().find(|e| {
                    connector_family(&norm_connector(&e.connector)) == fam
                        && (e.cm_w_mm - w_mm).abs() <= 12.0
                        && (e.cm_h_mm - h_mm).abs() <= 12.0
                })
            });
        match found {
            Some(e)
                if (e.cm_w_mm - w_mm).abs() <= 15.0 && (e.cm_h_mm - h_mm).abs() <= 15.0 =>
            {
                (e.exact_w_mm, e.exact_h_mm)
            }
            _ => (w_mm, h_mm),
        }
    }

    fn cached_edids() -> Vec<DrmEdid> {
        static CACHE: OnceLock<Mutex<Option<(Instant, Vec<DrmEdid>)>>> = OnceLock::new();
        let lock = CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = lock.lock()
            && let Some((when, ref list)) = *guard
            && when.elapsed() < Duration::from_secs(10)
        {
            return list.clone();
        }
        let mut list = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let fname = entry.file_name();
                let Some(fname) = fname.to_str() else {
                    continue;
                };
                let Some((_, connector)) = fname.split_once('-') else {
                    continue;
                };
                let dir = entry.path();
                let Ok(status) = std::fs::read_to_string(dir.join("status")) else {
                    continue;
                };
                if status.trim() != "connected" {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(dir.join("edid"))
                    && let Some(parsed) = parse_edid_dimensions(connector, &bytes)
                {
                    list.push(parsed);
                }
            }
        }
        if let Ok(mut guard) = lock.lock() {
            *guard = Some((Instant::now(), list.clone()));
        }
        list
    }

    /// Native Wayland query: reads the `WlOutput` currently entered by `surface_ptr`
    /// from winit's `SurfaceData` / `OutputData` without spawning any subprocess.
    pub(super) fn query_wayland(
        display_ptr: *mut c_void,
        surface_ptr: *mut c_void,
        native: f32,
    ) -> Option<(String, Option<f32>)> {
        use sctk::compositor::SurfaceData;
        use sctk::output::OutputData;
        use wayland_backend::client::{Backend, ObjectId};
        use wayland_client::protocol::wl_output::Transform;
        use wayland_client::protocol::wl_surface::WlSurface;
        use wayland_client::{Connection, Proxy};

        if display_ptr.is_null() || surface_ptr.is_null() {
            return None;
        }
        // SAFETY: `display_ptr` and `surface_ptr` come from `eframe::Frame`'s live
        // Wayland handles during `App::logic`; `Connection` is dropped before returning.
        let backend = unsafe { Backend::from_foreign_display(display_ptr.cast()) };
        let conn = Connection::from_backend(backend);
        let surface_id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), surface_ptr.cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, surface_id).ok()?;
        let surface_data = surface.data::<SurfaceData>()?;
        let output = surface_data.outputs().last()?;
        let output_data = output.data::<OutputData>()?;
        let edids = cached_edids();

        Some(output_data.with_output_info(|info| {
            let name = info
                .name
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| (!info.model.is_empty()).then(|| info.model.clone()))
                .unwrap_or_else(|| format!("wl-{}", info.id));
            let rotated = matches!(
                info.transform,
                Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
            );
            let (raw_w, raw_h) = (info.physical_size.0 as f64, info.physical_size.1 as f64);
            let (edid_w, edid_h) = refine_mm_with_edids(&edids, &name, raw_w, raw_h);
            let (mw, mh) = if rotated {
                (edid_h, edid_w)
            } else {
                (edid_w, edid_h)
            };
            let px_per_mm = if mw > 0.0 && mh > 0.0 {
                if let Some((lw, lh)) = info.logical_size.filter(|&(w, h)| w > 0 && h > 0) {
                    let scale = if native.is_finite() && native > 0.0 {
                        native as f64
                    } else {
                        1.0
                    };
                    super::believable(
                        (lw as f64 * scale) / mw,
                        (lh as f64 * scale) / mh,
                        40.0 / 25.4,
                        1000.0 / 25.4,
                    )
                    .map(|v| v as f32)
                } else if let Some(mode) = info
                    .modes
                    .iter()
                    .find(|m| m.current)
                    .or_else(|| info.modes.iter().find(|m| m.preferred))
                {
                    let (pw, ph) = if rotated {
                        (mode.dimensions.1, mode.dimensions.0)
                    } else {
                        (mode.dimensions.0, mode.dimensions.1)
                    };
                    super::believable(
                        pw as f64 / mw,
                        ph as f64 / mh,
                        40.0 / 25.4,
                        1000.0 / 25.4,
                    )
                    .map(|v| v as f32)
                } else {
                    None
                }
            } else {
                None
            };
            (name, px_per_mm)
        }))
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct Output {
        pub name: String,
        pub primary: bool,
        pub x: i32,
        pub y: i32,
        pub w_px: u32,
        pub h_px: u32,
        pub px_per_mm: Option<f32>,
    }

    #[cfg(test)]
    pub(super) fn parse_xrandr(text: &str) -> Vec<Output> {
        parse_xrandr_with_edids(text, &[])
    }

    pub(super) fn parse_xrandr_with_edids(text: &str, edids: &[DrmEdid]) -> Vec<Output> {
        let mut out = Vec::new();
        for line in text.lines() {
            let Some((before_paren, after_paren)) = line.split_once('(') else {
                continue;
            };
            let tokens: Vec<&str> = before_paren.split_whitespace().collect();
            if tokens.len() < 3 || tokens[1] != "connected" {
                continue;
            }
            let name = tokens[0].to_string();
            let primary = tokens.get(2) == Some(&"primary");
            let geom_idx = if primary { 3 } else { 2 };
            let Some(&geom) = tokens.get(geom_idx) else {
                continue;
            };
            let Some((wh, xy)) = geom.split_once('+') else {
                continue;
            };
            let Some((w_str, h_str)) = wh.split_once('x') else {
                continue;
            };
            let Some((x_str, y_str)) = xy.split_once('+') else {
                continue;
            };
            let (Ok(w_px), Ok(h_px), Ok(x), Ok(y)) = (
                w_str.parse::<u32>(),
                h_str.parse::<u32>(),
                x_str.parse::<i32>(),
                y_str.parse::<i32>(),
            ) else {
                continue;
            };
            if w_px == 0 || h_px == 0 {
                continue;
            }
            let rotated = tokens[geom_idx + 1..]
                .iter()
                .any(|&t| t == "left" || t == "right");
            let px_per_mm = after_paren
                .split_once(')')
                .and_then(|(_, tail)| parse_mm_pair(tail))
                .and_then(|(w_mm, h_mm)| {
                    let (edid_w, edid_h) = refine_mm_with_edids(edids, &name, w_mm, h_mm);
                    let (mw, mh) = if rotated {
                        (edid_h, edid_w)
                    } else {
                        (edid_w, edid_h)
                    };
                    if mw <= 0.0 || mh <= 0.0 {
                        return None;
                    }
                    super::believable(
                        w_px as f64 / mw,
                        h_px as f64 / mh,
                        40.0 / 25.4,
                        1000.0 / 25.4,
                    )
                    .map(|v| v as f32)
                });
            out.push(Output {
                name,
                primary,
                x,
                y,
                w_px,
                h_px,
                px_per_mm,
            });
        }
        out
    }

    fn parse_mm_pair(tail: &str) -> Option<(f64, f64)> {
        let parts: Vec<&str> = tail.split_whitespace().collect();
        for win in parts.windows(3) {
            if win[1] == "x"
                && let (Some(w), Some(h)) = (win[0].strip_suffix("mm"), win[2].strip_suffix("mm"))
                && let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>())
            {
                return Some((w, h));
            }
        }
        None
    }

    fn cached_outputs() -> Vec<Output> {
        static CACHE: OnceLock<Mutex<Option<(Instant, Vec<Output>)>>> = OnceLock::new();
        let lock = CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = lock.lock()
            && let Some((when, ref list)) = *guard
            && when.elapsed() < Duration::from_secs(5)
        {
            return list.clone();
        }
        let parsed = Command::new("xrandr")
            .arg("--current")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| parse_xrandr_with_edids(&String::from_utf8_lossy(&o.stdout), &cached_edids()))
            .unwrap_or_default();
        if let Ok(mut guard) = lock.lock() {
            *guard = Some((Instant::now(), parsed.clone()));
        }
        parsed
    }

    pub(super) fn pick<'a>(
        outputs: &'a [Output],
        at: Option<(f64, f64)>,
        native: f32,
        mon_size: Option<(f32, f32)>,
    ) -> Option<(&'a Output, Option<f32>)> {
        if outputs.is_empty() {
            return None;
        }
        let chosen = if let Some((ax, ay)) = at {
            let px = ax * native as f64;
            let py = ay * native as f64;
            outputs
                .iter()
                .find(|o| {
                    px >= o.x as f64
                        && px < (o.x + o.w_px as i32) as f64
                        && py >= o.y as f64
                        && py < (o.y + o.h_px as i32) as f64
                })
                .or_else(|| {
                    outputs.iter().min_by(|a, b| {
                        let dist = |o: &Output| {
                            let cx = px.clamp(o.x as f64, (o.x + o.w_px as i32) as f64);
                            let cy = py.clamp(o.y as f64, (o.y + o.h_px as i32) as f64);
                            (px - cx).powi(2) + (py - cy).powi(2)
                        };
                        dist(a).total_cmp(&dist(b))
                    })
                })
        } else if let Some((mw, mh)) = mon_size {
            let dev_w = mw * native;
            let dev_h = mh * native;
            outputs
                .iter()
                .filter(|o| {
                    ((o.w_px as f32 - dev_w).abs() <= 4.0 && (o.h_px as f32 - dev_h).abs() <= 4.0)
                        || ((o.w_px as f32 - mw).abs() <= 4.0 && (o.h_px as f32 - mh).abs() <= 4.0)
                })
                .max_by_key(|o| o.primary)
                .or_else(|| outputs.iter().find(|o| o.primary))
                .or_else(|| outputs.first())
        } else {
            outputs
                .iter()
                .find(|o| o.primary)
                .or_else(|| outputs.first())
        }?;

        let density = chosen.px_per_mm.map(|d| {
            // Under XWayland with HiDPI scaling, xrandr may report logical points
            // matching `mon_size` rather than `mon_size * native`.
            if let Some((mw, mh)) = mon_size
                && native > 1.05
                && (chosen.w_px as f32 - mw * native).abs() > 4.0
                && (chosen.w_px as f32 - mw).abs() <= 4.0
                && (chosen.h_px as f32 - mh).abs() <= 4.0
            {
                d * native
            } else {
                d
            }
        });
        Some((chosen, density))
    }

    pub(super) fn query(
        at: Option<(f64, f64)>,
        native: f32,
        mon_size: Option<(f32, f32)>,
    ) -> Option<(String, Option<f32>)> {
        let outputs = cached_outputs();
        let (o, density) = pick(&outputs, at, native, mon_size)?;
        Some((o.name.clone(), density))
    }
}

#[cfg(target_os = "macos")]
mod mac {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetDisplaysWithPoint(point: CGPoint, max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayScreenSize(display: u32) -> CGSize;
        fn CGDisplayBounds(display: u32) -> CGRect;
    }

    pub fn display_id(at: Option<(f64, f64)>) -> u32 {
        // SAFETY: plain CoreGraphics query with a buffer of one display.
        unsafe {
            let mut id = 0u32;
            let mut n = 0u32;
            let found = at.is_some_and(|(x, y)| {
                CGGetDisplaysWithPoint(CGPoint { x, y }, 1, &mut id, &mut n) == 0 && n > 0
            });
            if found { id } else { CGMainDisplayID() }
        }
    }

    /// The system's points to a millimetre on the display at `at` (the
    /// main one when it's `None` or off every display).
    pub fn points_per_mm(at: Option<(f64, f64)>) -> Option<f32> {
        // SAFETY: plain CoreGraphics queries with a buffer of one display.
        unsafe {
            let id = display_id(at);
            let mm = CGDisplayScreenSize(id);
            let pt = CGDisplayBounds(id).size;
            if mm.width <= 0.0 || mm.height <= 0.0 {
                return None;
            }
            // (A display between 1.5 and 20 points a millimetre: 38 to
            // 500 an inch.)
            super::believable(pt.width / mm.width, pt.height / mm.height, 1.5, 20.0).map(|v| v as f32)
        }
    }
}

#[cfg(target_os = "windows")]
mod win {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfoExW {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
        sz_device: [u16; 32],
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const MDT_RAW_DPI: i32 = 2;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(pt: Point, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfoExW) -> i32;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: isize, kind: i32, x: *mut u32, y: *mut u32) -> i32;
    }

    pub fn display_id(at: Option<(f64, f64)>) -> Option<String> {
        let (x, y) = at.unwrap_or((0.0, 0.0));
        // SAFETY: plain Win32 query; MonitorInfoExW is initialized with cb_size.
        unsafe {
            let m = MonitorFromPoint(Point { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
            if m == 0 {
                return None;
            }
            let mut info = MonitorInfoExW {
                cb_size: std::mem::size_of::<MonitorInfoExW>() as u32,
                rc_monitor: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                rc_work: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                dw_flags: 0,
                sz_device: [0; 32],
            };
            if GetMonitorInfoW(m, &mut info) == 0 {
                return None;
            }
            let len = info.sz_device.iter().position(|&c| c == 0).unwrap_or(32);
            let s = String::from_utf16_lossy(&info.sz_device[..len]);
            (!s.is_empty()).then_some(s)
        }
    }

    /// The device pixels to a millimetre of the monitor at `at` (in
    /// device pixels; the nearest one).
    pub fn pixels_per_mm(at: Option<(f64, f64)>) -> Option<f32> {
        let (x, y) = at.unwrap_or((0.0, 0.0));
        // SAFETY: plain Win32 queries; the monitor handle isn't kept.
        unsafe {
            let m = MonitorFromPoint(Point { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
            if m == 0 {
                return None;
            }
            let (mut dx, mut dy) = (0u32, 0u32);
            if GetDpiForMonitor(m, MDT_RAW_DPI, &mut dx, &mut dy) != 0 {
                return None;
            }
            // (Raw densities from 40 to 1000 an inch.)
            super::believable(dx as f64 / 25.4, dy as f64 / 25.4, 40.0 / 25.4, 1000.0 / 25.4).map(|v| v as f32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Key, Vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    fn studio() -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None));
        h.run_steps(2);
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect id="a" x="0" y="0" width="40" height="20" fill="#aa0000"/></svg>"##;
        assert!(!h.state_mut().run_tool("add_svg", &json!({ "svg": svg, "replace": true })).is_error);
        h.state_mut().request_fit();
        h.run_steps(4);
        h
    }

    #[test]
    fn a_hundred_percent_is_a_millimetre_of_the_screen_for_each_of_the_design() {
        let mut h = studio();
        h.state_mut().zoom_to_percent(100.0, None);
        h.run_steps(1);
        let s = h.state();
        // (No display in a test: 96 of the system's points to an inch.)
        assert!(!s.screen_measured());
        assert!((s.ws.view.scale - 96.0 / 25.4).abs() < 0.01, "{}", s.ws.view.scale);
        assert!((s.zoom_percent() - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_zoom_key_goes_about_the_pointer_and_the_same_key_again_goes_back() {
        let mut h = studio();
        let before = h.state().ws.view;
        let rect = h.state().ws.canvas_rect;
        let at = rect.center() + Vec2::new(120.0, -60.0);
        h.hover_at(at);
        h.run_steps(2);
        let under = before.to_design(rect, at);
        h.key_press(Key::Num3);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 600.0).abs() < 0.5, "{}", h.state().zoom_percent());
        let v = h.state().ws.view;
        assert!(v.to_design(rect, at).dist(under) < 0.01, "the point under the pointer stays");
        // 1 from there, then 1 again: back to the view before either.
        h.key_press(Key::Num1);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 100.0).abs() < 0.5);
        h.key_press(Key::Num1);
        h.run_steps(2);
        let after = h.state().ws.view;
        assert!((after.scale - before.scale).abs() < 1e-4 && after.center.dist(before.center) < 1e-6);
        // 2 is the zoom Settings gives it.
        h.state_mut().prefs.zoom_keys[0] = 250;
        h.key_press(Key::Num2);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 250.0).abs() < 0.5);
    }

    #[test]
    fn view_actual_size_goes_to_a_hundred_percent() {
        let mut h = studio();
        h.state_mut().run_action(crate::commands::Action::ActualSize);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 100.0).abs() < 0.5);
    }

    #[test]
    fn the_status_bars_zoom_menu_sets_a_zoom_and_one_can_be_typed() {
        let mut h = studio();
        h.get_by_label("Zoom level").click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "400%").click();
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 400.0).abs() < 0.5);
        h.get_by_label("Zoom level").click();
        h.run_steps(2);
        let field = h.get_by_role(egui::accesskit::Role::TextInput);
        field.focus();
        h.run_steps(1);
        for _ in 0..4 {
            h.key_press(Key::Backspace);
        }
        h.run_steps(1);
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("150");
        h.run_steps(1);
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert!((h.state().zoom_percent() - 150.0).abs() < 0.5, "{}", h.state().zoom_percent());
    }

    #[test]
    fn typed_zooms_are_read_with_or_without_their_percent_sign() {
        assert_eq!(parse_percent("300"), Some(300.0));
        assert_eq!(parse_percent(" 300 % "), Some(300.0));
        assert_eq!(parse_percent("2,5%"), Some(2.5));
        assert_eq!(parse_percent("-4"), None);
        assert_eq!(parse_percent("lots"), None);
        assert_eq!(fmt_percent(299.6), "300%");
        assert_eq!(fmt_percent(4.04), "4.0%");
    }

    #[test]
    fn a_display_measured_wrongly_isnt_believed() {
        assert!(believable(5.0, 5.1, 1.5, 20.0).is_some());
        assert!(believable(5.0, 7.0, 1.5, 20.0).is_none(), "pixels that aren't square");
        assert!(believable(0.5, 0.5, 1.5, 20.0).is_none(), "a size no display has");
    }

    #[test]
    fn manual_display_calibration_overrides_actual_size_per_monitor() {
        let mut h = studio();
        let key = h.state().monitor_key().to_string();
        h.state_mut().prefs.display_ppi.insert(key.clone(), 127.0);
        h.run_steps(1);
        assert!(h.state().screen_measured() && h.state().screen_calibrated());
        h.state_mut().zoom_to_percent(100.0, None);
        h.run_steps(1);
        assert!((h.state().ws.view.scale - 127.0 / 25.4).abs() < 0.01);
        assert!((h.state().zoom_percent() - 100.0).abs() < 0.01);

        // Restoring automatic removes the override.
        h.state_mut().prefs.display_ppi.remove(&key);
        h.run_steps(1);
        assert!(!h.state().screen_calibrated());
        h.state_mut().zoom_to_percent(100.0, None);
        h.run_steps(1);
        assert!((h.state().ws.view.scale - 96.0 / 25.4).abs() < 0.01);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_xrandr_parses_dual_monitors_and_physical_density() {
        let sample = "\
Screen 0: minimum 320 x 200, current 3840 x 1080, maximum 16384 x 16384
eDP connected primary 1920x1080+1920+0 (normal left inverted right x axis y axis) 344mm x 194mm
HDMI-A-0 connected 1920x1080+0+0 (normal left inverted right x axis y axis) 598mm x 336mm
DP-1 disconnected (normal left inverted right x axis y axis)
";
        let outs = linux::parse_xrandr(sample);
        assert_eq!(outs.len(), 2);
        let (left, d_left) = linux::pick(&outs, Some((500.0, 500.0)), 1.0, Some((1920.0, 1080.0))).unwrap();
        assert_eq!(left.name, "HDMI-A-0");
        assert!((d_left.unwrap() - 3.2125).abs() < 0.02);

        let (right, d_right) = linux::pick(&outs, Some((2500.0, 500.0)), 1.0, Some((1920.0, 1080.0))).unwrap();
        assert_eq!(right.name, "eDP");
        assert!((d_right.unwrap() - 5.574).abs() < 0.02);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_edid_refines_wayland_rounded_cm_dimensions() {
        let mut edid = [0u8; 128];
        edid[0..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        edid[21] = 60; // 60 cm = 600 mm
        edid[22] = 34; // 34 cm = 340 mm
        // DTD at 54..72: non-zero pixel clock + 598 x 336 mm (0x256 x 0x150)
        edid[54] = 0x02;
        edid[55] = 0x3a;
        edid[54 + 12] = (598 & 0xff) as u8;
        edid[54 + 13] = (336 & 0xff) as u8;
        edid[54 + 14] = (((598 >> 8) as u8) << 4) | ((336 >> 8) as u8);

        let parsed = linux::parse_edid_dimensions("HDMI-A-1", &edid).expect("valid EDID");
        assert_eq!((parsed.cm_w_mm, parsed.cm_h_mm), (600.0, 340.0));
        assert_eq!((parsed.exact_w_mm, parsed.exact_h_mm), (598.0, 336.0));
        // Matches Wayland's "HDMI-1" connector name and refines 600x340 -> 598x336 mm.
        assert_eq!(
            linux::refine_mm_with_edids(&[parsed], "HDMI-1", 600.0, 340.0),
            (598.0, 336.0)
        );
    }
}
