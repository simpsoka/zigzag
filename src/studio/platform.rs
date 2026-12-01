//! What this kind of device has, in one place. The rest of the studio asks
//! here rather than naming a platform, so a device that lacks something
//! (an iPad: no other programs, updates from the App Store, no Quit) is a
//! few answers changed here, not switches spread through the panels.
//!
//! How the window is laid out isn't here: that's a setting anyone can
//! choose (Settings › General › Layout), whose default is the only part
//! that goes by the device (see [`COMPACT_FIRST`]).

/// Whether other programs can be run and reach ZigZag: agents beside it
/// (Claude Code, Codex) and the MCP server they call. Not on an iPad,
/// which runs apps and nothing else.
pub const PROGRAMS: bool = !cfg!(any(target_os = "ios", target_os = "android"));

/// Whether ZigZag looks for its own updates and says how to get them. (An
/// iPad's come from the App Store.)
pub const UPDATES: bool = !cfg!(any(target_os = "ios", target_os = "android"));

/// Whether the app is quit, and keeps crash logs in a folder that can be
/// shown. (An iPad's app is left, not quit, and has no folder window.)
pub const QUITS: bool = !cfg!(any(target_os = "ios", target_os = "android"));

/// Whether there's a choice of how stitches are drawn (the GPU or the
/// CPU). An iPad draws them one way for now.
pub const STITCH_RENDERER_CHOICE: bool = !cfg!(any(target_os = "ios", target_os = "android"));

/// Whether the window starts in the Compact layout, before Settings says
/// otherwise: under a finger on a small screen, where the canvas wants the
/// room.
pub const COMPACT_FIRST: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// The interface size it starts at, in percent, before Settings says
/// otherwise: 100% under a pointer; a size up under a finger, which wants
/// more to land on.
pub const FIRST_UI_SIZE: u32 = if cfg!(any(target_os = "ios", target_os = "android")) {
    125
} else {
    100
};

/// App-private settings root, supplied by the Android activity before Studio starts.
#[cfg(target_os = "android")]
pub(crate) static ANDROID_DATA: std::sync::OnceLock<std::path::PathBuf> =
    std::sync::OnceLock::new();

/// Android has no local agent process integration. Keep existing layouts on other platforms.
pub const AGENT_PANEL: bool = !cfg!(target_os = "android");

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;

    #[test]
    fn desktop_capabilities_and_defaults_are_preserved() {
        assert!(PROGRAMS && UPDATES && QUITS && STITCH_RENDERER_CHOICE && AGENT_PANEL);
        assert!(!COMPACT_FIRST);
        assert_eq!(FIRST_UI_SIZE, 100);
    }
}
