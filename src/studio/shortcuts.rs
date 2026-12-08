//! Existing menu and tool shortcuts, with per-user overrides. Contextual
//! editing keys (point editing, panning, tab navigation) stay with their tools.

use crate::app::{Studio, Tool};
use crate::commands::{Action, Sc};
#[cfg(test)]
use crate::curvature::PointClick;
use crate::curvature::PointClicks;
use crate::shapes::{KINDS, ShapeKind};
use eframe::egui::{self, Event, Key};
use std::collections::BTreeMap;
use zigzag::{
    i18n::{tr, trc},
    tr,
};

pub type Overrides = BTreeMap<String, String>;

fn category_label(category: &str) -> &str {
    match category {
        "Tools" => tr("Tools"),
        _ => tr(category),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Action(Action),
    Shape(ShapeKind),
}

impl Target {
    // The command IDs are the same names used by the native menu, never
    // display labels (which change with the UI language).
    pub fn id(self) -> String {
        match self {
            Self::Action(a) => format!("{a:?}"),
            Self::Shape(k) => format!("Shape({k:?})"),
        }
    }

    pub fn action(self) -> Option<Action> {
        match self {
            Self::Action(a) => Some(a),
            Self::Shape(_) => None,
        }
    }
}

fn encode(sc: Sc) -> String {
    format!(
        "{}{}{}{}",
        if sc.cmd { "Command+" } else { "" },
        if sc.alt { "Alt+" } else { "" },
        if sc.shift { "Shift+" } else { "" },
        sc.key.name()
    )
}

fn decode(mut s: &str) -> Option<Sc> {
    let cmd = s.starts_with("Command+");
    if cmd {
        s = s.strip_prefix("Command+")?;
    }
    let alt = s.starts_with("Alt+");
    if alt {
        s = s.strip_prefix("Alt+")?;
    }
    let shift = s.starts_with("Shift+");
    if shift {
        s = s.strip_prefix("Shift+")?;
    }
    Some(Sc {
        key: Key::from_name(s)?,
        cmd,
        shift,
        alt,
    })
}

// Keys portable to both egui and native menu accelerators. Keep contextual
// navigation, editing, and the Space gesture reserved.
fn assignable(sc: Sc) -> bool {
    matches!(
        sc.key,
        Key::A
            | Key::B
            | Key::C
            | Key::D
            | Key::E
            | Key::F
            | Key::G
            | Key::H
            | Key::I
            | Key::J
            | Key::K
            | Key::L
            | Key::M
            | Key::N
            | Key::O
            | Key::P
            | Key::Q
            | Key::R
            | Key::S
            | Key::T
            | Key::U
            | Key::V
            | Key::W
            | Key::X
            | Key::Y
            | Key::Z
            | Key::Num0
            | Key::Num1
            | Key::Num2
            | Key::Num3
            | Key::Num4
            | Key::Num5
            | Key::Num6
            | Key::Num7
            | Key::Num8
            | Key::Num9
            | Key::Minus
            | Key::Equals
            | Key::Comma
            | Key::Period
            | Key::Quote
            | Key::Backtick
            | Key::Backslash
            | Key::OpenBracket
            | Key::CloseBracket
            | Key::Semicolon
            | Key::Slash
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
    ) && (sc.cmd || !matches!(sc.key, Key::OpenBracket | Key::CloseBracket))
        // The three zoom presets have their own settings.
        && !(!sc.cmd && !sc.alt && matches!(sc.key, Key::Num1 | Key::Num2 | Key::Num3))
        && !(sc.cmd && sc.key == Key::X)
        // N pins review notes; Ctrl+Alt+S/R are the developer capture keys.
        && !(!sc.cmd && !sc.alt && sc.key == Key::N)
        && !(sc.cmd && sc.alt && matches!(sc.key, Key::S | Key::R))
}

#[derive(Clone, Copy)]
pub struct Binding {
    pub target: Target,
    pub label: &'static str,
    pub default: Sc,
    pub menu: bool,
    pub category: &'static str,
}

impl Binding {
    pub fn fixed(self) -> bool {
        // Clipboard events are also delivered by the OS, outside key events.
        matches!(self.target, Target::Action(Action::Copy | Action::Paste))
    }

    pub fn effective(self, overrides: &Overrides) -> Sc {
        overrides
            .get(&self.target.id())
            .and_then(|s| decode(s))
            .unwrap_or(self.default)
    }

    fn keys(self, sc: Sc) -> Vec<Sc> {
        let mut keys = vec![sc];
        if sc == self.default {
            match self.target {
                // The original aliases for these two commands.
                Target::Action(Action::Tool(Tool::AddAnchor)) => {
                    keys.extend([
                        Sc {
                            key: Key::Plus,
                            shift: true,
                            ..sc
                        },
                        Sc {
                            key: Key::Equals,
                            ..sc
                        },
                        Sc {
                            key: Key::Equals,
                            shift: true,
                            ..sc
                        },
                    ]);
                }
                Target::Action(Action::Delete) => keys.push(Sc {
                    key: Key::Delete,
                    ..sc
                }),
                _ => {}
            }
        }
        keys
    }

    pub fn matches(self, event: &Event, sc: Sc) -> bool {
        if let Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } = event
        {
            if *key == sc.key && modifiers.matches_exact(sc.egui().modifiers) {
                return true;
            }
            // Only the defaults have aliases; changing a shortcut replaces them.
            if sc == self.default {
                return match self.target {
                    Target::Action(Action::Tool(Tool::AddAnchor)) => {
                        matches!(key, Key::Plus | Key::Equals)
                            && !modifiers.command
                            && !modifiers.ctrl
                            && !modifiers.alt
                    }
                    Target::Action(Action::Delete) => *key == Key::Delete && modifiers.is_none(),
                    _ => false,
                };
            }
        }
        false
    }
}

pub fn bindings() -> Vec<Binding> {
    let mut out: Vec<_> = crate::commands::action_groups()
        .into_iter()
        .flat_map(|(category, actions)| {
            actions.into_iter().filter_map(move |(a, label, sc)| {
                Some(Binding {
                    target: Target::Action(a),
                    label: tr(label),
                    default: sc?,
                    menu: true,
                    category: if matches!(a, Action::Tool(_)) {
                        "Tools"
                    } else {
                        category
                    },
                })
            })
        })
        .collect();
    for t in crate::glossary::TOOLS {
        if t == Tool::Shape
            || out
                .iter()
                .any(|b| b.target == Target::Action(Action::Tool(t)))
        {
            continue;
        }
        let tool = crate::glossary::tool(t);
        if let Some(default) = decode(tool.key) {
            out.push(Binding {
                target: Target::Action(Action::Tool(t)),
                label: trc("tool", tool.name),
                default,
                menu: false,
                category: "Tools",
            });
        }
    }
    for k in KINDS {
        if let Some(default) = decode(k.key()) {
            out.push(Binding {
                target: Target::Shape(k),
                label: tr(k.name()),
                default,
                menu: false,
                category: "Tools",
            });
        }
    }
    out
}

fn conflict(target: Binding, sc: Sc, overrides: &Overrides) -> Option<&'static str> {
    let keys = target.keys(sc);
    bindings()
        .into_iter()
        .find(|b| {
            b.target != target.target
                && b.keys(b.effective(overrides))
                    .iter()
                    .any(|key| keys.contains(key))
        })
        .map(|b| b.label)
}

pub fn load(value: &serde_json::Value) -> Overrides {
    let mut out: Overrides = serde_json::from_value(value.clone()).unwrap_or_default();
    let all = bindings();
    out.retain(|id, value| {
        all.iter().any(|b| {
            b.target.id() == *id
                && !b.fixed()
                && decode(value).is_some_and(|sc| assignable(sc) && sc != b.default)
        })
    });
    // Unknown, invalid or conflicting saved values never replace defaults.
    loop {
        let invalid = all
            .iter()
            .find(|b| {
                out.contains_key(&b.target.id()) && conflict(**b, b.effective(&out), &out).is_some()
            })
            .map(|b| b.target.id());
        let Some(id) = invalid else { break };
        out.remove(&id);
    }
    out
}

impl Studio {
    pub fn shortcut_for_action(&self, action: Action, default: Option<Sc>) -> Option<Sc> {
        self.prefs
            .shortcuts
            .get(&Target::Action(action).id())
            .and_then(|s| decode(s))
            .or(default)
    }

    pub fn shortcut_label(&self, target: Target) -> String {
        let default = match target {
            Target::Action(Action::Tool(t)) => crate::glossary::tool(t).key,
            Target::Shape(k) => k.key(),
            _ => "",
        };
        if let Some(sc) = self
            .prefs
            .shortcuts
            .get(&target.id())
            .and_then(|s| decode(s))
        {
            self.egui_ctx
                .as_ref()
                .map(|ctx| ctx.format_shortcut(&sc.egui()))
                .unwrap_or_else(|| encode(sc))
        } else {
            default.to_owned()
        }
    }

    fn set_shortcut(&mut self, binding: Binding, sc: Sc) -> Result<(), String> {
        if binding.fixed() || (sc != binding.default && !assignable(sc)) {
            return Err(tr("This key is reserved.").into());
        }
        if let Some(action) = conflict(binding, sc, &self.prefs.shortcuts) {
            return Err(tr!(
                "Shortcut is already used by {action}.",
                action = action
            ));
        }
        let id = binding.target.id();
        if sc == binding.default {
            self.prefs.shortcuts.remove(&id);
        } else {
            self.prefs.shortcuts.insert(id, encode(sc));
        }
        self.prefs.save();
        self.remake_native_menu();
        Ok(())
    }

    pub fn settings_shortcuts(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let top = ui.cursor().top();
        let controls = self.settings_ui.shortcut_show_tools;
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!controls, tr("Keyboard Shortcuts"))
                .clicked()
                && controls
            {
                self.settings_ui.shortcut_show_tools = false;
            }
            if ui.selectable_label(controls, tr("Tool Controls")).clicked() && !controls {
                self.settings_ui.shortcut_show_tools = true;
            }
        });
        ui.separator();
        if self.settings_ui.shortcut_show_tools {
            self.settings_ui.shortcut_capture = None;
            self.settings_ui.shortcut_error = None;
            self.tool_controls(ui, (height - (ui.cursor().top() - top)).max(80.0));
            return;
        }
        let all = bindings();
        // Capture before drawing the controls, so the key isn't used by the search
        // field, the canvas or a different command.
        if let Some(target) = self.settings_ui.shortcut_capture {
            let event = ui.input_mut(|i| {
                let index = i.events.iter().position(|e| {
                    matches!(
                        e,
                        Event::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })?;
                Some(i.events.remove(index))
            });
            if let Some(Event::Key { key, modifiers, .. }) = event {
                if key == Key::Escape {
                    self.settings_ui.shortcut_capture = None;
                    self.settings_ui.shortcut_error = None;
                } else if let Some(b) = all.iter().copied().find(|b| b.target == target) {
                    let sc = Sc {
                        key,
                        cmd: modifiers.command,
                        shift: modifiers.shift,
                        alt: modifiers.alt,
                    };
                    let result = if modifiers.ctrl && !modifiers.command {
                        Err(tr("This key is reserved.").into())
                    } else {
                        self.set_shortcut(b, sc)
                    };
                    match result {
                        Ok(()) => {
                            self.settings_ui.shortcut_capture = None;
                            self.settings_ui.shortcut_error = None;
                        }
                        Err(error) => self.settings_ui.shortcut_error = Some(error),
                    }
                }
            }
        }

        ui.horizontal(|ui| {
            let label = ui.label(tr("Search"));
            let search = ui
                .add(
                    egui::TextEdit::singleline(&mut self.settings_ui.shortcut_search)
                        .desired_width(180.0),
                )
                .labelled_by(label.id);
            if search.clicked() {
                self.settings_ui.shortcut_capture = None;
                self.settings_ui.shortcut_error = None;
            }
            if ui
                .add_enabled(
                    !self.prefs.shortcuts.is_empty(),
                    egui::Button::new(tr("Reset All")),
                )
                .clicked()
            {
                self.prefs.shortcuts.clear();
                self.prefs.save();
                self.remake_native_menu();
                self.settings_ui.shortcut_capture = None;
                self.settings_ui.shortcut_error = None;
            }
        });
        ui.weak(tr(
            "Click a shortcut to change it. Some system and contextual keys are reserved.",
        ));
        if let Some(error) = &self.settings_ui.shortcut_error {
            ui.colored_label(egui::Color32::from_rgb(210, 94, 80), error);
        }
        let query = self.settings_ui.shortcut_search.trim().to_lowercase();
        let mut first_group = true;
        let mut categories = Vec::new();
        for b in &all {
            if !categories.contains(&b.category) {
                categories.push(b.category);
            }
        }
        let before_category = self.settings_ui.shortcut_category;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("shortcut-category")
                .selected_text(
                    self.settings_ui
                        .shortcut_category
                        .map(category_label)
                        .unwrap_or_else(|| tr("All")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.settings_ui.shortcut_category, None, tr("All"));
                    for &category in &categories {
                        ui.selectable_value(
                            &mut self.settings_ui.shortcut_category,
                            Some(category),
                            category_label(category),
                        );
                    }
                });
        });
        if before_category != self.settings_ui.shortcut_category {
            self.settings_ui.shortcut_capture = None;
            self.settings_ui.shortcut_error = None;
        }
        let selected_category = self.settings_ui.shortcut_category;
        let show = |category: &str| selected_category.is_none_or(|c| c == category);
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        let remaining = (height - (ui.cursor().top() - top)).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("keyboard-shortcuts-list")
            .max_height(remaining)
            .min_scrolled_height(remaining)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut found = false;
                let label_width = (ui.available_width() - 215.0).max(90.0);
                for category in categories.iter().copied().filter(|c| show(c)) {
                    let rows: Vec<_> = all
                        .iter()
                        .filter(|b| {
                            b.category == category
                                && (matches(b.label)
                                    || matches(category_label(category))
                                    || matches(&ui.ctx().format_shortcut(
                                        &b.effective(&self.prefs.shortcuts).egui(),
                                    )))
                        })
                        .copied()
                        .collect();
                    if rows.is_empty() {
                        continue;
                    }
                    found = true;
                    crate::settings::group(ui, category_label(category), first_group);
                    first_group = false;
                    egui::Grid::new(("keyboard-shortcuts", category))
                        .num_columns(3)
                        .striped(true)
                        .min_col_width(64.0)
                        .spacing(egui::vec2(8.0, 6.0))
                        .show(ui, |ui| {
                            for b in rows {
                                let current = b.effective(&self.prefs.shortcuts);
                                let key = ui.ctx().format_shortcut(&current.egui());
                                ui.add_sized(
                                    [label_width, 24.0],
                                    egui::Label::new(b.label).truncate(),
                                )
                                .on_hover_text(b.label);
                                let active = self.settings_ui.shortcut_capture == Some(b.target);
                                let text = if active {
                                    tr("Press keys…").to_owned()
                                } else {
                                    key
                                };
                                if ui
                                    .add_enabled(
                                        !b.fixed(),
                                        egui::Button::new(text).min_size(egui::vec2(112.0, 0.0)),
                                    )
                                    .clicked()
                                {
                                    self.settings_ui.shortcut_capture =
                                        if active { None } else { Some(b.target) };
                                    self.settings_ui.shortcut_error = None;
                                    ui.ctx().memory_mut(|m| m.stop_text_input());
                                }
                                if b.fixed() {
                                    ui.weak(tr("System"));
                                } else if ui
                                    .add_enabled(
                                        current != b.default,
                                        egui::Button::new(tr("Reset"))
                                            .min_size(egui::vec2(65.0, 0.0)),
                                    )
                                    .clicked()
                                {
                                    self.settings_ui.shortcut_capture = None;
                                    self.settings_ui.shortcut_error =
                                        self.set_shortcut(b, b.default).err();
                                }
                                ui.end_row();
                            }
                        });
                }
                if !found {
                    ui.weak(tr("No matching shortcuts"));
                }
            });
    }

    fn tool_controls(&mut self, ui: &mut egui::Ui, height: f32) {
        let tools = [
            Tool::Curvature,
            Tool::Column,
            Tool::Lasso,
            Tool::Shape,
            Tool::Knife,
            Tool::ShapeBuilder,
        ];
        let selected = self.settings_ui.shortcut_tool.unwrap_or(Tool::Curvature);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(150.0, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    for tool in tools {
                        if crate::settings::section_row(
                            ui,
                            trc("tool", crate::glossary::tool(tool).name),
                            selected == tool,
                        )
                        .clicked()
                        {
                            self.settings_ui.shortcut_tool = Some(tool);
                        }
                    }
                },
            );
            ui.separator();
            let selected = self.settings_ui.shortcut_tool.unwrap_or(Tool::Curvature);
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let changed = match selected {
                        Tool::Curvature => self.prefs.curvature_clicks != PointClicks::default(),
                        Tool::Column => self.prefs.column_corner_first.is_some(),
                        Tool::Lasso => self.prefs.lasso_swap,
                        Tool::Shape => self.prefs.shape_swap,
                        Tool::Knife => self.prefs.knife_swap,
                        Tool::ShapeBuilder => self.prefs.builder_shift,
                        _ => false,
                    };
                    ui.horizontal(|ui| {
                        ui.strong(trc("tool", crate::glossary::tool(selected).name));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(changed, egui::Button::new(tr("Reset")))
                                .clicked()
                            {
                                match selected {
                                    Tool::Curvature => {
                                        self.prefs.curvature_clicks = PointClicks::default()
                                    }
                                    Tool::Column => self.prefs.column_corner_first = None,
                                    Tool::Lasso => self.prefs.lasso_swap = false,
                                    Tool::Shape => self.prefs.shape_swap = false,
                                    Tool::Knife => self.prefs.knife_swap = false,
                                    Tool::ShapeBuilder => self.prefs.builder_shift = false,
                                    _ => {}
                                }
                                self.prefs.save();
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("tool-controls", selected))
                        .show(ui, |ui| {
                            let before = (
                                self.prefs.lasso_swap,
                                self.prefs.shape_swap,
                                self.prefs.knife_swap,
                                self.prefs.builder_shift,
                            );
                            match selected {
                                Tool::Curvature => self.curvature_control_settings(ui),
                                Tool::Column => self.column_control_settings(ui),
                                Tool::Lasso => modifier_pair_settings(
                                    ui,
                                    tr("Add to selection"),
                                    tr("Remove from selection"),
                                    &mut self.prefs.lasso_swap,
                                ),
                                Tool::Shape => modifier_pair_settings(
                                    ui,
                                    tr("Constrain proportions or angle"),
                                    tr("Draw from center"),
                                    &mut self.prefs.shape_swap,
                                ),
                                Tool::Knife => modifier_pair_settings(
                                    ui,
                                    tr("Constrain cut to 45°"),
                                    tr("Straight cut"),
                                    &mut self.prefs.knife_swap,
                                ),
                                Tool::ShapeBuilder => {
                                    let mut alt = !self.prefs.builder_shift;
                                    modifier_row(ui, tr("Remove parts"), &mut alt);
                                    self.prefs.builder_shift = !alt;
                                }
                                _ => {}
                            }
                            if before
                                != (
                                    self.prefs.lasso_swap,
                                    self.prefs.shape_swap,
                                    self.prefs.knife_swap,
                                    self.prefs.builder_shift,
                                )
                            {
                                self.prefs.save();
                            }
                        });
                },
            );
        });
    }
}

pub(crate) fn modifier_pair(mods: egui::Modifiers, swap: bool) -> (bool, bool) {
    if swap {
        (mods.alt, mods.shift)
    } else {
        (mods.shift, mods.alt)
    }
}

pub(crate) fn modifier_names(swap: bool) -> (&'static str, &'static str) {
    if swap {
        ("Alt", "Shift")
    } else {
        ("Shift", "Alt")
    }
}

pub(crate) fn control_row(
    ui: &mut egui::Ui,
    label: &str,
    field: impl FnOnce(&mut egui::Ui, egui::Id),
) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 145.0).max(90.0);
        let response = ui.add_sized([width, 26.0], egui::Label::new(label).wrap());
        field(ui, response.id);
    });
}

fn modifier_row(ui: &mut egui::Ui, label: &str, alt: &mut bool) {
    control_row(ui, label, |ui, id| {
        egui::ComboBox::from_id_salt(label)
            .width(130.0)
            .selected_text(if *alt { "Alt" } else { "Shift" })
            .show_ui(ui, |ui| {
                let (shift, option) = modifier_names(false);
                ui.selectable_value(alt, false, shift);
                ui.selectable_value(alt, true, option);
            })
            .response
            .labelled_by(id);
    });
}

fn modifier_pair_settings(ui: &mut egui::Ui, first: &str, second: &str, swap: &mut bool) {
    modifier_row(ui, first, swap);
    let mut alt = !*swap;
    modifier_row(ui, second, &mut alt);
    *swap = !alt;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn binding(a: Action) -> Binding {
        bindings()
            .into_iter()
            .find(|b| b.target == Target::Action(a))
            .unwrap()
    }

    #[test]
    fn defaults_are_unique_and_round_trip() {
        let all = bindings();
        let empty = Overrides::new();
        for b in all {
            assert_eq!(decode(&encode(b.default)), Some(b.default));
            assert!(conflict(b, b.default, &empty).is_none(), "{:?}", b.target);
        }
    }

    #[test]
    fn separate_zoom_preset_keys_cannot_be_reassigned() {
        for key in [Key::Num1, Key::Num2, Key::Num3] {
            assert!(!assignable(Sc {
                key,
                cmd: false,
                shift: false,
                alt: false
            }));
            assert!(!assignable(Sc {
                key,
                cmd: false,
                shift: true,
                alt: false
            }));
        }
    }

    #[test]
    fn remapping_replaces_old_key_and_rejects_conflicts() {
        let mut s = Studio::with_file(None, None);
        let b = binding(Action::Tool(Tool::Pen));
        let old = b.default;
        let new = Sc { key: Key::J, ..old };
        assert!(
            s.set_shortcut(b, binding(Action::Tool(Tool::Select)).default)
                .is_err()
        );
        s.set_shortcut(b, new).unwrap();
        assert_eq!(b.effective(&s.prefs.shortcuts), new);
        assert_eq!(
            load(&serde_json::json!(s.prefs.shortcuts)),
            s.prefs.shortcuts
        );
        let invalid = serde_json::json!({ b.target.id(): "Escape", "Unknown": "J" });
        assert!(load(&invalid).is_empty());
        s.set_shortcut(b, old).unwrap();
        assert!(s.prefs.shortcuts.is_empty());
    }

    #[test]
    fn remapping_survives_reopening_preferences() {
        let path =
            std::env::temp_dir().join(format!("zigzag-shortcuts-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = Studio::with_file(None, None);
        s.prefs = crate::settings::Prefs::load_from(Some(path.clone()));
        let b = binding(Action::Tool(Tool::Pen));
        let new = Sc {
            key: Key::J,
            ..b.default
        };
        s.set_shortcut(b, new).unwrap();
        s.prefs.curvature_clicks = PointClicks {
            smooth: PointClick::Right,
            corner: PointClick::Left,
        };
        s.prefs.column_corner_first = Some(false);
        s.prefs.save();
        let loaded = crate::settings::Prefs::load_from(Some(path.clone()));
        assert_eq!(b.effective(&loaded.shortcuts), new);
        assert_eq!(loaded.curvature_clicks, s.prefs.curvature_clicks);
        assert_eq!(loaded.column_corner_first, Some(false));
        s.set_shortcut(b, b.default).unwrap();
        assert!(
            crate::settings::Prefs::load_from(Some(path.clone()))
                .shortcuts
                .is_empty()
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn settings_capture_changes_the_shortcut_without_switching_tools() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut()
            .open_settings(crate::settings::Section::Shortcuts);
        h.run_steps(3);
        h.get_by_role(egui::accesskit::Role::TextInput).click();
        h.run_steps(2);
        h.event(Event::Text("Pen".into()));
        h.run_steps(2);
        assert_eq!(h.state().settings_ui.shortcut_search, "Pen");
        h.get_by_label("P").click();
        h.run_steps(2);
        let b = binding(Action::Tool(Tool::Pen));
        assert_eq!(h.state().settings_ui.shortcut_capture, Some(b.target));
        h.key_press(Key::J);
        h.run_steps(2);
        assert_eq!(h.state().tool, Tool::Select);
        assert_eq!(b.effective(&h.state().prefs.shortcuts).key, Key::J);
        assert!(h.state().settings_ui.shortcut_capture.is_none());
    }

    #[test]
    fn tool_controls_category_changes_pointer_bindings_in_settings() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut()
            .open_settings(crate::settings::Section::Shortcuts);
        h.run_steps(3);
        h.get_by_label("Tool Controls").click();
        h.run_steps(3);
        assert!(h.query_by_label("P").is_none());
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Place smooth point")
            .click();
        h.run_steps(2);
        h.get_by_label("Right click").click();
        h.run_steps(2);
        assert_eq!(h.state().prefs.curvature_clicks.smooth, PointClick::Right);
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Place corner point")
            .click();
        h.run_steps(2);
        h.get_by_label("Left click").click();
        h.run_steps(2);
        assert_eq!(h.state().prefs.curvature_clicks.corner, PointClick::Left);
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Lasso")
            .click();
        h.run_steps(3);
        assert!(h.query_by_label("Place smooth point").is_none());
        h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Add to selection")
            .click();
        h.run_steps(2);
        h.get_by_label("Alt").click();
        h.run_steps(2);
        assert!(h.state().prefs.lasso_swap);
        assert!(!h.state().prefs.shape_swap);
        assert_eq!(h.state().prefs.curvature_clicks.corner, PointClick::Left);
        h.get_by_label("Reset").click();
        h.run_steps(2);
        assert!(!h.state().prefs.lasso_swap);
        assert_eq!(h.state().prefs.curvature_clicks.corner, PointClick::Left);
    }

    #[test]
    fn remapped_tool_is_dispatched_and_old_key_is_free() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 1000.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.run_steps(2);
        let b = binding(Action::Tool(Tool::Pen));
        h.state_mut()
            .set_shortcut(
                b,
                Sc {
                    key: Key::J,
                    ..b.default
                },
            )
            .unwrap();
        h.key_press(Key::P);
        h.run_steps(2);
        assert_eq!(h.state().tool, Tool::Select);
        h.key_press(Key::J);
        h.run_steps(2);
        assert_eq!(h.state().tool, Tool::Pen);
    }
}
