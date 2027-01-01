# DISC changelog

## Unreleased

- 24-bit FLAC keeps its full bit depth instead of being cut to 16-bit. It is still resampled when the output device runs at a different rate.
- Faster seeking in FLAC tracks.
- The status panel shows the playing track's audio quality, and the output rate when it is being resampled.
- `quality info on` (`qi on`) adds each track's format to search results, and notes in the status panel when Qobuz has a better version than the one playing. `info <n>` shows the format of one result.

## 0.1.0-rc.23

- Fixed: seeking (`sk`, `skip`, `ff`, `rew`) did nothing on FLAC tracks, although DISC reported that it had. Restoring the position after `audio reset` was affected too.

## 0.1.0-rc.22

- Experimental: Qobuz search and streaming through the unofficial REST API. `disc qobuz-login` stores credentials; `qb s|al|ar|tr` searches; Qobuz tracks mix with Subsonic tracks in queues, saved queues and `restore-session`.
- Experimental: Qobuz favourites. `qb starred` lists them, `all starred` includes them, and `star` / `unstar` add and remove them.
- Experimental: Qobuz playlists. `qb playlists` and `qb pl <name>` list your own and followed playlists, which play, append and explore like server playlists. `qb pa` adds tracks to a playlist you own and `qb pl remove` removes them after confirmation; other edits are not supported.
- A track that cannot be streamed (no Qobuz stream URL, or missing on a Subsonic server) is now skipped with a message, instead of stopping the queue. Login and network failures still stop playback.
- Experimental: playback starts once the first 256 KB of a track has arrived, instead of after the whole file. Seeking is unavailable until the download finishes, and an interrupted download is now reported as an error.
- Added `scan` and `scan status` (also `<alias> scan` / `<alias> scan status`) to ask a Subsonic server to rescan its library after new files are added, and to check scan progress. Uses the Subsonic `startScan` / `getScanStatus` API (1.15+); most servers require an admin user.

## 0.1.0-rc.21

- Routed runtime stderr output produced by audio backends, including rodio/cpal output-stream device-loss warnings, into the bottom Messages panel instead of allowing it to corrupt the command input area.
- Kept the top playback/status panel concise during playback errors by showing `error (see Messages)` instead of wrapping the full device error across the UI.
- Improved `audio reset` recovery when playback was already in `Error` state: reset now clears stale audio errors and will try to restart the current track on the reopened default output when possible.
- Space now starts the selected track when the queue or queue selection changed while paused, instead of requiring `play`. Queue changes while paused still do not autoplay on their own.

## 0.1.0-rc.20

- Removed the album-art feature set and all related user commands/config from the RC line after the graphics experiments proved unreliable across target terminals.
- Restored the top `DISC` playback/status panel to the compact non-art layout so results and play-queue panels have normal space again.
- Kept the non-art RC10+ work: result-page `play` / `p` selectors, incomplete server URL discovery in the config wizard, and the beginner guide.
- `play <n...>`, `p <n...>`, `p<n...>`, `play *`, `p *`, and `p*` on result pages append selected results to the queue and start playback at the first appended track.
- The server setup wizard can test incomplete server addresses and save a discovered working URL when common Subsonic combinations respond to `ping`.

## 0.1.0-rc.9

- Clarified the config wizard server alias prompt: aliases are short server nicknames that make server-specific commands quicker and more convenient to type, such as `sub rec` or `hel rnd 50`.
- Added the same alias explanation to `help server`, README, and command documentation.
- Changed new-install/default theme to Style 4 / `multi-soft`. Existing configs that already specify a `theme` keep their current style.

## Earlier RCs

See prior handover documents for RC6-RC8 details, including audio endpoint recovery, cancel/kill for background searches, search suffix parsing, and queue-selection debounce.
