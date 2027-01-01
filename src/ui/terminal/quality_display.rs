//! Audio quality on screen: the `quality info` setting, the status panel and `info` on an album.

use super::{on_off, AppState};
use crate::audio_quality::{khz, AudioQuality};
use crate::playback::engine::PlaybackSnapshot;
use crate::qobuz;
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem};
use anyhow::Result;

/// Returns `Ok(false)` if `command` is not `quality info` or `qi`.
pub(super) fn handle_quality_command(app: &mut AppState, command: &str) -> Result<bool> {
    let words: Vec<String> = command.split_whitespace().map(str::to_lowercase).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let value = match words.as_slice() {
        ["qi", value @ ..] | ["quality", "info", value @ ..] => value,
        ["quality", ..] => &["?"],
        _ => return Ok(false),
    };
    let shown = match value {
        [] | ["toggle"] => !app.config.show_quality,
        ["on"] => true,
        ["off"] => false,
        ["status"] => {
            app.push_message(format!("Quality info is {}.", on_off(app.config.show_quality)));
            return Ok(true);
        }
        _ => {
            app.push_message("Usage: quality info on/off/status, or qi on/off/status. For the Qobuz limit use qb quality.".to_string());
            return Ok(true);
        }
    };
    app.config.show_quality = shown;
    app.persist_config()?;
    app.push_message(format!("Quality info is now {}.", on_off(shown)));
    Ok(true)
}

/// The playing track's format, and the output rate when the audio is being resampled.
/// Quality info adds what Qobuz has on offer when it delivered something else.
pub(super) fn playing_quality(app: &AppState, snapshot: &PlaybackSnapshot) -> Option<String> {
    let playing = snapshot.current.as_ref()?;
    let is_playing = |track: &&QueueTrack| track.id == playing.id && track.server_alias == playing.server_alias;
    let listed = app.queue.iter().find(is_playing).map(QueueTrack::quality).unwrap_or_default();
    let (source, available) = match qobuz::is_qobuz_alias(&playing.server_alias) {
        true => {
            let delivered = qobuz::stream::delivered_format(&playing.id);
            let available = delivered.as_deref().and_then(|delivered| better_available(&listed, delivered));
            (delivered, available.filter(|_| app.config.show_quality))
        }
        false => (listed.long(), None),
    };
    let text = describe_playing(source, snapshot.source_rate_hz, snapshot.output_rate_hz)?;
    Some(match available {
        Some(available) => format!("{} ({} available)", text, available),
        None => text,
    })
}

fn better_available(best: &AudioQuality, delivered: &str) -> Option<String> {
    let resolution = AudioQuality { format: None, bit_rate_kbps: None, ..best.clone() };
    resolution.short().filter(|_| best.long().as_deref() != Some(delivered))
}

fn describe_playing(source: Option<String>, source_rate: Option<u32>, output_rate: Option<u32>) -> Option<String> {
    let mut parts = Vec::from_iter(source);
    if let Some(rate) = source_rate {
        let rate = format!("{} kHz", khz(rate.into()));
        if !parts.iter().any(|known| known.contains(&rate)) {
            parts.push(rate);
        }
    }
    let mut text = parts.join(" ");
    if let (Some(from), Some(to)) = (source_rate, output_rate) {
        if from != to {
            text.push_str(&format!(" → {} kHz", khz(to.into())));
        }
    }
    (!text.is_empty()).then_some(text)
}

/// Quality of one result. Subsonic albums report none, so theirs is read from the tracks.
pub(super) async fn result_quality(app: &AppState, item: &SearchResultItem) -> Result<Option<String>> {
    let known = item.quality.long();
    let (None, ResultKind::Album, Some(id)) = (&known, item.kind, item.target_id.as_deref()) else {
        return Ok(known);
    };
    let tracks = app.music_source(&item.server_alias)?.get_album_queue_tracks(id).await?;
    Ok(AudioQuality::summarise(&tracks.iter().map(QueueTrack::quality).collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_text_shows_resampling_only_when_it_happens() {
        let hires = || Some("FLAC 24-bit/96 kHz".to_string());
        assert_eq!(describe_playing(hires(), Some(96_000), Some(96_000)), hires());
        assert_eq!(describe_playing(hires(), Some(96_000), Some(48_000)).unwrap(), "FLAC 24-bit/96 kHz → 48 kHz");
        let mp3 = Some("MP3 320 kbps".to_string());
        assert_eq!(describe_playing(mp3, Some(44_100), Some(48_000)).unwrap(), "MP3 320 kbps 44.1 kHz → 48 kHz");
        assert_eq!(describe_playing(None, None, Some(48_000)), None);
    }

    #[test]
    fn the_best_version_is_mentioned_only_when_it_was_not_delivered() {
        let format = Some("flac".to_string());
        let best = AudioQuality { format, bit_depth: Some(24), sample_rate_hz: Some(192_000), bit_rate_kbps: None };
        assert_eq!(better_available(&best, "FLAC 16-bit/44.1 kHz").unwrap(), "24/192");
        assert_eq!(better_available(&best, "FLAC 24-bit/192 kHz"), None);
        assert_eq!(better_available(&AudioQuality::default(), "FLAC 16-bit/44.1 kHz"), None);
    }
}
