use super::*;

/// What a check says, where it's long, is what it's about till it's
/// clicked for the rest; what's short is all there.
#[test]
fn a_long_issue_is_brief_till_its_clicked() {
    let long = "Needle holes bunched in 1 spot: 8 or more fall within 0.2 mm of each other (up to 8, at -0.7, -16.3 mm). That many in one place can cut the cloth or break the thread. Short stitches (on a satin's tight curves) and a wider tip spread them.";
    let name = "Needle holes bunched in 1 spot";
    for w in [170.0, 300.0] {
        let mut h = Harness::builder()
            .with_size(Vec2::new(w, 400.0))
            .build_ui_state(
                |ui, message: &mut String| {
                    let c = pal_ui(ui).secondary;
                    theme::callout_brief(ui, "issue", c, Icon::Info, message);
                },
                long.to_string(),
            );
        h.run_steps(3);
        let brief = h.get_by_label(name).rect();
        assert!(brief.height() < 50.0, "{w}: {brief:?}");
        h.get_by_label(name).click();
        h.run_steps(3);
        let all = h.get_by_label(long).rect();
        assert!(all.height() > brief.height() + 30.0, "{w}: {brief:?} {all:?}");
        assert!(all.max.x <= w && all.max.y <= 400.0, "{w}: {all:?}");
        assert!(h.query_by_label(name).is_none());
        h.get_by_label(long).click();
        h.run_steps(3);
        assert_eq!(h.get_by_label(name).rect(), brief);
        // Short: nothing to click.
        *h.state_mut() = "Too small to fill.".into();
        h.run_steps(3);
        assert!(h.query_by_role(egui::accesskit::Role::Button).is_none());
    }
}

#[test]
fn issues_open_from_the_status_bar() {
    let mut h = harness();
    let id = egui::Id::unique("issues-popover");
    assert!(!egui::Popup::is_id_open(&h.ctx, id));
    h.get_by_label("Issues").click();
    h.run_steps(2);
    assert!(egui::Popup::is_id_open(&h.ctx, id));
    assert!(h.query_by_label("No problems found.").is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // A problem shows in the list, and Window > Issues opens it.
    h.state_mut().run_tool(
        "set_object",
        &serde_json::json!({ "object": "sun", "kind": "satin" }),
    );
    h.run_steps(3);
    assert!(!h.state().ed.issues.is_empty());
    egui::Popup::close_id(&h.ctx, id);
    h.state_mut()
        .run_action(crate::commands::Action::ShowIssues);
    h.run_steps(3);
    assert!(egui::Popup::is_id_open(&h.ctx, id));
    assert!(h.query_by_label("No problems found.").is_none());
    // Its whole row selects the object it's about.
    h.state_mut().set_selection(&[]);
    h.run_steps(2);
    h.get_by_label("Issue: sun").click();
    h.run_steps(2);
    let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
    assert_eq!(h.state().sel_indices(), vec![sun]);
}

// (The agent's stand-in is a shell script.)
#[cfg(unix)]
#[test]
fn issues_go_to_the_agent_to_fix_when_there_is_one() {
    use crate::agent::{AgentKind, Entry};
    let _env = crate::agent::AGENT_ENV
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut h = harness();
    // A problem: the sun as satin, too wide for it.
    h.state_mut().run_tool(
        "set_object",
        &serde_json::json!({ "object": "sun", "kind": "satin" }),
    );
    h.run_steps(3);
    assert!(!h.state().ed.issues.is_empty());
    h.state_mut()
        .run_action(crate::commands::Action::ShowIssues);
    h.run_steps(3);
    // No MCP server for an agent to work through: no Ask. (Nor Fix:
    // a satin too wide is split already, nothing with a sure fix.)
    assert!(h.state().mcp.is_none());
    assert!(h.query_by_label("Fix All").is_none(), "nothing ZigZag fixes by itself");
    assert!(
        h.query_by_label(&format!("Ask {}", AgentKind::Claude.name())).is_none(),
        "no agent to fix them"
    );
    // An agent (a stand-in that answers and stops) and the server.
    let dir = std::env::temp_dir().join(format!("tl-fix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("claude");
    std::fs::write(
        &fake,
        "#!/bin/sh\ncat >/dev/null\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"num_turns\":1,\"duration_ms\":1}'\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    unsafe { std::env::set_var("ZIGZAG_CLAUDE", &fake) };
    {
        let s = h.state_mut();
        s.mcp = Some(
            crate::mcp::start(0, crate::tools::tool_specs(), String::new(), || {}).unwrap(),
        );
        s.agent.kind = AgentKind::Claude;
        s.agent.found = [Some(Some(fake.clone())), Some(Some(fake.clone())), Some(Some(fake.clone()))];
        s.agent.prompt = "half a thought".into();
        s.set_selection(&[]);
        // A note pinned on the canvas, not yet sent.
        s.add_note(zigzag::geom::P::new(0.0, 0.0), None);
        s.review.notes[0].text = "longer rays".into();
    }
    h.run_steps(2);
    // (Fix is ZigZag's own; Ask, beside it, the agent's.)
    h.get_all_by_label(&format!("Ask {}", AgentKind::Claude.name())).next().unwrap().click();
    h.run_steps(2);
    let sent = h
        .state()
        .agent
        .log
        .iter()
        .find_map(|e| match e {
            Entry::You(t) => Some(t.clone()),
            _ => None,
        })
        .expect("a message to the agent");
    assert!(sent.starts_with("Fix these problems"), "{sent}");
    assert!(sent.contains("1. sun: "), "{sent}");
    let sun = h.state().ed.names.iter().position(|n| n == "sun").unwrap();
    assert_eq!(h.state().sel_indices(), vec![sun], "what it starts on");
    assert_eq!(h.state().agent.prompt, "half a thought", "the draft kept");
    let tab = h.state().session.rec;
    assert_eq!(h.state().review.pending(tab), 1, "the note isn't sent");
    assert!(!sent.contains("longer rays"), "{sent}");
    unsafe { std::env::remove_var("ZIGZAG_CLAUDE") };
    assert!(h.state().agent_showing(), "the conversation in view");
    let _ = std::fs::remove_dir_all(&dir);
}
