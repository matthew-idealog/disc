//! Moving to the next queue item when the current one finishes or cannot be streamed.

use super::{
    next_queue_index_for_advance, play_queue_index, shuffle_queue_for_repeat_all, AppState, RepeatMode,
};
use crate::playback::engine::PlaybackEngine;
use anyhow::Result;

/// Stops a run of unavailable tracks from turning into a long burst of requests.
const MAX_CONSECUTIVE_SKIPS: usize = 10;

pub(super) fn advance_after_finish(app: &mut AppState, engine: &PlaybackEngine) -> Result<()> {
    if app.repeat_mode == RepeatMode::One {
        let replay_index = app.current_queue_index.unwrap_or(0);
        if replay_index < app.queue.len() {
            app.push_message("Repeat one: restarting current track.".to_string());
            return play_queue_index(app, replay_index);
        }
    } else if let Some(next_index) = next_queue_index_for_advance(app) {
        return play_queue_index(app, next_index);
    } else if app.repeat_mode == RepeatMode::All && !app.queue.is_empty() {
        let restart_index = shuffle_queue_for_repeat_all(app).unwrap_or(0);
        app.push_message("Repeat all: restarting queue.".to_string());
        return play_queue_index(app, restart_index);
    }
    engine.stop();
    app.paused_selection_pending = false;
    app.push_message("End of queue.".to_string());
    Ok(())
}

pub(super) fn skip_unavailable(app: &mut AppState, engine: &PlaybackEngine, reason: &str) -> Result<()> {
    app.push_message(format!("Skipped unavailable track. {}", reason));
    app.unavailable_skips += 1;
    let limit = app.queue.len().min(MAX_CONSECUTIVE_SKIPS);
    if app.repeat_mode == RepeatMode::One || app.unavailable_skips >= limit {
        app.unavailable_skips = 0;
        engine.stop();
        app.push_message("Playback stopped: no playable track found.".to_string());
        return Ok(());
    }
    advance_after_finish(app, engine)
}
