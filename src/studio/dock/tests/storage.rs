use super::*;

fn dirs_with(os: Os, vars: &[(&str, &str)]) -> Option<(PathBuf, Vec<PathBuf>)> {
    let vars: Vec<(String, String)> = vars
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    config_dirs(os, |k| {
        vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.into())
    })
}

/// Started from Explorer, Windows sets no HOME: the settings (and the
/// open tabs with them) are still kept, in AppData.
#[test]
fn windows_keeps_settings_in_appdata_without_home() {
    let appdata = r"C:\Users\ana\AppData\Roaming";
    let (dir, old) = dirs_with(
        Os::Windows,
        &[("APPDATA", appdata), ("USERPROFILE", r"C:\Users\ana")],
    )
    .expect("a folder, HOME or not");
    assert_eq!(dir, PathBuf::from(appdata).join("ZigZag"));
    // Where a launch from Git Bash kept them is moved over.
    assert_eq!(
        old[0],
        PathBuf::from(r"C:\Users\ana")
            .join(".config")
            .join("zigzag")
    );
    // A shell's HOME doesn't move it: the same folder either way.
    let (with_home, _) = dirs_with(
        Os::Windows,
        &[("APPDATA", appdata), ("HOME", r"D:\home\ana")],
    )
    .unwrap();
    assert_eq!(with_home, dir);
    // Without APPDATA, the user's profile says where AppData is.
    let (from_profile, _) =
        dirs_with(Os::Windows, &[("USERPROFILE", r"C:\Users\ana")]).unwrap();
    // (Joined the same way, so the separator is this platform's.)
    assert_eq!(
        from_profile,
        PathBuf::from(r"C:\Users\ana")
            .join("AppData")
            .join("Roaming")
            .join("ZigZag")
    );
    // XDG_CONFIG_HOME, where set, wins (as for a test run's own folder).
    let (xdg, _) = dirs_with(
        Os::Windows,
        &[("APPDATA", appdata), ("XDG_CONFIG_HOME", r"D:\run\config")],
    )
    .unwrap();
    assert_eq!(xdg, PathBuf::from(r"D:\run\config").join("zigzag"));
}

#[test]
fn mac_and_linux_keep_their_folders() {
    let (mac, _) = dirs_with(Os::Mac, &[("HOME", "/Users/ana")]).unwrap();
    assert_eq!(
        mac,
        PathBuf::from("/Users/ana/Library/Application Support/ZigZag")
    );
    let (linux, old) = dirs_with(Os::Other, &[("HOME", "/home/ana")]).unwrap();
    assert_eq!(linux, PathBuf::from("/home/ana/.config/zigzag"));
    assert_eq!(old, [PathBuf::from("/home/ana/.config/threadline")]);
    let (xdg, _) = dirs_with(
        Os::Other,
        &[("HOME", "/home/ana"), ("XDG_CONFIG_HOME", "/tmp/cfg")],
    )
    .unwrap();
    assert_eq!(xdg, PathBuf::from("/tmp/cfg/zigzag"));
    assert!(dirs_with(Os::Other, &[]).is_none());
}

#[test]
fn the_unit_is_remembered() {
    let f = std::env::temp_dir().join(format!("tl-units-{}.json", std::process::id()));
    let mut d = DockState::load_from(Some(f.clone()));
    assert_eq!(d.units, crate::units::Unit::Mm, "millimetres to start");
    d.units = crate::units::Unit::In;
    d.save();
    assert_eq!(
        DockState::load_from(Some(f.clone())).units,
        crate::units::Unit::In
    );
    d.reset_layout();
    assert_eq!(d.units, crate::units::Unit::In, "Reset Panels keeps it");
    let _ = std::fs::remove_file(f);
}
