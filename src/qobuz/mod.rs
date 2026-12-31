//! Experimental Qobuz support through the unofficial REST API.

pub mod catalog;
pub mod login;
pub mod stream;

mod api;
mod discovery;
mod favourites;
mod playlists;

/// `server_alias` carried by every Qobuz result and queue item.
pub const ALIAS: &str = "qobuz";

/// Whether a command prefix or alias names Qobuz.
pub fn is_qobuz_alias(value: &str) -> bool {
    value.eq_ignore_ascii_case(ALIAS) || value.eq_ignore_ascii_case("qb")
}
