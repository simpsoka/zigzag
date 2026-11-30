//! Android's edge-to-edge surface includes system bars. Feed real pixel
//! insets to egui before layout rather than shifting individual panels.
use eframe::egui::{self, SafeAreaInsets, epaint::MarginF32};
use std::sync::Mutex;

#[derive(Default)]
struct WindowState {
    insets: [i32; 4],
    ctx: Option<egui::Context>,
}

static WINDOW: Mutex<WindowState> = Mutex::new(WindowState {
    insets: [0; 4],
    ctx: None,
});

pub fn attach(ctx: &egui::Context) {
    WINDOW.lock().unwrap().ctx = Some(ctx.clone());
}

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

pub fn apply(ctx: &egui::Context, input: &mut egui::RawInput) {
    let [left, top, right, bottom] = WINDOW.lock().unwrap().insets;
    let ppp = input.viewport().native_pixels_per_point.unwrap_or(1.0) * ctx.zoom_factor();
    if ppp.is_finite() && ppp > 0.0 {
        input.safe_area_insets = Some(SafeAreaInsets(MarginF32 {
            left: left as f32 / ppp,
            top: top as f32 / ppp,
            right: right as f32 / ppp,
            bottom: bottom as f32 / ppp,
        }));
    }
}
