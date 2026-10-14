//! Conversion of the shared-mode mix format returned by `IAudioClient::GetMixFormat` to mono
//! `f32` samples.

/// `WAVE_FORMAT_PCM`.
pub const WAVE_FORMAT_PCM: u16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`.
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// A supported sample encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    /// 32-bit IEEE float.
    F32,
    /// 16-bit signed PCM.
    I16,
    /// 24-bit signed PCM, packed in 3 bytes.
    I24,
    /// 32-bit signed PCM (also 24 valid bits in a 32-bit container).
    I32,
}

impl SampleFormat {
    /// Bytes per sample.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::F32 | Self::I32 => 4,
            Self::I16 => 2,
            Self::I24 => 3,
        }
    }
}

/// Determines the sample format. `subformat_tag` is the first two bytes of the `SubFormat`
/// GUID of a `WAVEFORMATEXTENSIBLE` (the KSDATAFORMAT_SUBTYPE GUIDs embed the format tag
/// there) and is only consulted for `WAVE_FORMAT_EXTENSIBLE`.
#[must_use]
pub fn sample_format(tag: u16, bits_per_sample: u16, subformat_tag: Option<u16>) -> Option<SampleFormat> {
    let tag = if tag == WAVE_FORMAT_EXTENSIBLE { subformat_tag? } else { tag };
    match (tag, bits_per_sample) {
        (WAVE_FORMAT_IEEE_FLOAT, 32) => Some(SampleFormat::F32),
        (WAVE_FORMAT_PCM, 16) => Some(SampleFormat::I16),
        (WAVE_FORMAT_PCM, 24) => Some(SampleFormat::I24),
        (WAVE_FORMAT_PCM, 32) => Some(SampleFormat::I32),
        _ => None,
    }
}

/// Appends the mono mix of interleaved `data` (`channels` channels) to `out`. Incomplete
/// trailing frames are ignored.
pub fn downmix(data: &[u8], format: SampleFormat, channels: usize, out: &mut Vec<f32>) {
    let channels = channels.max(1);
    let frame_bytes = format.bytes() * channels;
    let scale = 1.0 / channels as f32;
    out.reserve(data.len() / frame_bytes);
    for frame in data.chunks_exact(frame_bytes) {
        let sum: f32 = frame.chunks_exact(format.bytes()).map(|s| decode(s, format)).sum();
        out.push(sum * scale);
    }
}

fn decode(s: &[u8], format: SampleFormat) -> f32 {
    match format {
        SampleFormat::F32 => {
            let v = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
            if v.is_finite() { v } else { 0.0 }
        }
        SampleFormat::I16 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
        SampleFormat::I24 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
        SampleFormat::I32 => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(sample_format(WAVE_FORMAT_IEEE_FLOAT, 32, None), Some(SampleFormat::F32));
        assert_eq!(sample_format(WAVE_FORMAT_EXTENSIBLE, 32, Some(WAVE_FORMAT_IEEE_FLOAT)), Some(SampleFormat::F32));
        assert_eq!(sample_format(WAVE_FORMAT_EXTENSIBLE, 16, Some(WAVE_FORMAT_PCM)), Some(SampleFormat::I16));
        assert_eq!(sample_format(WAVE_FORMAT_PCM, 24, None), Some(SampleFormat::I24));
        assert_eq!(sample_format(WAVE_FORMAT_EXTENSIBLE, 32, None), None);
        assert_eq!(sample_format(WAVE_FORMAT_PCM, 8, None), None);
        assert_eq!(sample_format(WAVE_FORMAT_IEEE_FLOAT, 64, None), None);
    }

    #[test]
    fn downmix_stereo() {
        let mut out = Vec::new();
        let data: Vec<u8> = [0.5f32, -0.5, 1.0, 0.0, f32::NAN, 0.25].iter().flat_map(|v| v.to_le_bytes()).collect();
        downmix(&data, SampleFormat::F32, 2, &mut out);
        assert_eq!(out, vec![0.0, 0.5, 0.125]);

        out.clear();
        let data: Vec<u8> = [i16::MAX, i16::MIN, 0, 16_384].iter().flat_map(|v| v.to_le_bytes()).collect();
        downmix(&data, SampleFormat::I16, 1, &mut out);
        assert!((out[0] - 1.0).abs() < 1e-4 && out[1] == -1.0 && out[2] == 0.0 && out[3] == 0.5);

        out.clear();
        // 24-bit: 0x400000 = 0.5, 0xC00000 = -0.5; plus a trailing partial frame.
        downmix(&[0x00, 0x00, 0x40, 0x00, 0x00, 0xC0, 0x01], SampleFormat::I24, 1, &mut out);
        assert_eq!(out, vec![0.5, -0.5]);

        out.clear();
        downmix(&i32::MIN.to_le_bytes(), SampleFormat::I32, 1, &mut out);
        assert_eq!(out, vec![-1.0]);
        downmix(&[1, 2, 3], SampleFormat::I32, 0, &mut out);
        assert_eq!(out.len(), 1, "channels = 0 is treated as mono, partial frames are ignored");
    }
}
