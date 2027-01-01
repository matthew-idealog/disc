//! Builds uncompressed stereo FLAC files, so tests choose the exact length and bit depth.

const BLOCK: u32 = 4096;
pub const RATE: u32 = 44_100;

/// At least `seconds` of quiet noise, rounded up to a whole block. `bits` is 16 or 24.
pub fn flac(seconds: f64, bits: u32) -> Vec<u8> {
    let blocks = (seconds * f64::from(RATE) / f64::from(BLOCK)).ceil() as u32;
    let mut out = b"fLaC".to_vec();
    out.extend([0x80, 0, 0, 34]); // the only metadata block: STREAMINFO
    out.extend((BLOCK as u16).to_be_bytes());
    out.extend((BLOCK as u16).to_be_bytes());
    out.extend([0; 6]); // frame sizes unknown
    let packed = u64::from(RATE) << 44 | 1 << 41 | u64::from(bits - 1) << 36 | u64::from(blocks * BLOCK);
    out.extend(packed.to_be_bytes());
    out.extend([0; 16]); // no MD5

    let mut noise = 1u32;
    for block in 0..blocks {
        let start = out.len();
        // Sync, 4096 samples, rate from STREAMINFO, independent stereo.
        out.extend([0xff, 0xf8, 0xc0, if bits == 24 { 0x1c } else { 0x18 }]);
        let number = char::from_u32(block).expect("short test file");
        out.extend(number.encode_utf8(&mut [0; 4]).as_bytes());
        out.push(crc(&out[start..], 8, 0x07) as u8);
        for _channel in 0..2 {
            out.push(0x02); // verbatim subframe
            for _ in 0..BLOCK {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let sample = (noise as i32 >> 8) / 256 * if bits == 24 { 128 } else { 1 } / 2;
                out.extend(&sample.to_be_bytes()[if bits == 24 { 1 } else { 2 }..]);
            }
        }
        let footer = crc(&out[start..], 16, 0x8005) as u16;
        out.extend(footer.to_be_bytes());
    }
    out
}

/// Actual length of `flac(seconds, _)`.
pub fn flac_seconds(seconds: f64) -> f64 {
    let block = f64::from(BLOCK) / f64::from(RATE);
    (seconds / block).ceil() * block
}

fn crc(bytes: &[u8], width: u32, polynomial: u32) -> u32 {
    let top = 1 << (width - 1);
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte) << (width - 8), |crc, _| {
            (if crc & top != 0 { crc << 1 ^ polynomial } else { crc << 1 }) & ((1 << width) - 1)
        })
    })
}
