use std::time::Duration;

const PCM: u16 = 1;
pub(crate) const HEADER_BYTES: usize = 44;

/// The header of a 16-bit WAV file with `data_bytes` of samples.
pub(crate) fn header(channels: u16, rate: u32, data_bytes: u32) -> [u8; HEADER_BYTES] {
    let frame = channels * 2;
    let mut header = [0; HEADER_BYTES];
    let mut at = 0;
    let mut put = |bytes: &[u8]| {
        header[at..at + bytes.len()].copy_from_slice(bytes);
        at += bytes.len();
    };
    put(b"RIFF");
    put(&data_bytes.saturating_add(36).to_le_bytes());
    put(b"WAVEfmt ");
    put(&16_u32.to_le_bytes());
    put(&PCM.to_le_bytes());
    put(&channels.to_le_bytes());
    put(&rate.to_le_bytes());
    put(&(rate * u32::from(frame)).to_le_bytes());
    put(&frame.to_le_bytes());
    put(&16_u16.to_le_bytes());
    put(b"data");
    put(&data_bytes.to_le_bytes());
    header
}

/// How long a WAV file plays. `None` when it is not one.
pub(crate) fn duration(file: &[u8]) -> Option<Duration> {
    let mut chunks = file.strip_prefix(b"RIFF")?.get(4..)?.strip_prefix(b"WAVE")?;
    let mut bytes_per_second = None;
    loop {
        let (id, rest) = chunks.split_at_checked(4)?;
        let (length, rest) = rest.split_at_checked(4)?;
        let length = u32::from_le_bytes(length.try_into().ok()?) as usize;
        match id {
            b"fmt " => {
                let rate = rest.get(8..12)?.try_into().ok()?;
                bytes_per_second = Some(u32::from_le_bytes(rate)).filter(|r| *r > 0);
            }
            b"data" => {
                let seconds = length.min(rest.len()) as f64 / f64::from(bytes_per_second?);
                return Some(Duration::from_secs_f64(seconds));
            }
            _ => {}
        }
        // Chunks start on even offsets.
        chunks = rest.get(length.checked_next_multiple_of(2)?..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_describes_cd_like_stereo() {
        let header = header(2, 48_000, 1_000);
        assert_eq!(&header[..4], b"RIFF");
        assert_eq!(header[4..8], 1_036_u32.to_le_bytes());
        assert_eq!(&header[8..16], b"WAVEfmt ");
        assert_eq!(header[20..24], [1, 0, 2, 0], "PCM, two channels");
        assert_eq!(header[24..28], 48_000_u32.to_le_bytes());
        assert_eq!(header[28..32], 192_000_u32.to_le_bytes());
        assert_eq!(header[32..36], [4, 0, 16, 0]);
        assert_eq!(header[40..44], 1_000_u32.to_le_bytes());
    }

    #[test]
    fn duration_skips_unknown_chunks_and_rejects_other_files() {
        let mut file = header(1, 8_000, 8_000).to_vec();
        file.splice(36..36, *b"LIST\x03\0\0\0abc\0");
        file.resize(file.len() + 8_000, 0);
        assert_eq!(duration(&file), Some(Duration::from_millis(500)));
        assert_eq!(duration(b"not a sound"), None);
        assert_eq!(duration(&file[..30]), None);
    }
}
