//! When closing a tab, pane or session asks first (Settings → Interface → Ask before
//! closing): always, only while a terminal has a program of its own in front, or never.
//!
//! The decision is made from what the server already said about each terminal: its
//! foreground process chain and the shell the terminal started. A shell at its prompt is not
//! a program, so choosing "If a program is running" closes an idle tab at once. A terminal
//! this client has been told nothing about keeps the question, since it could be running
//! anything.
use super::workspace::Workspace;
use rex_rune::settings::interface::CloseConfirm;

impl Workspace {
    /// Whether closing `blocks` on `host` asks first. An empty list is a close whose panes
    /// this client has not read: it asks unless the person turned the question off.
    pub(super) fn close_asks(&self, host: usize, blocks: &[String]) -> bool {
        match self.settings.interface.close_confirm {
            CloseConfirm::Always => true,
            CloseConfirm::Never => false,
            CloseConfirm::AskIfRunning => {
                if blocks.is_empty() {
                    return true;
                }
                let model = &self.hosts[host].model;
                blocks
                    .iter()
                    .any(|block| !model.process_known(block) || model.running_program(block))
            }
        }
    }

    /// The blocks of `window` in `session` on `host`, as the cached view knows them.
    pub(super) fn window_blocks(&self, host: usize, session: &str, window: &str) -> Vec<String> {
        self.hosts
            .get(host)
            .and_then(|h| h.model.views.get(session))
            .and_then(|view| {
                view.windows
                    .iter()
                    .find(|w| w.window_id.as_deref() == Some(window))
            })
            .into_iter()
            .flat_map(|w| &w.layers)
            .flat_map(|layer| &layer.blocks)
            .filter_map(|b| b.block_id.clone())
            .collect()
    }

    /// Every block of `session` on `host`, in the cached view's order. Empty when this
    /// client has not read that session, which keeps the question under AskIfRunning.
    pub(super) fn session_blocks(&self, host: usize, session: &str) -> Vec<String> {
        self.hosts
            .get(host)
            .and_then(|h| h.model.views.get(session))
            .map(|view| {
                view.windows
                    .iter()
                    .flat_map(|w| &w.layers)
                    .flat_map(|layer| &layer.blocks)
                    .filter_map(|b| b.block_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}
