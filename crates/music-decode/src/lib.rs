//! 通常音源（WAV / FLAC）の読込。
//!
//! 現段階では素材全体をメモリへ展開する（先読み・ストリーミングは `music-stream` で扱う）。
//! デコーダーは Symphonia を第一検証候補として使用する。

use std::fs::File;
use std::path::{Path, PathBuf};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// インターリーブされた 32 ビット浮動小数の PCM。
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    /// フレーム数（チャンネルをまとめた 1 時点を 1 フレームとする）。
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / usize::from(self.channels)
        }
    }

    /// ステレオのインターリーブ PCM に変換する。モノラルは左右へ複製する。
    /// 3 チャンネル以上は空間素材として扱うべきなので、ここでは受け付けない。
    pub fn into_stereo(self) -> Result<Vec<f32>, DecodeError> {
        match self.channels {
            2 => Ok(self.samples),
            1 => Ok(self.samples.iter().flat_map(|&s| [s, s]).collect()),
            n => Err(DecodeError::UnsupportedChannels(n)),
        }
    }
}

#[derive(Debug)]
pub enum DecodeError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Format {
        path: PathBuf,
        message: String,
    },
    NoAudioTrack(PathBuf),
    MissingSpec(PathBuf),
    UnsupportedChannels(u16),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{} を開けません: {source}", path.display()),
            Self::Format { path, message } => {
                write!(f, "{} を解析できません: {message}", path.display())
            }
            Self::NoAudioTrack(path) => write!(f, "{} に音声トラックがありません", path.display()),
            Self::MissingSpec(path) => {
                write!(
                    f,
                    "{} のサンプルレート・チャンネル数が不明です",
                    path.display()
                )
            }
            Self::UnsupportedChannels(n) => write!(
                f,
                "{n} チャンネルの素材は通常ステムとして扱えません（モノラル / ステレオのみ）"
            ),
        }
    }
}

impl std::error::Error for DecodeError {}

/// ファイル全体をデコードする。
pub fn decode_file(path: &Path) -> Result<DecodedAudio, DecodeError> {
    let format_error = |e: SymphoniaError| DecodeError::Format {
        path: path.to_path_buf(),
        message: e.to_string(),
    };
    let file = File::open(path).map_err(|source| DecodeError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(format_error)?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| DecodeError::NoAudioTrack(path.to_path_buf()))?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| DecodeError::MissingSpec(path.to_path_buf()))?;
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .ok_or_else(|| DecodeError::MissingSpec(path.to_path_buf()))?;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(format_error)?;

    let mut samples = Vec::new();
    let mut buffer: Option<(SampleBuffer<f32>, u64)> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(format_error(e)),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let frames = decoded.capacity() as u64;
                if buffer
                    .as_ref()
                    .is_none_or(|(_, capacity)| *capacity < frames)
                {
                    buffer = Some((SampleBuffer::new(frames, *decoded.spec()), frames));
                }
                let (buf, _) = buffer.as_mut().expect("直前で確保済み");
                buf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(buf.samples());
            }
            // 破損パケットは飛ばして続行する
            Err(SymphoniaError::DecodeError(_)) => {}
            Err(e) => return Err(format_error(e)),
        }
    }

    Ok(DecodedAudio {
        sample_rate,
        channels: u16::try_from(channels).unwrap_or(u16::MAX),
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("music-decode-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn ramp(frames: usize, channels: usize) -> Vec<f32> {
        (0..frames * channels)
            .map(|i| ((i % 2_000) as f32 / 2_000.0) - 0.5)
            .collect()
    }

    #[test]
    fn decodes_24bit_stereo_wav() {
        let path = temp_path("ramp24.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let source = ramp(10_000, 2);
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for s in &source {
            writer
                .write_sample((s * 8_388_607.0).round() as i32)
                .unwrap();
        }
        writer.finalize().unwrap();

        let decoded = decode_file(&path).unwrap();
        assert_eq!(decoded.sample_rate, 48_000);
        assert_eq!(decoded.channels, 2);
        assert_eq!(decoded.frames(), 10_000);
        for (a, b) in decoded.samples.iter().zip(&source) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
    }

    #[test]
    fn decodes_float_mono_wav_and_duplicates_to_stereo() {
        let path = temp_path("mono_f32.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let source = ramp(3_000, 1);
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for s in &source {
            writer.write_sample(*s).unwrap();
        }
        writer.finalize().unwrap();

        let stereo = decode_file(&path).unwrap().into_stereo().unwrap();
        assert_eq!(stereo.len(), 6_000);
        assert_eq!(stereo[200], source[100]);
        assert_eq!(stereo[201], source[100]);
    }

    #[test]
    fn missing_file_is_an_io_error() {
        assert!(matches!(
            decode_file(Path::new("/definitely/missing.wav")),
            Err(DecodeError::Io { .. })
        ));
    }
}
