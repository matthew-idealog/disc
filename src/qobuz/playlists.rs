//! The user's Qobuz playlists: listing own and followed ones, and adding tracks.

use super::catalog::{queue_track, result, text, id_of, QobuzCatalog};
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem};
use anyhow::Result;
use serde_json::Value;

/// Qobuz documents no per-call maximum, so additions are sent in small batches.
const ADD_BATCH: usize = 50;

impl QobuzCatalog {
    pub async fn playlists(&self) -> Result<Vec<SearchResultItem>> {
        let playlists = self.all_pages("playlist/getUserPlaylists", &[], "playlists").await?;
        Ok(playlists.iter().map(playlist_result).collect())
    }

    pub async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<QueueTrack>> {
        let params = [("playlist_id", playlist_id), ("extra", "tracks")];
        let tracks = self.all_pages("playlist/get", &params, "tracks").await?;
        Ok(tracks.iter().map(|track| queue_track(track, None)).collect())
    }

    pub async fn add_to_playlist(&self, playlist_id: &str, track_ids: &[String]) -> Result<()> {
        for batch in track_ids.chunks(ADD_BATCH) {
            let ids = batch.join(",");
            let form = [("playlist_id", playlist_id), ("track_ids", ids.as_str())];
            self.post("playlist/addTracks", &form).await?;
        }
        Ok(())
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
}
