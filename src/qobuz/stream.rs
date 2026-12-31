//! Fetches playable audio for a Qobuz track, stepping down in quality when needed.

use super::api;
use crate::config::model::{QobuzConfig, QobuzQuality};
use crate::playback::progressive::Download;
use crate::playback::unavailable::Unavailable;
use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait};
use reqwest::blocking::Client;
use rodio::Decoder;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Qobuz format ids, best first: FLAC 24/192, FLAC 24/96, FLAC 16/44.1, MP3 320.
const LADDER: [u8; 4] = [27, 7, 6, 5];

#[derive(Clone, Debug)]
pub struct QobuzStream {
    pub config: QobuzConfig,
    pub track_id: String,
}

/// What Qobuz actually delivered for a track fetched during this run.
pub fn delivered_format(track_id: &str) -> Option<String> {
    delivered().lock().ok()?.get(track_id).cloned()
}

fn delivered() -> &'static Mutex<HashMap<String, String>> {
    static DELIVERED: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    DELIVERED.get_or_init(Default::default)
}

/// Returns once enough has arrived to start playing, so quality can only step down
/// before playback begins. Blocking; runs on the playback or prefetch thread. The signed URL is short-lived,
/// so it is requested here, immediately before the download.
pub fn open(http: &Client, stream: &QobuzStream) -> Result<Download> {
    let mut last_error = None;
    for format_id in ladder(stream.config.quality, output_sample_rate()) {
        match fetch_format(http, stream, format_id) {
            Ok(download) => return Ok(download),
            // Retrying at a lower quality cannot fix credentials or a missing subscription.
            Err(Failure::Fatal(error)) => return Err(error),
            Err(Failure::TryLower(error)) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow!("Qobuz offered no playable format")))
}

enum Failure {
    Fatal(anyhow::Error),
    TryLower(anyhow::Error),
}

fn fetch_format(http: &Client, stream: &QobuzStream, format_id: u8) -> std::result::Result<Download, Failure> {
    let response = http
        .get(format!("{}/track/getFileUrl", api::BASE_URL))
        .header(reqwest::header::USER_AGENT, api::USER_AGENT)
        .header(api::APP_ID_HEADER, &stream.config.app_id)
        .header(api::TOKEN_HEADER, &stream.config.user_auth_token)
        .query(&api::file_url_query(&stream.track_id, format_id, &stream.config.app_secret))
        .send()
        .context("Could not reach Qobuz")
        .map_err(Failure::Fatal)?;
    let status = response.status();
    if status.as_u16() == 401 {
        return Err(Failure::Fatal(anyhow!("Qobuz auth token expired or invalid. Run 'disc qobuz-login' again.")));
    }
    if status.as_u16() == 404 {
        let gone = Unavailable("Qobuz no longer has this track".to_string());
        return Err(Failure::TryLower(gone.into()));
    }
    if !status.is_success() {
        return Err(Failure::TryLower(anyhow!("Qobuz stream request failed with HTTP {}", status)));
    }
    let info: Value = response
        .json()
        .context("Qobuz returned invalid JSON")
        .map_err(Failure::TryLower)?;
    // A missing URL can be specific to one format; a preview means the account cannot stream.
    let url = playable_url(&info).map_err(|error| match error.is::<Unavailable>() {
        true => Failure::TryLower(error),
        false => Failure::Fatal(error),
    })?;

    let download = start(http, url).map_err(Failure::TryLower)?;
    if let Err(error) = Decoder::new(download.reader()) {
        download.cancel();
        return Err(Failure::TryLower(anyhow!("Could not decode the Qobuz stream: {}", error)));
    }
    if let Ok(mut map) = delivered().lock() {
        map.insert(stream.track_id.clone(), describe(&info));
    }
    Ok(download)
}

fn start(http: &Client, url: &str) -> Result<Download> {
    // `without_url`: the signed stream URL must not end up in on-screen errors.
    let response = http
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|error| error.without_url())
        .context("Could not download the Qobuz stream")?;
    Download::from_response(response).map_err(|cause| anyhow!("Could not download the Qobuz stream: {}", cause))
}

fn playable_url(info: &Value) -> Result<&str> {
    if info.get("sample").and_then(Value::as_bool).unwrap_or(false) {
        bail!("Qobuz only offered a 30s preview. Check the subscription, or run 'disc qobuz-login' again.");
    }
    info.get("url").and_then(Value::as_str).ok_or_else(|| {
        let reason = "Qobuz returned no stream URL; the track may not be streamable in your region";
        Unavailable(reason.to_string()).into()
    })
}

fn describe(info: &Value) -> String {
    match (
        info.get("format_id").and_then(Value::as_u64),
        info.get("bit_depth").and_then(Value::as_u64),
        info.get("sampling_rate").and_then(Value::as_f64),
    ) {
        (Some(5), _, _) => "MP3 320 kbps".to_string(),
        (_, Some(bits), Some(khz)) => format!("FLAC {}-bit/{} kHz", bits, khz),
        _ => "unknown format".to_string(),
    }
}

/// `Auto` avoids downloading sample rates the output device would only resample away.
fn ladder(quality: QobuzQuality, output_rate: Option<u32>) -> Vec<u8> {
    let ceiling = match quality {
        QobuzQuality::Mp3 => 5,
        QobuzQuality::Cd => 6,
        QobuzQuality::Hires96 => 7,
        QobuzQuality::Hires192 => 27,
        QobuzQuality::Auto => match output_rate {
            Some(rate) if rate >= 176_400 => 27,
            Some(rate) if rate >= 88_200 => 7,
            _ => 6,
        },
    };
    let start = LADDER.iter().position(|id| *id == ceiling).unwrap_or(0);
    LADDER[start..].to_vec()
}

/// The rate playback actually runs at: rodio opens the device with its default config.
fn output_sample_rate() -> Option<u32> {
    let device = cpal::default_host().default_output_device()?;
    Some(device.default_output_config().ok()?.sample_rate().0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn auto_quality_follows_output_rate() {
        assert_eq!(ladder(QobuzQuality::Auto, Some(48_000)), vec![6, 5]);
        assert_eq!(ladder(QobuzQuality::Auto, Some(96_000)), vec![7, 6, 5]);
        assert_eq!(ladder(QobuzQuality::Auto, Some(192_000)), vec![27, 7, 6, 5]);
        assert_eq!(ladder(QobuzQuality::Auto, None), vec![6, 5]);
        assert_eq!(ladder(QobuzQuality::Mp3, Some(192_000)), vec![5]);
    }

    #[test]
    fn previews_are_refused() {
        assert!(!playable_url(&json!({"url": "u", "sample": true})).unwrap_err().is::<Unavailable>());
        assert!(playable_url(&json!({})).unwrap_err().is::<Unavailable>());
        assert_eq!(playable_url(&json!({"url": "u"})).unwrap(), "u");
    }
}
