//! `qb status`, `qb quality` and `help qobuz`.

use super::AppState;
use crate::config::model::QobuzQuality;
use crate::qobuz::{self, stream::delivered_format};
use anyhow::Result;

/// Returns `Ok(false)` if `command` is not one of these, so searches fall through.
pub(super) fn handle_qobuz_command(app: &mut AppState, command: &str) -> Result<bool> {
    let words: Vec<&str> = command.split_whitespace().collect();
    match words.as_slice() {
        [help, topic] if help.eq_ignore_ascii_case("help") && qobuz::is_qobuz_alias(topic) => show_help(app),
        [prefix] if qobuz::is_qobuz_alias(prefix) => show_help(app),
        [prefix, verb] if qobuz::is_qobuz_alias(prefix) && verb.eq_ignore_ascii_case("status") => show_status(app)?,
        [prefix, verb] if qobuz::is_qobuz_alias(prefix) && verb.eq_ignore_ascii_case("quality") => show_status(app)?,
        [prefix, verb, value] if qobuz::is_qobuz_alias(prefix) && verb.eq_ignore_ascii_case("quality") => {
            set_quality(app, value)?
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn show_help(app: &mut AppState) {
    app.push_message("Qobuz (experimental). Set up from the shell: disc qobuz-login (disc qobuz-logout removes it).".to_string());
    app.push_message("  qb s <query>, qb al <query>, qb ar <query>, qb tr <query>. 'all s <query>' includes Qobuz.".to_string());
    app.push_message("  Play, add, explore, queues and restore-session work as for Subsonic. Downloads do not.".to_string());
    app.push_message("  qb starred lists your Qobuz favourites; star/unstar adds and removes them.".to_string());
    app.push_message("  qb playlists (or qb pl <name>) lists your own and followed playlists.".to_string());
    app.push_message("  qb pa <name|number> [items] adds the queue (or items) to a playlist you own.".to_string());
    app.push_message("  qb pl remove <name|number> <track numbers> removes tracks after you type yes. Other edits are not supported.".to_string());
    app.push_message("  qb status; qb quality auto|mp3|cd|96|192. Output is 16-bit, so 24-bit streams are reduced.".to_string());
}

fn show_status(app: &mut AppState) -> Result<()> {
    let quality = app.qobuz_config()?.quality;
    app.push_message(format!("Qobuz configured. Maximum quality: {}.", quality.label()));
    let current = app.current_queue_index.and_then(|index| app.queue.get(index));
    if let Some(track) = current.filter(|track| qobuz::is_qobuz_alias(&track.server_alias)) {
        if let Some(format) = delivered_format(&track.id) {
            let note = format!("Current track: Qobuz delivered {}; DISC outputs 16-bit.", format);
            app.push_message(note);
        }
    }
    Ok(())
}

fn set_quality(app: &mut AppState, value: &str) -> Result<()> {
    let Some(quality) = QobuzQuality::parse(value) else {
        app.push_message("Usage: qb quality auto|mp3|cd|96|192".to_string());
        return Ok(());
    };
    let mut config = app.qobuz_config()?;
    config.quality = quality;
    app.config.qobuz = Some(config);
    app.persist_config()?;
    app.push_message(format!("Qobuz maximum quality: {}. Applies from the next track fetched.", quality.label()));
    Ok(())
}
