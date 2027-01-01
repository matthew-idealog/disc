//! Qobuz catalogue search and browsing, mapped onto DISC's result and queue types.

use super::{api, ALIAS};
use crate::audio_quality::AudioQuality;
use crate::config::model::QobuzConfig;
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem};
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::time::Duration;

const SEARCH_LIMIT: usize = 50;
const PAGE_SIZE: usize = 500;
/// Upper bound on tracks per album and albums per artist.
const BROWSE_LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    All,
    Albums,
    Artists,
    Tracks,
}

/// Splits `al <query>` and friends. `None` for commands Qobuz does not support.
pub fn parse_search(command: &str) -> Option<(SearchKind, String)> {
    let (verb, query) = command.trim().split_once(' ')?;
    let kind = match verb.to_ascii_lowercase().as_str() {
        "s" | "search" => SearchKind::All,
        "al" | "album" | "albums" => SearchKind::Albums,
        "ar" | "art" | "artist" | "artists" => SearchKind::Artists,
        "tr" | "track" | "tracks" | "song" | "songs" => SearchKind::Tracks,
        _ => return None,
    };
    // Qobuz search has no wildcard syntax.
    let query = query.replace(['*', '?'], " ").trim().to_string();
    (!query.is_empty()).then_some((kind, query))
}

#[derive(Clone)]
pub struct QobuzCatalog {
    config: QobuzConfig,
    http: reqwest::Client,
}

impl QobuzCatalog {
    pub fn new(config: QobuzConfig) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(api::USER_AGENT)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { config, http }
    }

    pub(super) async fn get(&self, endpoint: &str, query: &[(&str, &str)]) -> Result<Value> {
        let url = format!("{}/{}", api::BASE_URL, endpoint);
        self.send(endpoint, self.http.get(url).query(query)).await
    }

    pub(super) async fn post(&self, endpoint: &str, form: &[(&str, &str)]) -> Result<Value> {
        let url = format!("{}/{}", api::BASE_URL, endpoint);
        self.send(endpoint, self.http.post(url).form(form)).await
    }

    async fn send(&self, endpoint: &str, request: reqwest::RequestBuilder) -> Result<Value> {
        let response = request
            .header(api::APP_ID_HEADER, &self.config.app_id)
            .header(api::TOKEN_HEADER, &self.config.user_auth_token)
            .send()
            .await
            .context("Could not reach Qobuz")?;
        let status = response.status();
        if status.as_u16() == 401 {
            return Err(anyhow!("Qobuz auth token expired or invalid. Run 'disc qobuz-login' again."));
        }
        if !status.is_success() {
            return Err(anyhow!("Qobuz {} failed with HTTP {}", endpoint, status));
        }
        response.json().await.context("Qobuz returned invalid JSON")
    }

    /// Follows the offset paging of the list found at `body[key]`.
    pub(super) async fn all_pages(&self, endpoint: &str, query: &[(&str, &str)], key: &str) -> Result<Vec<Value>> {
        let limit = PAGE_SIZE.to_string();
        let mut out = Vec::new();
        loop {
            let offset = out.len().to_string();
            let mut params = query.to_vec();
            params.extend([("limit", limit.as_str()), ("offset", offset.as_str())]);
            let body = self.get(endpoint, &params).await?;
            let page = items(&body, key);
            let last = page.is_empty();
            out.extend(page);
            if last || out.len() as u64 >= body[key]["total"].as_u64().unwrap_or(0) {
                return Ok(out);
            }
        }
    }

    pub async fn search(&self, kind: SearchKind, query: &str) -> Result<Vec<SearchResultItem>> {
        let limit = SEARCH_LIMIT.to_string();
        let params = [("query", query), ("limit", limit.as_str())];
        let mut out = Vec::new();
        if matches!(kind, SearchKind::All | SearchKind::Artists) {
            let body = self.get("artist/search", &params).await?;
            out.extend(items(&body, "artists").iter().map(artist_result));
        }
        if matches!(kind, SearchKind::All | SearchKind::Albums) {
            let body = self.get("album/search", &params).await?;
            out.extend(items(&body, "albums").iter().map(album_result));
        }
        if matches!(kind, SearchKind::All | SearchKind::Tracks) {
            let body = self.get("track/search", &params).await?;
            out.extend(items(&body, "tracks").iter().map(|track| track_result(&queue_track(track, None))));
        }
        Ok(out)
    }

    pub async fn track(&self, track_id: &str) -> Result<QueueTrack> {
        let body = self.get("track/get", &[("track_id", track_id)]).await?;
        Ok(queue_track(&body, None))
    }

    pub async fn album_tracks(&self, album_id: &str) -> Result<Vec<QueueTrack>> {
        let limit = BROWSE_LIMIT.to_string();
        let album = self
            .get("album/get", &[("album_id", album_id), ("limit", limit.as_str())])
            .await?;
        Ok(items(&album, "tracks")
            .iter()
            .map(|track| queue_track(track, Some(&album)))
            .collect())
    }

    pub async fn artist_albums(&self, artist_id: &str) -> Result<Vec<SearchResultItem>> {
        let limit = BROWSE_LIMIT.to_string();
        let params = [("artist_id", artist_id), ("extra", "albums"), ("limit", limit.as_str())];
        let body = self.get("artist/get", &params).await?;
        Ok(items(&body, "albums").iter().map(album_result).collect())
    }

    pub async fn artist_tracks(&self, artist_id: &str) -> Result<Vec<QueueTrack>> {
        let mut out = Vec::new();
        for album in self.artist_albums(artist_id).await? {
            if let Some(id) = album.target_id {
                out.extend(self.album_tracks(&id).await?);
            }
        }
        Ok(out)
    }
}

pub fn track_result(track: &QueueTrack) -> SearchResultItem {
    let item = result(
        ResultKind::Track,
        track.title.clone(),
        format!("{} • {}", track.artist, track.album),
        Some(track.id.clone()),
    );
    SearchResultItem { quality: track.quality(), ..item }
}

pub(super) fn album_result(album: &Value) -> SearchResultItem {
    let item = result(
        ResultKind::Album,
        full_title(album),
        text(&album["artist"]["name"]),
        id_of(album),
    );
    // The best on offer; what is delivered depends on `qb quality`.
    let (bit_depth, sample_rate_hz) = best_resolution(album);
    let format = bit_depth.map(|_| "flac".to_string());
    SearchResultItem { quality: AudioQuality { format, bit_depth, sample_rate_hz, bit_rate_kbps: None }, ..item }
}

/// Bit depth and sample rate in Hz.
fn best_resolution(item: &Value) -> (Option<u64>, Option<u64>) {
    let hz = item["maximum_sampling_rate"].as_f64().map(|khz| (khz * 1000.0).round() as u64);
    (item["maximum_bit_depth"].as_u64(), hz)
}

pub(super) fn artist_result(artist: &Value) -> SearchResultItem {
    result(ResultKind::Artist, text(&artist["name"]), "artist".to_string(), id_of(artist))
}

pub(super) fn result(kind: ResultKind, title: String, subtitle: String, target_id: Option<String>) -> SearchResultItem {
    SearchResultItem {
        kind,
        title,
        subtitle,
        server_alias: ALIAS.to_string(),
        playable: true,
        target_id,
        quality: AudioQuality::default(),
    }
}

/// `parent` is the album for `album/get` rows, which carry no album object of their own.
pub(super) fn queue_track(track: &Value, parent: Option<&Value>) -> QueueTrack {
    let album = parent.unwrap_or(&track["album"]);
    let artist = track["performer"]["name"]
        .as_str()
        .or_else(|| album["artist"]["name"].as_str())
        .unwrap_or("Unknown artist");
    let (bit_depth, sample_rate_hz) = best_resolution(track);
    QueueTrack {
        id: id_of(track).unwrap_or_default(),
        title: full_title(track),
        artist: artist.to_string(),
        album: full_title(album),
        server_alias: ALIAS.to_string(),
        // File type is chosen at play time, so none is recorded here.
        suffix: None,
        content_type: None,
        duration_seconds: track["duration"].as_u64(),
        track_number: track["track_number"].as_u64(),
        year: album["release_date_original"]
            .as_str()
            .and_then(|date| date.get(..4))
            .and_then(|year| year.parse().ok()),
        genre: album["genre"]["name"].as_str().map(str::to_string),
        bit_rate_kbps: None,
        bit_depth,
        sample_rate_hz,
    }
}

pub(super) fn items(body: &Value, key: &str) -> Vec<Value> {
    body[key]["items"].as_array().cloned().unwrap_or_default()
}

/// Track and artist ids are numbers; album ids are strings.
pub(super) fn id_of(value: &Value) -> Option<String> {
    match &value["id"] {
        Value::String(id) => Some(id.clone()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    }
}

pub(super) fn text(value: &Value) -> String {
    value.as_str().unwrap_or("Unknown").to_string()
}

fn full_title(value: &Value) -> String {
    let title = text(&value["title"]);
    match value["version"].as_str().filter(|version| !version.is_empty()) {
        Some(version) => format!("{} ({})", title, version),
        None => title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn album_rows_take_album_fields_from_the_parent() {
        let album = json!({"title": "Kind of Blue", "release_date_original": "1959-08-17",
            "artist": {"name": "Miles Davis"}, "genre": {"name": "Jazz"}});
        let track = queue_track(&json!({"id": 42, "title": "So What", "duration": 545}), Some(&album));
        assert_eq!(track.id, "42");
        assert_eq!(track.artist, "Miles Davis");
        assert_eq!(track.album, "Kind of Blue");
        assert_eq!(track.year, Some(1959));
        assert_eq!(track.server_alias, ALIAS);
    }

    #[test]
    fn parses_supported_searches_only() {
        assert_eq!(parse_search("al blue*"), Some((SearchKind::Albums, "blue".to_string())));
        assert_eq!(parse_search("rec 20"), None);
        assert_eq!(parse_search("s"), None);
    }

    #[test]
    fn results_carry_the_best_resolution() {
        let hires = json!({"id": 1, "title": "T", "maximum_bit_depth": 24, "maximum_sampling_rate": 44.1});
        assert_eq!(album_result(&hires).quality.short().unwrap(), "FLAC 24/44.1");
        assert_eq!(track_result(&queue_track(&hires, None)).quality.short().unwrap(), "FLAC 24/44.1");
        assert_eq!(album_result(&json!({"id": 1, "title": "T"})).quality.short(), None);
    }
}
