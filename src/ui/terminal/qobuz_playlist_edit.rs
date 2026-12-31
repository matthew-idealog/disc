//! Adding tracks to and removing tracks from Qobuz playlists.

use super::{
    collect_playlist_add_tracks, parse_queue_number_list, split_playlist_add_target_and_items, AppState,
};
use crate::qobuz::{self, catalog::QobuzCatalog};
use crate::subsonic::client::{ResultKind, SearchResultItem};
use anyhow::{Context, Result};

/// Returns `Ok(false)` if `target` is not a Qobuz playlist, leaving it to the Subsonic path.
pub(super) async fn handle_qobuz_playlist_add(
    app: &mut AppState,
    explicit_server: Option<&str>,
    target: &str,
    item_args: Option<&str>,
) -> Result<bool> {
    let listed = listed_playlist(app, target);
    let asked_for_qobuz = match explicit_server {
        Some(alias) => qobuz::is_qobuz_alias(alias),
        None => listed.is_some(),
    };
    if !asked_for_qobuz {
        return Ok(false);
    }

    let catalog = QobuzCatalog::new(app.qobuz_config()?);
    let Some(playlist) = resolve_playlist(app, &catalog, target, listed).await? else {
        return Ok(true);
    };

    let tracks = match item_args {
        Some(items) => collect_playlist_add_tracks(app, items).await?,
        None => app.queue.clone(),
    };
    let ids: Vec<String> = tracks
        .iter()
        .filter(|track| qobuz::is_qobuz_alias(&track.server_alias))
        .map(|track| track.id.clone())
        .collect();
    let skipped = tracks.len() - ids.len();
    if ids.is_empty() {
        app.push_message("No Qobuz tracks to add to the playlist.".to_string());
        return Ok(true);
    }

    let id = playlist.target_id.unwrap_or_default();
    catalog.add_to_playlist(&id, &ids).await.with_context(|| {
        format!("Could not add to '{}' (you can only add to playlists you own)", playlist.title)
    })?;
    app.push_message(format!("Added {} track(s) to Qobuz playlist '{}'.", ids.len(), playlist.title));
    if skipped > 0 {
        app.push_message(format!("Skipped {} track(s) that are not from Qobuz.", skipped));
    }
    Ok(true)
}

/// A Qobuz playlist row in the current results, if `target` is its number.
fn listed_playlist(app: &AppState, target: &str) -> Option<SearchResultItem> {
    let index = target.trim().parse::<usize>().ok()?.checked_sub(1)?;
    app.results
        .as_ref()?
        .items
        .get(index)
        .filter(|item| item.kind == ResultKind::Playlist && qobuz::is_qobuz_alias(&item.server_alias))
        .cloned()
}

/// Reports why and returns `None` if `target` names no single playlist.
async fn resolve_playlist(
    app: &mut AppState,
    catalog: &QobuzCatalog,
    target: &str,
    listed: Option<SearchResultItem>,
) -> Result<Option<SearchResultItem>> {
    if listed.is_some() {
        return Ok(listed);
    }
    let target = target.trim();
    Ok(match find_playlist(catalog.playlists().await?, target, target.parse().ok()) {
        Ok(playlist) => Some(playlist),
        Err(message) => {
            app.push_message(message);
            None
        }
    })
}

/// A removal waiting for the user's yes.
pub(super) struct PendingRemoval {
    playlist_id: String,
    playlist_name: String,
    entry_ids: Vec<String>,
}

const LISTED_IN_CONFIRMATION: usize = 20;

/// Shows what would be removed; nothing changes until the user confirms.
pub(super) async fn request_playlist_removal(
    app: &mut AppState,
    explicit_server: Option<&str>,
    args: &str,
) -> Result<()> {
    let usage = "Usage: qb pl remove <name|number> <track numbers>. Track numbers are the ones shown by x<n>.";
    let (target, items) = split_playlist_add_target_and_items(args.trim());
    let listed = listed_playlist(app, &target);
    let is_qobuz = explicit_server.map_or(listed.is_some(), qobuz::is_qobuz_alias);
    if !is_qobuz {
        app.push_message(format!("Removing tracks is only supported for Qobuz playlists. {}", usage));
        return Ok(());
    }
    let Some(items) = items else {
        app.push_message(usage.to_string());
        return Ok(());
    };
    let mut positions = parse_queue_number_list(&items, "pl remove")?;
    positions.sort_unstable();

    let catalog = QobuzCatalog::new(app.qobuz_config()?);
    let Some(playlist) = resolve_playlist(app, &catalog, &target, listed).await? else {
        return Ok(());
    };
    let playlist_id = playlist.target_id.unwrap_or_default();
    let entries = catalog.playlist_entries(&playlist_id).await?;

    let mut entry_ids = Vec::new();
    let mut lines = Vec::new();
    for position in positions {
        let Some(entry) = entries.get(position) else {
            app.push_message(format!(
                "'{}' has {} tracks, so there is no track {}. Nothing removed.",
                playlist.title,
                entries.len(),
                position + 1
            ));
            return Ok(());
        };
        let entry_id = entry.entry_id.clone().context("Qobuz did not give this playlist entry an id")?;
        entry_ids.push(entry_id);
        lines.push(format!("  {}. {} — {}", position + 1, entry.track.title, entry.track.artist));
    }

    app.push_message(format!("Remove {} track(s) from Qobuz playlist '{}':", entry_ids.len(), playlist.title));
    let hidden = lines.len().saturating_sub(LISTED_IN_CONFIRMATION);
    for line in lines.into_iter().take(LISTED_IN_CONFIRMATION) {
        app.push_message(line);
    }
    if hidden > 0 {
        app.push_message(format!("  ...and {} more.", hidden));
    }
    app.push_message("Type yes to remove them. Anything else cancels.".to_string());
    app.pending_playlist_removal =
        Some(PendingRemoval { playlist_id, playlist_name: playlist.title, entry_ids });
    Ok(())
}

/// Returns `Ok(false)` if `command` was not an answer, so it still runs after cancelling.
pub(super) async fn answer_playlist_removal(
    app: &mut AppState,
    pending: PendingRemoval,
    command: &str,
) -> Result<bool> {
    let yes = command.eq_ignore_ascii_case("yes") || command.eq_ignore_ascii_case("y");
    if !yes {
        app.push_message(format!("Nothing removed from '{}'.", pending.playlist_name));
        return Ok(command.eq_ignore_ascii_case("no") || command.eq_ignore_ascii_case("n"));
    }
    let catalog = QobuzCatalog::new(app.qobuz_config()?);
    catalog.remove_from_playlist(&pending.playlist_id, &pending.entry_ids).await.with_context(|| {
        format!("Could not remove from '{}' (you can only edit playlists you own)", pending.playlist_name)
    })?;
    app.push_message(format!(
        "Removed {} track(s) from '{}'. View the playlist again to see the new numbering.",
        pending.entry_ids.len(),
        pending.playlist_name
    ));
    Ok(true)
}

/// Finds a playlist by 1-based list position or exact name.
fn find_playlist(
    playlists: Vec<SearchResultItem>,
    target: &str,
    number: Option<usize>,
) -> std::result::Result<SearchResultItem, String> {
    if let Some(number) = number {
        return number
            .checked_sub(1)
            .and_then(|index| playlists.into_iter().nth(index))
            .ok_or_else(|| format!("No Qobuz playlist number {}.", number));
    }
    let mut matches: Vec<_> =
        playlists.into_iter().filter(|item| item.title.eq_ignore_ascii_case(target)).collect();
    match matches.len() {
        1 => Ok(matches.remove(0)),
        0 => Err(format!("No Qobuz playlist named '{}'. List them with 'qb pls'.", target)),
        _ => Err(format!("Several Qobuz playlists are named '{}'. Use its number from 'qb pls'.", target)),
    }
}
