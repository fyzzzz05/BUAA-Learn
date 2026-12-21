//! Dispatches fetched material events to downstream clue refinement.
use super::*;

pub(super) fn listen(
    s: &Shared,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<crate::auth::MaterialEvent>,
) {
    let weak = Arc::downgrade(s);
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            let Some(state) = weak.upgrade() else { break };
            clues_service::refine_material(state, event.owner, event.lesson).await;
        }
    });
}
