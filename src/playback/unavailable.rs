//! Telling "this track cannot be streamed" apart from failures that would hit every track.

use std::fmt;

/// An error that is specific to one track, so the queue can skip past it.
#[derive(Debug)]
pub struct Unavailable(pub String);

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unavailable {}

/// Subsonic servers report errors with HTTP 200 and an XML or JSON body; code 70 is "not found".
pub fn subsonic_says_not_found(body: &str) -> bool {
    body.contains("code=\"70\"") || body.contains("\"code\":70")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_not_found_code_counts() {
        assert!(subsonic_says_not_found(r#"<error code="70" message="Song not found"/>"#));
        assert!(subsonic_says_not_found(r#"{"error":{"code":70}}"#));
        assert!(!subsonic_says_not_found(r#"<error code="40" message="Wrong username or password"/>"#));
    }
}
