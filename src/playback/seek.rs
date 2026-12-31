//! Seeking by reading forward from the start: rodio's FLAC decoder has no seek of its own.

use rodio::Source;
use std::time::Duration;

pub const STILL_DOWNLOADING: &str = "Seek is available once the track has finished downloading.";

/// Discards the audio before `position` from a freshly opened source.
pub fn skip_to<S>(source: &mut S, position: Duration)
where
    S: Source<Item = i16>,
{
    let frames = (position.as_secs_f64() * f64::from(source.sample_rate())) as u64;
    // Whole frames only, so the channels stay in order.
    for _ in 0..frames * u64::from(source.channels()) {
        if source.next().is_none() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    #[test]
    fn lands_on_the_frame_at_the_target_time() {
        // Two channels at 10 Hz; each sample is its own index.
        let mut source = SamplesBuffer::new(2, 10, (0..100i16).collect::<Vec<_>>());
        skip_to(&mut source, Duration::from_millis(1500));
        assert_eq!(source.next(), Some(30));
    }
}
