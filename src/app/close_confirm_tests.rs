//! Settings → Interface → Ask before closing: which closes ask, and the "a program is
//! running" test they share.
use super::*;
use crate::app::{panel::PanelKind, tabs::TabAction};
use rex_rune::settings::interface::CloseConfirm;
use serde_json::{Value, json};

fn tab(id: &str, blocks: &[&str]) -> Value {
    let blocks: Vec<Value> = blocks.iter().map(|b| json!({"block_id": b})).collect();
    json!({
        "window_id": id, "label": id, "focused_block_id": blocks[0]["block_id"],
        "layers": [{"kind": "tiled", "blocks": blocks}]
    })
}

/// Host 0 connected on session "s", showing tab "a" of two panes; tab "b" has one pane.
fn two_tabs() -> (Workspace, flume::Receiver<HostCommand>) {
    let mut ws = workspace();
    let rx = capture_host(&mut ws, 0);
    let model = &mut ws.hosts[0].model;
    model.connected = true;
    model.sessions = vec![session("s")];
    model.selected = Some("s".into());
    model.views.insert(
        "s".into(),
        serde_json::from_value(json!({
            "revision": 1, "session_id": "s", "active_window_id": "a",
            "windows": [tab("a", &["block:a1", "block:a2"]), tab("b", &["block:b1"])]
        }))
        .expect("a view"),
    );
    (ws, rx)
}

/// What a terminal reports: `shell` started by the terminal (pid 1), with `program` (pid 7)
/// in front when given.
fn process(ws: &mut Workspace, block: &str, shell: &str, program: Option<&str>) {
    let root = json!({"pid": 1, "name": shell, "argv0": format!("-{shell}"),
        "cwd": "/home/u"});
    let body = match program {
        Some(name) => json!({"home": "/home/u", "ancestors": [root],
            "foreground": {"pid": 7, "name": name, "cwd": "/home/u/rex"}}),
        None => json!({"home": "/home/u", "foreground": root}),
    };
    ws.hosts[0].model.apply_block_event(
        "s",
        block.into(),
        rex_rune::connection::activity::parse_process(&body),
    );
}

/// A prompt in every pane of both tabs: closing anything asks about nothing running.
fn all_at_prompts(ws: &mut Workspace) {
    for block in ["block:a1", "block:a2", "block:b1"] {
        process(ws, block, "zsh", None);
    }
}

fn close_tab(ws: &mut Workspace, window: &str) {
    let target = ws.current_tab(window).expect("a tab");
    ws.perform(
        Intent::Window(target, TabAction::Close),
        &mut rune::Tx::default(),
    );
}

#[test]
fn always_asks_about_an_idle_prompt_and_never_does_not() {
    let (mut ws, rx) = two_tabs();
    all_at_prompts(&mut ws);
    assert_eq!(ws.settings.interface.close_confirm, CloseConfirm::Always);
    close_tab(&mut ws, "b");
    assert!(matches!(
        ws.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Confirm { .. })
    ));
    assert!(requests(&rx).is_empty(), "nothing closes before the answer");
    ws.cancel_panel(&mut rune::Tx::default());

    ws.settings.interface.close_confirm = CloseConfirm::Never;
    close_tab(&mut ws, "b");
    assert!(ws.panel.is_none(), "Never asks nothing");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(sent[0].2["window_id"], "b");
}

#[test]
fn ask_if_running_closes_an_idle_tab_and_asks_about_a_busy_one() {
    let (mut ws, rx) = two_tabs();
    all_at_prompts(&mut ws);
    ws.settings.interface.close_confirm = CloseConfirm::AskIfRunning;

    // A shell at its prompt in both panes: nothing to lose, so it closes at once.
    close_tab(&mut ws, "a");
    assert!(ws.panel.is_none(), "an idle tab closes without a question");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].2["window_id"], "a");

    // A program in front in either pane of the tab keeps the question.
    let (mut ws, rx) = two_tabs();
    all_at_prompts(&mut ws);
    ws.settings.interface.close_confirm = CloseConfirm::AskIfRunning;
    process(&mut ws, "block:a2", "zsh", Some("vim"));
    close_tab(&mut ws, "a");
    let panel = ws.panel.as_ref().expect("a confirmation");
    assert_eq!(panel.title, "Close a?");
    assert!(requests(&rx).is_empty());
}

#[test]
fn a_terminal_the_server_said_nothing_about_still_asks() {
    let (mut ws, _rx) = two_tabs();
    // Only tab "a" has reported its process; tab "b" was read for its layout alone.
    process(&mut ws, "block:a1", "zsh", None);
    process(&mut ws, "block:a2", "zsh", None);
    ws.settings.interface.close_confirm = CloseConfirm::AskIfRunning;
    close_tab(&mut ws, "b");
    assert!(
        ws.panel.is_some(),
        "an unknown pane could be running anything"
    );
}

#[test]
fn a_program_of_its_own_counts_even_without_a_shell() {
    let mut ws = workspace();
    let model = &mut ws.hosts[0].model;
    model.programs.insert("block:a".into(), "claude".into());
    model.foreground.insert("block:a".into(), vec![1]);
    // The terminal started claude itself, so it has no shell of its own.
    assert!(!model.places.contains_key("block:a"));
    assert!(model.running_program("block:a"));
    assert!(model.process_known("block:a"));
    model.places.insert(
        "block:a".into(),
        rex_rune::connection::titles::Place {
            shell: Some(1),
            ..Default::default()
        },
    );
    assert!(
        !model.running_program("block:a"),
        "the same pid as the terminal's shell is the shell"
    );
}

#[test]
fn pane_and_session_closes_follow_the_same_setting() {
    for confirm in [
        CloseConfirm::Never,
        CloseConfirm::AskIfRunning,
        CloseConfirm::Always,
    ] {
        let (mut ws, rx) = two_tabs();
        all_at_prompts(&mut ws);
        ws.settings.interface.close_confirm = confirm;
        let asks = confirm == CloseConfirm::Always;

        let target = ws.target("block:a1").expect("a pane");
        ws.perform(
            Intent::Pane(target, super::super::panel::PaneAction::Close),
            &mut rune::Tx::default(),
        );
        assert_eq!(ws.panel.is_some(), asks, "{confirm:?}: a pane close");
        if asks {
            ws.cancel_panel(&mut rune::Tx::default());
        }

        let target = crate::app::panel::SessionTarget {
            host: 0,
            session: "s".into(),
            label: "s-label".into(),
        };
        ws.perform(
            Intent::Session(target, crate::app::panel::SessionAction::Close),
            &mut rune::Tx::default(),
        );
        assert_eq!(ws.panel.is_some(), asks, "{confirm:?}: a session close");
        if asks {
            ws.cancel_panel(&mut rune::Tx::default());
        }

        let sent: Vec<_> = requests(&rx).into_iter().map(|r| r.0).collect();
        if !asks {
            assert_eq!(
                sent,
                ["block.close", "session.destroy"],
                "{confirm:?}: one of each, unasked"
            );
        }
    }
}

#[test]
fn only_the_tabs_being_closed_decide_about_close_other_tabs() {
    let (mut ws, _rx) = two_tabs();
    all_at_prompts(&mut ws);
    ws.settings.interface.close_confirm = CloseConfirm::AskIfRunning;
    // Close other tabs from tab "a": tab "b" is idle, so nothing asks.
    let target = ws.current_tab("a").expect("a tab");
    ws.perform(
        Intent::Window(target, TabAction::CloseOthers),
        &mut rune::Tx::default(),
    );
    assert!(ws.panel.is_none(), "the other tab runs nothing");

    // With a program in "b", the question comes back.
    let (mut ws, _rx) = two_tabs();
    all_at_prompts(&mut ws);
    ws.settings.interface.close_confirm = CloseConfirm::AskIfRunning;
    process(&mut ws, "block:b1", "zsh", Some("npm"));
    let target = ws.current_tab("a").expect("a tab");
    ws.perform(
        Intent::Window(target, TabAction::CloseOthers),
        &mut rune::Tx::default(),
    );
    assert_eq!(ws.panel.as_ref().unwrap().title, "Close the other tab?");
}
