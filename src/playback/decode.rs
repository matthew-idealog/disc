//! Opens a decoder on a track, whether or not it has finished downloading.

use super::progressive::{Download, ProgressiveReader};
use rodio::decoder::{Decoder, DecoderBuilder, DecoderError};

pub fn open(download: &Download) -> Result<Decoder<ProgressiveReader>, DecoderError> {
    let builder = DecoderBuilder::new().with_data(download.reader());
    match download.complete_len() {
        // The length is what makes the decoder seekable.
        Some(len) => builder.with_byte_len(len).build(),
        None => builder.build(),
    }
}
