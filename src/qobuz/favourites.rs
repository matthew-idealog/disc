//! The user's Qobuz favourites: listing, adding and removing.

use super::catalog::{album_result, artist_result, items, queue_track, track_result, QobuzCatalog};
use crate::subsonic::client::{ResultKind, SearchResultItem};
use anyhow::Result;
use serde_json::Value;

const PAGE_SIZE: usize = 500;

impl QobuzCatalog {
    /// Artists, then albums, then tracks, matching the order of Subsonic's starred view.
    pub async fn favourites(&self) -> Result<Vec<SearchResultItem>> {
        let mut out = Vec::new();
        for key in ["artists", "albums", "tracks"] {
            let mut offset = 0;
            loop {
                let (limit, from) = (PAGE_SIZE.to_string(), offset.to_string());
                let params = [("type", key), ("limit", limit.as_str()), ("offset", from.as_str())];
                let body = self.get("favorite/getUserFavorites", &params).await?;
                let page = items(&body, key);
                offset += page.len();
                out.extend(page.iter().map(|item| favourite_result(key, item)));
                if page.is_empty() || offset as u64 >= body[key]["total"].as_u64().unwrap_or(0) {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Returns `Ok(false)` for kinds that Qobuz cannot favourite.
    pub async fn set_favourite(&self, kind: ResultKind, id: &str, favourite: bool) -> Result<bool> {
        let Some(field) = id_field(kind) else {
            return Ok(false);
        };
        let endpoint = if favourite { "favorite/create" } else { "favorite/delete" };
        self.post(endpoint, &[(field, id)]).await?;
        Ok(true)
    }
}

fn favourite_result(key: &str, item: &Value) -> SearchResultItem {
    match key {
        "artists" => artist_result(item),
        "albums" => album_result(item),
        _ => track_result(&queue_track(item, None)),
    }
}

fn id_field(kind: ResultKind) -> Option<&'static str> {
    match kind {
        ResultKind::Track => Some("track_ids"),
        ResultKind::Album => Some("album_ids"),
        ResultKind::Artist => Some("artist_ids"),
        ResultKind::Playlist | ResultKind::Genre | ResultKind::Section => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_each_favourite_list_to_its_result_kind() {
        let artist = favourite_result("artists", &json!({"id": 1, "name": "Miles Davis"}));
        let album = favourite_result("albums", &json!({"id": "abc", "title": "Kind of Blue"}));
        let track = favourite_result("tracks", &json!({"id": 2, "title": "So What"}));
        assert_eq!(artist.kind, ResultKind::Artist);
        assert_eq!(album.kind, ResultKind::Album);
        assert_eq!(album.target_id.as_deref(), Some("abc"));
        assert_eq!(track.kind, ResultKind::Track);
        assert_eq!(id_field(ResultKind::Playlist), None);
    }
}
