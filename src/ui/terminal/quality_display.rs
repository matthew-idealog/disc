//! Audio quality on screen: the `quality` setting, the status panel and `info` on an album.

use super::{on_off, AppState};
use crate::audio_quality::{khz, AudioQuality};
use crate::playback::engine::PlaybackSnapshot;
use crate::qobuz;
use crate::subsonic::client::{QueueTrack, ResultKind, SearchResultItem};
use anyhow::Result;

/// Returns `Ok(false)` if `command` is not `quality`.
pub(super) fn handle_quality_command(app: &mut AppState, command: &str) -> Result<bool> {
    let words: Vec<String> = command.split_whitespace().map(str::to_lowercase).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let shown = match words.as_slice() {
        ["quality"] | ["quality", "toggle"] => !app.config.show_quality,
        ["quality", "on"] => true,
        ["quality", "off"] => false,
        ["quality", "status"] => {
            app.push_message(format!("Quality in search results is {}.", on_off(app.config.show_quality)));
            return Ok(true);
        }
        ["quality", ..] => {
            app.push_message("Usage: quality, quality on, quality off, or quality status. For the Qobuz limit use qb quality.".to_string());
            return Ok(true);
        }
        _ => return Ok(false),
    };
    app.config.show_quality = shown;
    app.persist_config()?;
    app.push_message(format!("Quality in search results is now {}.", on_off(shown)));
    Ok(true)
}

/// The playing track's format, and the output rate when the audio is being resampled.
pub(super) fn playing_quality(app: &AppState, snapshot: &PlaybackSnapshot) -> Option<String> {
    let playing = snapshot.current.as_ref()?;
    let is_playing = |track: &&QueueTrack| track.id == playing.id && track.server_alias == playing.server_alias;
    let source = match qobuz::is_qobuz_alias(&playing.server_alias) {
        true => qobuz::stream::delivered_format(&playing.id),
        false => app.queue.iter().find(is_playing).and_then(|track| track.quality().long()),
    };
    describe_playing(source, snapshot.source_rate_hz, snapshot.output_rate_hz)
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
}
