//! Wire format of the unofficial Qobuz REST API: endpoints, headers and request signing.

use std::time::{SystemTime, UNIX_EPOCH};

pub const BASE_URL: &str = "https://www.qobuz.com/api.json/0.2";
pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";
pub const APP_ID_HEADER: &str = "X-App-Id";
pub const TOKEN_HEADER: &str = "X-User-Auth-Token";

/// Query parameters for a signed `track/getFileUrl` streaming request.
pub fn file_url_query(track_id: &str, format_id: u8, secret: &str) -> Vec<(&'static str, String)> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    vec![
        ("request_ts", timestamp.to_string()),
        ("request_sig", file_url_signature(track_id, format_id, timestamp, secret)),
        ("track_id", track_id.to_string()),
        ("format_id", format_id.to_string()),
        ("intent", "stream".to_string()),
    ]
}

fn file_url_signature(track_id: &str, format_id: u8, timestamp: u64, secret: &str) -> String {
    let payload = format!(
        "trackgetFileUrlformat_id{}intentstreamtrack_id{}{}{}",
        format_id, track_id, timestamp, secret
    );
    format!("{:x}", md5::compute(payload))
}

#[cfg(test)]
mod tests {
    use super::file_url_signature;

    #[test]
    fn signature_hashes_the_documented_string() {
        let expected = format!(
            "{:x}",
            md5::compute("trackgetFileUrlformat_id27intentstreamtrack_id1231700000000s3cret")
        );
        assert_eq!(file_url_signature("123", 27, 1_700_000_000, "s3cret"), expected);
    }
}
