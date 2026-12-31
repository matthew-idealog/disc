//! The user's Qobuz playlists: listing own and followed ones, and editing their tracks.

use super::catalog::{queue_track, result, text, id_of, QobuzCatalog};
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem};
use anyhow::Result;
use serde_json::Value;

/// Qobuz documents no per-call maximum, so edits are sent in small batches.
const EDIT_BATCH: usize = 50;

impl QobuzCatalog {
    pub async fn playlists(&self) -> Result<Vec<SearchResultItem>> {
        let playlists = self.all_pages("playlist/getUserPlaylists", &[], "playlists").await?;
        Ok(playlists.iter().map(playlist_result).collect())
    }

    pub async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<QueueTrack>> {
        Ok(self.playlist_entries(playlist_id).await?.into_iter().map(|entry| entry.track).collect())
    }

    pub async fn playlist_entries(&self, playlist_id: &str) -> Result<Vec<PlaylistEntry>> {
        let params = [("playlist_id", playlist_id), ("extra", "tracks")];
        let tracks = self.all_pages("playlist/get", &params, "tracks").await?;
        Ok(tracks.iter().map(playlist_entry).collect())
    }

    pub async fn remove_from_playlist(&self, playlist_id: &str, entry_ids: &[String]) -> Result<()> {
        for batch in entry_ids.chunks(EDIT_BATCH) {
            let ids = batch.join(",");
            let form = [("playlist_id", playlist_id), ("playlist_track_ids", ids.as_str())];
            self.post("playlist/deleteTracks", &form).await?;
        }
        Ok(())
    }

    pub async fn add_to_playlist(&self, playlist_id: &str, track_ids: &[String]) -> Result<()> {
        for batch in track_ids.chunks(EDIT_BATCH) {
            let ids = batch.join(",");
            let form = [("playlist_id", playlist_id), ("track_ids", ids.as_str())];
            self.post("playlist/addTracks", &form).await?;
        }
        Ok(())
    }
}

/// A track at one position in a playlist; removal is by `entry_id`, not by track id.
pub struct PlaylistEntry {
    pub entry_id: Option<String>,
    pub track: QueueTrack,
}

fn playlist_entry(track: &Value) -> PlaylistEntry {
    PlaylistEntry {
        entry_id: track["playlist_track_id"].as_u64().map(|id| id.to_string()),
        track: queue_track(track, None),
    }
}

fn playlist_result(playlist: &Value) -> SearchResultItem {
    let count = playlist["tracks_count"].as_u64().map(|count| format!("{} tracks • ", count));
    let subtitle = format!("{}{} • playlist", count.unwrap_or_default(), text(&playlist["owner"]["name"]));
    result(ResultKind::Playlist, text(&playlist["name"]), subtitle, id_of(playlist))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn playlist_rows_show_track_count_and_owner() {
        let row = playlist_result(&json!({"id": 7, "name": "Late night",
            "tracks_count": 12, "owner": {"name": "Qobuz"}}));
        assert_eq!(row.kind, ResultKind::Playlist);
        assert_eq!(row.target_id.as_deref(), Some("7"));
        assert_eq!(row.subtitle, "12 tracks • Qobuz • playlist");
    }

    #[test]
    fn playlist_entries_keep_their_own_id() {
        let entry = playlist_entry(&json!({"id": 5, "playlist_track_id": 900, "title": "So What"}));
        assert_eq!(entry.entry_id.as_deref(), Some("900"));
        assert_eq!(entry.track.id, "5");
    }
}
