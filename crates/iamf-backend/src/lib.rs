//! Atmosphere の IAMF（Immersive Audio Model and Formats）対応。
//!
//! - [`IamfStream`] — スタンドアロン IAMF（`.iamf`）を OBU に分け、記述子を読む
//! - [`decode`] — LPCM を復号し、ミックスゲインとトリミングを適用して
//!   ROAR（AOM の Open Audio Renderer の Rust 版）でステレオ・各スピーカー配置・バイノーラルへ描画する
//! - [`writer`] — 試験用の最小書き出し
//!
//! C ライブラリ（libiamf）には依存しない。libiamf の公式準拠試験ベクターと
//! その正解 WAV で出力を照合する（`tools/audio-validator`）。

pub mod bits;
pub mod decoder;
pub mod descriptors;
pub mod layout;
pub mod obu;
pub mod parameters;
pub mod stream;
pub mod writer;

pub use decoder::{DecodeOptions, Rendered, check_support, decode};
pub use layout::{LoudspeakerLayout, OutputTarget};
pub use stream::{IamfStream, SubstreamInfo};

/// IAMF の処理で起きたエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IamfError {
    /// データが途中で終わっている（どの構造を読んでいたか）。
    Truncated(&'static str),
    /// 仕様に反するデータ。
    Invalid(String),
    /// 仕様上は正しいが、まだ対応していない機能。
    Unsupported(String),
    /// 描画器のエラー。
    Render(String),
}

impl std::fmt::Display for IamfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated(context) => write!(f, "{context} の途中でデータが終わっています"),
            Self::Invalid(message) => write!(f, "不正なデータ: {message}"),
            Self::Unsupported(message) => write!(f, "未対応: {message}"),
            Self::Render(message) => write!(f, "描画エラー: {message}"),
        }
    }
}

impl std::error::Error for IamfError {}

#[cfg(test)]
mod tests {
    use super::*;
    use writer::{LpcmStereoSpec, write_lpcm_stereo};

    fn ramp(frames: usize) -> Vec<i16> {
        (0..frames)
            .flat_map(|i| {
                let v = ((i * 37) % 20_000) as i16 - 10_000;
                [v, -v]
            })
            .collect()
    }

    fn spec(samples: Vec<i16>) -> LpcmStereoSpec {
        LpcmStereoSpec {
            sample_rate: 48_000,
            frame_size: 128,
            samples,
            trim_at_start: 5,
            element_mix_gain_db: 0.0,
            output_mix_gain_db: 0.0,
            headphones_rendering_mode: 0,
            layouts: vec![OutputTarget::STEREO],
        }
    }

    #[test]
    fn stereo_lpcm_round_trips_bit_exact_with_trimming() {
        let source = ramp(300);
        let bytes = write_lpcm_stereo(&spec(source.clone()));
        let stream = IamfStream::parse(&bytes).unwrap();
        assert_eq!(stream.audio_elements.len(), 1);
        assert_eq!(stream.mix_presentations[0].id, 42);
        let rendered = decode(&stream, &DecodeOptions::default()).unwrap();
        assert_eq!(rendered.temporal_units, 3);
        assert_eq!(rendered.untrimmed_frames, 384);
        assert_eq!(rendered.trimmed_at_start, 5);
        assert_eq!(rendered.trimmed_at_end, 84);
        assert_eq!(rendered.frames(), 295);
        for (i, (got, want)) in rendered.samples.iter().zip(&source[10..]).enumerate() {
            assert_eq!(*got, f32::from(*want) / 32_768.0, "sample {i}");
        }
    }

    #[test]
    fn default_mix_gains_are_applied() {
        let mut s = spec(ramp(256));
        s.element_mix_gain_db = -6.0;
        s.output_mix_gain_db = -6.0;
        let bytes = write_lpcm_stereo(&s);
        let stream = IamfStream::parse(&bytes).unwrap();
        let rendered = decode(&stream, &DecodeOptions::default()).unwrap();
        let expected = f32::from(s.samples[20]) / 32_768.0 * 10f32.powf(-12.0 / 20.0);
        assert!((rendered.samples[10] - expected).abs() < 1e-6);
    }

    #[test]
    fn binaural_output_has_two_channels_and_full_length() {
        let mut s = spec(ramp(1_000));
        s.headphones_rendering_mode = 1;
        s.layouts.push(OutputTarget::Binaural);
        let bytes = write_lpcm_stereo(&s);
        let stream = IamfStream::parse(&bytes).unwrap();
        let rendered = decode(
            &stream,
            &DecodeOptions {
                target: OutputTarget::Binaural,
                ..DecodeOptions::default()
            },
        )
        .unwrap();
        assert_eq!(rendered.channels, 2);
        assert_eq!(rendered.frames(), 995);
        assert!(rendered.samples.iter().all(|s| s.is_finite()));
        assert!(rendered.samples.iter().any(|s| s.abs() > 1e-3));
    }

    #[test]
    fn unsupported_codec_is_reported() {
        let mut bytes = write_lpcm_stereo(&spec(ramp(128)));
        // "ipcm" を "Opus" に書き換える（Codec Config は 2 番目の OBU）
        let pos = bytes.windows(4).position(|w| w == b"ipcm").unwrap();
        bytes[pos..pos + 4].copy_from_slice(b"Opus");
        let stream = IamfStream::parse(&bytes);
        // Opus の decoder_config としては短すぎるので解析段階で失敗するか、未対応として返る
        match stream {
            Err(e) => assert!(
                matches!(e, IamfError::Truncated(_) | IamfError::Invalid(_)),
                "{e}"
            ),
            Ok(stream) => {
                let err = decode(&stream, &DecodeOptions::default()).unwrap_err();
                assert!(matches!(err, IamfError::Unsupported(_)), "{err}");
            }
        }
    }
}
