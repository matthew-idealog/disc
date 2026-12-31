//! The list-producing commands Qobuz supports: search, favourites and playlists.

use super::{filter_cached_items, is_starred_command};
use crate::qobuz::catalog::{parse_search, QobuzCatalog, SearchKind};
use crate::subsonic::client::SearchResultItem;
use anyhow::Result;

pub(super) enum QobuzBrowse {
    Search(SearchKind, String),
    Favourites,
    /// Name filter; empty lists every playlist.
    Playlists(String),
}

/// `None` for commands Qobuz does not support.
pub(super) fn parse_browse(command: &str) -> Option<QobuzBrowse> {
    let command = command.trim();
    if is_starred_command(command) {
        return Some(QobuzBrowse::Favourites);
    }
    let (verb, rest) = command.split_once(' ').unwrap_or((command, ""));
    let rest = rest.trim();
    if ["playlists", "playlist", "pls", "pl"].iter().any(|word| verb.eq_ignore_ascii_case(word)) {
        // These words after `pl` edit playlists, which is not supported for Qobuz.
        let first = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let edits = matches!(first.as_str(), "save" | "update" | "add" | "add-to" | "remove" | "delete" | "rename");
        return (!edits).then(|| QobuzBrowse::Playlists(rest.to_string()));
    }
    parse_search(command).map(|(kind, query)| QobuzBrowse::Search(kind, query))
}

/// Returns the results title and rows.
pub(super) async fn run_browse(catalog: &QobuzCatalog, request: QobuzBrowse) -> Result<(String, Vec<SearchResultItem>)> {
    Ok(match request {
        QobuzBrowse::Search(kind, query) => {
            (format!("Qobuz search: {}", query), catalog.search(kind, &query).await?)
        }
        QobuzBrowse::Favourites => ("Qobuz favourites".to_string(), catalog.favourites().await?),
        QobuzBrowse::Playlists(filter) => {
            let playlists = catalog.playlists().await?;
            if filter.is_empty() {
                ("Qobuz playlists".to_string(), playlists)
            } else {
                let title = format!("Qobuz playlist results for '{}'", filter);
                (title, filter_cached_items(playlists, &filter, 500))
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_commands_list_and_filter_but_do_not_edit() {
        assert!(matches!(parse_browse("pls"), Some(QobuzBrowse::Playlists(f)) if f.is_empty()));
        assert!(matches!(parse_browse("pl late night"), Some(QobuzBrowse::Playlists(f)) if f == "late night"));
        assert!(parse_browse("pl delete 3").is_none());
        assert!(matches!(parse_browse("favs"), Some(QobuzBrowse::Favourites)));
    }
}
