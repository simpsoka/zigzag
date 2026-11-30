//! Android's edge-to-edge surface includes system bars. Feed real pixel
//! insets to egui before layout rather than shifting individual panels.
#[cfg(target_os = "android")]
use eframe::egui;
use eframe::egui::{SafeAreaInsets, epaint::MarginF32};
#[cfg(target_os = "android")]
use std::sync::Mutex;

#[cfg(target_os = "android")]
#[derive(Default)]
struct WindowState {
    insets: [i32; 4],
    ctx: Option<egui::Context>,
}

#[cfg(target_os = "android")]
static WINDOW: Mutex<WindowState> = Mutex::new(WindowState {
    insets: [0; 4],
    ctx: None,
});

#[cfg(target_os = "android")]
pub fn attach(ctx: &egui::Context) {
    WINDOW.lock().unwrap().ctx = Some(ctx.clone());
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_zigzag_experimental_StudioActivity_updateInsets(
    _env: *mut jni_sys::JNIEnv,
    _class: jni_sys::jclass,
    left: jni_sys::jint,
    top: jni_sys::jint,
    right: jni_sys::jint,
    bottom: jni_sys::jint,
) {
    let mut state = WINDOW.lock().unwrap();
    let insets = [left, top, right, bottom].map(|px| px.max(0));
    if state.insets != insets {
        state.insets = insets;
        eprintln!("Android safe area (px): {insets:?}");
        let ctx = state.ctx.clone();
        drop(state);
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    }
}

#[cfg(target_os = "android")]
pub fn apply(ctx: &egui::Context, input: &mut egui::RawInput) {
    let [left, top, right, bottom] = WINDOW.lock().unwrap().insets;
    let native = input.viewport().native_pixels_per_point.unwrap_or(1.0);
    if let Some(insets) = logical_insets([left, top, right, bottom], native, ctx.zoom_factor()) {
        input.safe_area_insets = Some(insets);
    }
}

/// Android reports physical pixels; egui uses logical points at the
/// current native density and user zoom. Reject invalid scale factors.
fn logical_insets(pixels: [i32; 4], native: f32, zoom: f32) -> Option<SafeAreaInsets> {
    let scale = native * zoom;
    if !native.is_finite()
        || native <= 0.0
        || !zoom.is_finite()
        || zoom <= 0.0
        || !scale.is_finite()
        || scale <= 0.0
    {
        return None;
    }
    let [left, top, right, bottom] = pixels.map(|v| v.max(0) as f32 / scale);
    Some(SafeAreaInsets(MarginF32 {
        left,
        top,
        right,
        bottom,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insets_respect_density_zoom_and_all_four_edges() {
        let SafeAreaInsets(m) = logical_insets([12, 48, 24, 60], 2.0, 1.5).unwrap();
        assert_eq!([m.left, m.top, m.right, m.bottom], [4.0, 16.0, 8.0, 20.0]);
    }

    #[test]
    fn invalid_density_or_zoom_does_not_override_the_safe_area() {
        for (native, zoom) in [
            (0.0, 1.0),
            (-1.0, -1.0),
            (1.0, 0.0),
            (f32::NAN, 1.0),
            (1.0, f32::INFINITY),
            (f32::MAX, 2.0),
        ] {
            assert!(logical_insets([0; 4], native, zoom).is_none());
        }
    }

    #[test]
    fn negative_insets_are_clamped_and_zero_insets_clear_system_bars() {
        let SafeAreaInsets(m) = logical_insets([-1, 0, 20, -30], 2.0, 1.0).unwrap();
        assert_eq!([m.left, m.top, m.right, m.bottom], [0.0, 0.0, 10.0, 0.0]);
        let SafeAreaInsets(m) = logical_insets([0; 4], 2.0, 1.0).unwrap();
        assert_eq!([m.left, m.top, m.right, m.bottom], [0.0; 4]);
    }
}
