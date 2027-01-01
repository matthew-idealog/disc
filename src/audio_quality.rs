//! What is known about a track's audio format, and how it is written on screen.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioQuality {
    /// File type, such as `flac`.
    pub format: Option<String>,
    pub bit_depth: Option<u64>,
    pub sample_rate_hz: Option<u64>,
    pub bit_rate_kbps: Option<u64>,
}

impl AudioQuality {
    /// Compact form for lists: `FLAC 24/96` or `MP3 320 kbps`. `None` if nothing is known.
    pub fn short(&self) -> Option<String> {
        self.describe(|bits, hz| format!("{}/{}", bits, khz(hz)))
    }

    /// `FLAC 24-bit/96 kHz` or `MP3 320 kbps`.
    pub fn long(&self) -> Option<String> {
        self.describe(|bits, hz| format!("{}-bit/{} kHz", bits, khz(hz)))
    }

    fn describe(&self, resolution: impl Fn(u64, u64) -> String) -> Option<String> {
        // Servers report a bit depth of 0 for lossy files.
        let detail = match (self.bit_depth.filter(|bits| *bits > 0), self.sample_rate_hz) {
            (Some(bits), Some(hz)) => Some(resolution(bits, hz)),
            _ => self.bit_rate_kbps.filter(|kbps| *kbps > 0).map(|kbps| format!("{} kbps", kbps)),
        };
        let parts: Vec<String> = self.format.iter().map(|format| format.to_uppercase()).chain(detail).collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// One description for a whole album: each distinct format, with bitrates averaged.
    pub fn summarise(tracks: &[AudioQuality]) -> Option<String> {
        let mut groups: Vec<(AudioQuality, Vec<u64>)> = Vec::new();
        for track in tracks {
            let key = AudioQuality { bit_rate_kbps: None, ..track.clone() };
            let index = groups.iter().position(|(known, _)| *known == key).unwrap_or_else(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[index].1.extend(track.bit_rate_kbps);
        }
        let labels: Vec<String> = groups
            .into_iter()
            .filter_map(|(key, rates)| {
                let average = (!rates.is_empty()).then(|| rates.iter().sum::<u64>() / rates.len() as u64);
                AudioQuality { bit_rate_kbps: average, ..key }.long()
            })
            .collect();
        (!labels.is_empty()).then(|| labels.join(", "))
    }
}

/// `44.1`, `96`.
pub fn khz(hz: u64) -> String {
    (hz as f64 / 1000.0).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quality(format: &str, bit_depth: Option<u64>, rate: Option<u64>, kbps: Option<u64>) -> AudioQuality {
        AudioQuality { format: Some(format.into()), bit_depth, sample_rate_hz: rate, bit_rate_kbps: kbps }
    }

    #[test]
    fn labels_use_resolution_when_known_and_bitrate_otherwise() {
        let hires = quality("flac", Some(24), Some(44_100), Some(1500));
        assert_eq!(hires.short().unwrap(), "FLAC 24/44.1");
        assert_eq!(hires.long().unwrap(), "FLAC 24-bit/44.1 kHz");
        assert_eq!(quality("mp3", Some(0), Some(44_100), Some(320)).short().unwrap(), "MP3 320 kbps");
        assert_eq!(quality("flac", None, None, None).short().unwrap(), "FLAC");
        assert_eq!(AudioQuality::default().short(), None);
    }

    #[test]
    fn album_summary_merges_bitrates_but_not_formats() {
        let tracks = [
            quality("mp3", None, None, Some(200)),
            quality("mp3", None, None, Some(300)),
            quality("flac", Some(16), Some(44_100), Some(900)),
        ];
        assert_eq!(AudioQuality::summarise(&tracks).unwrap(), "MP3 250 kbps, FLAC 16-bit/44.1 kHz");
        assert_eq!(AudioQuality::summarise(&[]), None);
    }
}
