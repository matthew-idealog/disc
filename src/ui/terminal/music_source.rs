//! One browsing interface over the two kinds of music source, chosen by alias.

use super::AppState;
use crate::qobuz::{self, catalog::{track_result, QobuzCatalog}};
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem, SubsonicClient};
use anyhow::{bail, Result};

pub(super) enum MusicSource {
    Subsonic(SubsonicClient),
    Qobuz(QobuzCatalog),
}

impl AppState {
    pub(super) fn music_source(&self, alias: &str) -> Result<MusicSource> {
        if !qobuz::is_qobuz_alias(alias) {
            return Ok(MusicSource::Subsonic(self.target_client(Some(alias))?));
        }
        Ok(MusicSource::Qobuz(QobuzCatalog::new(self.qobuz_config()?)))
    }

    pub(super) fn qobuz_config(&self) -> Result<crate::config::model::QobuzConfig> {
        self.config
            .qobuz
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Qobuz is not set up. Quit and run 'disc qobuz-login'."))
    }
}

// Qobuz genre results are never produced, so those arms only report it.
impl MusicSource {
    pub(super) fn alias(&self) -> &str {
        match self {
            Self::Subsonic(client) => client.alias(),
            Self::Qobuz(_) => qobuz::ALIAS,
        }
    }

    /// Returns `Ok(false)` for kinds that cannot be starred.
    pub(super) async fn set_starred(&self, kind: ResultKind, id: &str, starred: bool) -> Result<bool> {
        let client = match self {
            Self::Qobuz(catalog) => return catalog.set_favourite(kind, id, starred).await,
            Self::Subsonic(client) => client,
        };
        match (kind, starred) {
            (ResultKind::Track, true) => client.star_track(id).await?,
            (ResultKind::Track, false) => client.unstar_track(id).await?,
            (ResultKind::Album, true) => client.star_album(id).await?,
            (ResultKind::Album, false) => client.unstar_album(id).await?,
            (ResultKind::Artist, true) => client.star_artist(id).await?,
            (ResultKind::Artist, false) => client.unstar_artist(id).await?,
            (ResultKind::Playlist | ResultKind::Genre | ResultKind::Section, _) => return Ok(false),
        }
        Ok(true)
    }

    pub(super) async fn get_track_by_id(&self, id: &str) -> Result<QueueTrack> {
        match self {
            Self::Subsonic(client) => client.get_track_by_id(id).await,
            Self::Qobuz(catalog) => catalog.track(id).await,
        }
    }

    pub(super) async fn get_album_tracks(&self, id: &str) -> Result<Vec<SearchResultItem>> {
        match self {
            Self::Subsonic(client) => client.get_album_tracks(id).await,
            Self::Qobuz(catalog) => Ok(catalog.album_tracks(id).await?.iter().map(track_result).collect()),
        }
    }

    pub(super) async fn get_album_queue_tracks(&self, id: &str) -> Result<Vec<QueueTrack>> {
        match self {
            Self::Subsonic(client) => client.get_album_queue_tracks(id).await,
            Self::Qobuz(catalog) => catalog.album_tracks(id).await,
        }
    }

    pub(super) async fn get_artist_albums(&self, id: &str) -> Result<Vec<SearchResultItem>> {
        match self {
            Self::Subsonic(client) => client.get_artist_albums(id).await,
            Self::Qobuz(catalog) => catalog.artist_albums(id).await,
        }
    }

    pub(super) async fn get_artist_queue_tracks(&self, id: &str) -> Result<Vec<QueueTrack>> {
        match self {
            Self::Subsonic(client) => client.get_artist_queue_tracks(id).await,
            Self::Qobuz(catalog) => catalog.artist_tracks(id).await,
        }
    }

    pub(super) async fn get_genre_albums(&self, genre: &str) -> Result<Vec<SearchResultItem>> {
        match self {
            Self::Subsonic(client) => client.get_genre_albums(genre).await,
            Self::Qobuz(_) => bail!("Qobuz genre browsing is not supported yet."),
        }
    }

    pub(super) async fn get_genre_queue_tracks(&self, genre: &str) -> Result<Vec<QueueTrack>> {
        match self {
            Self::Subsonic(client) => client.get_genre_queue_tracks(genre).await,
            Self::Qobuz(_) => bail!("Qobuz genre browsing is not supported yet."),
        }
    }

    pub(super) async fn get_playlist_tracks(&self, id: &str) -> Result<Vec<SearchResultItem>> {
        match self {
            Self::Subsonic(client) => client.get_playlist_tracks(id).await,
            Self::Qobuz(catalog) => Ok(catalog.playlist_tracks(id).await?.iter().map(track_result).collect()),
        }
    }

    pub(super) async fn get_playlist_queue_tracks(&self, id: &str) -> Result<Vec<QueueTrack>> {
        match self {
            Self::Subsonic(client) => client.get_playlist_queue_tracks(id).await,
            Self::Qobuz(catalog) => catalog.playlist_tracks(id).await,
        }
    }
}
