//! Plays real audio, silently, through the default output device.
//!
//! The engine's position and "finished" flag come from a clock, so they can look right when the
//! audio is wrong. These tests therefore time the sink itself: it drains only as audio is consumed.
//!
//! Run with `cargo test -- --include-ignored`. The audio tests take turns, because opening or
//! closing one output can stall another and spoil its timing.

mod flac;
mod server;

use super::*;
use flac::{flac, flac_seconds};
use server::{serve, Delivery};
use std::sync::MutexGuard;

/// 2.5 seconds long.
const MP3: &[u8] = include_bytes!("tests/tone.mp3");

static OUTPUT: Mutex<()> = Mutex::new(());

fn take_output() -> MutexGuard<'static, ()> {
    // A failed test poisons the lock but leaves nothing behind for the next one.
    OUTPUT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The output is released last, once the worker has closed its stream.
struct Player(PlaybackWorker, #[allow(dead_code)] MutexGuard<'static, ()>);

impl Player {
    fn new() -> Self {
        let output = take_output();
        let mut worker = PlaybackWorker::new(Arc::new(Mutex::new(EngineState::new()))).unwrap();
        worker.set_volume(0);
        Self(worker, output)
    }

    fn playing(track: PlaybackTrack) -> Self {
        let mut player = Self::new();
        player.0.play_track(track);
        assert_eq!(player.state().state, PlaybackState::Playing, "{:?}", player.state().error);
        player
    }

    fn state(&self) -> MutexGuard<'_, EngineState> {
        self.0.state.lock().unwrap()
    }

    fn position(&self) -> f64 {
        compute_position_ms(&self.state()) as f64 / 1000.0
    }

    /// Sources the sink has still to finish.
    fn sources_left(&self) -> usize {
        self.0.sink.as_ref().map_or(0, rodio::Player::len)
    }

    /// Runs the engine until `done`, returning the seconds taken.
    fn run_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) -> f64 {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting until {what}");
            std::thread::sleep(Duration::from_millis(10));
            self.0.check_finished();
        }
        started.elapsed().as_secs_f64()
    }

    fn run_for(&mut self, seconds: f64) {
        let started = Instant::now();
        self.run_until("time has passed", |_| started.elapsed().as_secs_f64() >= seconds);
    }

    #[track_caller]
    fn assert_audio_ends_in(&mut self, expected: f64) {
        let took = self.run_until("the audio ends", |player| player.sources_left() == 0);
        assert_near(took, expected);
    }

    fn seek(&mut self, seconds: f64) {
        self.run_until("the download completes", |player| {
            player.state().download.as_ref().is_some_and(Download::is_complete)
        });
        self.0.seek(Duration::from_secs_f64(seconds));
        assert_eq!(self.state().error, None);
        assert_near(self.position(), seconds);
    }
}

#[track_caller]
fn assert_near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 0.35, "expected about {expected:.2}s, got {actual:.2}s");
}

fn track(id: &str, url: String) -> PlaybackTrack {
    PlaybackTrack {
        id: id.to_string(),
        title: id.to_string(),
        artist: String::new(),
        album: String::new(),
        server_alias: "test".to_string(),
        source: StreamSource::Url(url),
    }
}

fn whole(id: &str, body: Vec<u8>) -> PlaybackTrack {
    track(id, serve(body, Delivery::Whole))
}

/// Each format with its length in seconds.
fn one_of_each_format() -> [(PlaybackTrack, f64); 3] {
    [
        (whole("flac16", flac(2.5, 16)), flac_seconds(2.5)),
        (whole("flac24", flac(2.5, 24)), flac_seconds(2.5)),
        (whole("mp3", MP3.to_vec()), 2.5),
    ]
}

fn decoder(bytes: Vec<u8>) -> rodio::Decoder<crate::playback::progressive::ProgressiveReader> {
    decode::open(&Download::completed(bytes)).unwrap()
}

#[test]
fn flac_decodes_every_sample() {
    for bits in [16, 24] {
        let decoder = decoder(flac(1.0, bits));
        assert_near(decoder.total_duration().unwrap().as_secs_f64(), flac_seconds(1.0));
        let expected = (flac_seconds(1.0) * f64::from(flac::RATE)).round() as usize * 2;
        assert_eq!(decoder.count(), expected);
    }
}

#[test]
fn flac_keeps_detail_beyond_16_bits() {
    let finer_than_16_bit = |sample: f32| (sample * 32_768.0).fract() != 0.0;
    assert!(!decoder(flac(1.0, 16)).any(finer_than_16_bit));
    assert!(decoder(flac(1.0, 24)).any(finer_than_16_bit));
}

#[test]
fn a_flac_seek_lands_on_the_exact_sample() {
    let all: Vec<f32> = decoder(flac(1.0, 24)).collect();
    let mut seeked = decoder(flac(1.0, 24));
    seeked.try_seek(Duration::from_millis(500)).unwrap();
    let rest: Vec<f32> = seeked.collect();
    assert_eq!(rest, all[flac::RATE as usize..]);
}

#[test]
#[ignore = "needs an audio output device"]
fn tracks_play_to_the_end() {
    for (track, length) in one_of_each_format() {
        let mut player = Player::playing(track);
        player.assert_audio_ends_in(length);
        player.run_until("the track is reported finished", |player| player.state().just_finished);
    }
}

#[test]
#[ignore = "needs an audio output device"]
fn engine_commands_reach_the_worker() {
    let _output = take_output();
    let engine = PlaybackEngine::new().unwrap();
    let wait_for = |state| {
        let started = Instant::now();
        while engine.view_snapshot().state != state {
            assert!(started.elapsed() < Duration::from_secs(5), "never became {state:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    engine.set_volume(0);
    engine.play_track(whole("flac", flac(4.0, 16))).unwrap();
    wait_for(PlaybackState::Playing);
    engine.pause();
    wait_for(PlaybackState::Paused);
    engine.resume();
    wait_for(PlaybackState::Playing);
    engine.stop();
    wait_for(PlaybackState::Stopped);
}

#[test]
#[ignore = "needs an audio output device"]
fn plays_during_a_slow_download() {
    let body = flac(4.0, 24);
    let (release, held) = mpsc::channel();
    let half = body.len() / 2;
    let mut player = Player::playing(track("slow", serve(body, Delivery::HoldAfter(half, held))));

    player.0.seek(Duration::from_secs(1));
    assert_eq!(player.state().error.take().as_deref(), Some(STILL_DOWNLOADING));

    // Two seconds of audio have arrived, so it runs dry and waits.
    player.run_for(3.0);
    assert_near(player.position(), 2.0);
    assert!(!player.state().just_finished);
    release.send(()).unwrap();
    player.assert_audio_ends_in(2.0);
}

#[test]
#[ignore = "needs an audio output device"]
fn stop_does_not_hang_on_a_stalled_download() {
    let body = flac(4.0, 24);
    let (_release, held) = mpsc::channel();
    let mut player = Player::playing(track("stuck", serve(body, Delivery::HoldAfter(300_000, held))));
    player.run_for(2.0);
    let started = Instant::now();
    player.0.stop();
    assert_near(started.elapsed().as_secs_f64(), 0.0);
    // The output must still work afterwards.
    player.0.play_track(whole("next", flac(1.0, 16)));
    player.assert_audio_ends_in(flac_seconds(1.0));
}

#[test]
#[ignore = "needs an audio output device"]
fn a_broken_download_is_an_error_not_a_finish() {
    let body = flac(4.0, 24);
    let half = body.len() / 2;
    let mut player = Player::playing(track("cut", serve(body, Delivery::CutAfter(half))));
    player.run_until("the error is reported", |player| player.state().state == PlaybackState::Error);
    let state = player.state();
    assert!(state.error.as_ref().unwrap().contains("Stream interrupted"));
    assert!(!state.just_finished);
}

#[test]
#[ignore = "needs an audio output device"]
fn a_missing_track_is_reported_as_unavailable() {
    let mut player = Player::new();
    player.0.play_track(track("gone", serve(Vec::new(), Delivery::NotFound)));
    assert_eq!(player.state().state, PlaybackState::Stopped);
    assert!(player.state().unavailable.is_some());
}

#[test]
#[ignore = "needs an audio output device"]
fn pause_holds_the_audio() {
    let mut player = Player::playing(whole("flac", flac(2.0, 16)));
    player.run_for(0.5);
    player.0.pause();
    player.run_for(2.5);
    assert_eq!(player.sources_left(), 1);
    assert_near(player.position(), 0.5);
    player.0.resume();
    player.assert_audio_ends_in(flac_seconds(2.0) - 0.5);
}

#[test]
#[ignore = "needs an audio output device"]
fn seeking_moves_the_audio() {
    for (track, length) in one_of_each_format() {
        let mut player = Player::playing(track);
        player.seek(2.0);
        player.run_for(0.2);
        player.seek(1.0); // backwards
        player.assert_audio_ends_in(length - 1.0);
    }
}

#[test]
#[ignore = "needs an audio output device"]
fn seeking_while_paused_stays_paused() {
    for (track, length) in one_of_each_format() {
        let mut player = Player::playing(track);
        player.0.pause();
        player.seek(1.5);
        player.run_for(1.5);
        assert_eq!(player.sources_left(), 1);
        assert_near(player.position(), 1.5);
        player.0.resume();
        player.assert_audio_ends_in(length - 1.5);
    }
}

/// A two-second track with a one-second track armed behind it.
fn armed_gapless() -> Player {
    let mut player = Player::playing(whole("first", flac(2.0, 16)));
    player.0.prepare_next(Some(whole("second", flac(1.0, 24))));
    player.run_until("the next track is armed", |player| player.sources_left() == 2);
    player
}

#[track_caller]
fn assert_hands_over(player: &mut Player) {
    player.run_until("the handoff is reported", |player| player.state().gapless_started.is_some());
    assert_eq!(player.state().current.as_ref().unwrap().id, "second");
    assert_eq!(player.state().source_rate, Some(flac::RATE));
    let lag = player.run_until("the first track's audio ends", |player| player.sources_left() == 1);
    assert_near(lag, 0.0);
    player.assert_audio_ends_in(flac_seconds(1.0));
}

#[test]
#[ignore = "needs an audio output device"]
fn gapless_hands_over_to_the_next_track() {
    assert_hands_over(&mut armed_gapless());
}

#[test]
#[ignore = "needs an audio output device"]
fn gapless_survives_a_seek() {
    let mut player = armed_gapless();
    player.seek(0.5);
    assert_eq!(player.sources_left(), 1);
    assert_hands_over(&mut player);
}

#[test]
#[ignore = "needs an audio output device"]
fn a_seek_works_after_a_gapless_handover() {
    let mut player = armed_gapless();
    player.run_until("the handoff is reported", |player| player.state().gapless_started.is_some());
    player.run_for(0.5);
    player.seek(0.0);
    player.assert_audio_ends_in(flac_seconds(1.0));
}

#[test]
#[ignore = "needs an audio output device"]
fn a_queue_edit_cancels_the_armed_track() {
    let mut player = armed_gapless();
    let position = player.position();
    player.0.invalidate_prepared_next();
    assert_near(player.position(), position);
    assert_eq!(player.sources_left(), 1);
    player.assert_audio_ends_in(flac_seconds(2.0) - position);
    player.run_until("the track is reported finished", |player| player.state().just_finished);
    assert!(player.state().gapless_started.is_none());
}

#[test]
#[ignore = "needs an audio output device"]
fn audio_reset_keeps_the_place() {
    for (track, length) in one_of_each_format() {
        let mut player = Player::playing(track);
        player.seek(1.5);
        player.0.reset_audio_output();
        assert_near(player.position(), 1.5);
        player.assert_audio_ends_in(length - 1.5);
    }
}

#[test]
#[ignore = "needs an audio output device"]
fn audio_reset_while_paused_stays_paused() {
    let mut player = Player::playing(whole("flac", flac(3.0, 16)));
    player.0.pause();
    player.seek(2.0);
    player.0.reset_audio_output();
    player.run_for(1.5);
    assert_eq!(player.state().state, PlaybackState::Paused);
    assert_eq!(player.sources_left(), 1);
    player.0.resume();
    player.assert_audio_ends_in(flac_seconds(3.0) - 2.0);
}
