//! `playlist-add` when the target is a Qobuz playlist.

use super::{collect_playlist_add_tracks, AppState};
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
    let target = target.trim();
    let number = target.parse::<usize>().ok();
    let listed = number
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| app.results.as_ref()?.items.get(index))
        .filter(|item| item.kind == ResultKind::Playlist)
        .filter(|item| qobuz::is_qobuz_alias(&item.server_alias))
        .cloned();
    let asked_for_qobuz = match explicit_server {
        Some(alias) => qobuz::is_qobuz_alias(alias),
        None => listed.is_some(),
    };
    if !asked_for_qobuz {
        return Ok(false);
    }

    let catalog = QobuzCatalog::new(app.qobuz_config()?);
    let playlist = match listed {
        Some(playlist) => playlist,
        None => match find_playlist(catalog.playlists().await?, target, number) {
            Ok(playlist) => playlist,
            Err(message) => {
                app.push_message(message);
                return Ok(true);
            }
        },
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
