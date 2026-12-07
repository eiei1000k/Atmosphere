//! 音声検証ツールの中身（コマンドと統合試験で共有する）。

pub mod conformance;

use std::path::Path;

/// インターリーブ f32 の音声。
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub sample_rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
    /// 整数 PCM の WAV から読んだ場合のビット数（浮動小数なら `None`）。
    pub integer_bits: Option<u16>,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.sample_rate.max(1))
    }
}

/// WAV を読み、-1.0〜1.0 の f32 にする。
pub fn read_wav(path: &Path) -> Result<Audio, String> {
    let mut reader =
        hound::WavReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let spec = reader.spec();
    let samples: Result<Vec<f32>, _> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f64;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| (f64::from(v) * scale) as f32))
                .collect()
        }
    };
    Ok(Audio {
        sample_rate: spec.sample_rate,
        channels: usize::from(spec.channels),
        samples: samples.map_err(|e| format!("{}: {e}", path.display()))?,
        integer_bits: (spec.sample_format == hound::SampleFormat::Int)
            .then_some(spec.bits_per_sample),
    })
}

/// 32 ビット浮動小数の WAV として書き出す。
pub fn write_wav(path: &Path, audio: &Audio) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let spec = hound::WavSpec {
        channels: audio.channels as u16,
        sample_rate: audio.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer =
        hound::WavWriter::create(path, spec).map_err(|e| format!("{}: {e}", path.display()))?;
    for &s in &audio.samples {
        writer.write_sample(s).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())
}

/// 2 つの音声の差分。
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub frames_actual: usize,
    pub frames_expected: usize,
    pub channels_actual: usize,
    pub channels_expected: usize,
    /// 差分の最大値（フルスケール = 1.0）。
    pub max_abs_diff: f32,
    /// 差分の最大値を 16 bit の LSB 数で表したもの。
    pub max_diff_lsb16: f32,
    /// 差分の RMS（dBFS）。完全一致なら `None`。
    pub diff_rms_dbfs: Option<f64>,
    /// 正解の RMS に対する差分の比（dB、大きいほど近い）。
    pub snr_db: Option<f64>,
    pub reference_rms_dbfs: Option<f64>,
    /// 正解が整数 PCM のとき、正解では表現できない（フルスケールを超えた）ため
    /// 正解と同じ範囲に頭打ちにしてから比べたサンプル数。
    pub clipped_samples: usize,
}

fn dbfs(rms: f64) -> Option<f64> {
    (rms > 0.0).then(|| 20.0 * rms.log10())
}

/// 重なっている範囲を比較する（長さの違いは `frames_*` に残す）。
///
/// 正解が整数 PCM の WAV なら、正解が表現できる範囲（例: 16 bit は -1.0〜32767/32768）に
/// 実測値を揃えてから比べる。頭打ちにした数は `clipped_samples` に残す。
pub fn compare(actual: &Audio, expected: &Audio) -> Comparison {
    let frames = actual.frames().min(expected.frames());
    let channels = actual.channels.min(expected.channels);
    let range = expected.integer_bits.map(|bits| {
        let full = (1u64 << (bits - 1)) as f64;
        (-1.0f32, ((full - 1.0) / full) as f32)
    });
    let mut max = 0.0f32;
    let mut clipped_samples = 0;
    let (mut diff_sq, mut ref_sq) = (0.0f64, 0.0f64);
    for f in 0..frames {
        for c in 0..channels {
            let mut a = actual.samples[f * actual.channels + c];
            if let Some((low, high)) = range
                && !(low..=high).contains(&a)
            {
                a = a.clamp(low, high);
                clipped_samples += 1;
            }
            let e = expected.samples[f * expected.channels + c];
            let d = a - e;
            max = max.max(d.abs());
            diff_sq += f64::from(d) * f64::from(d);
            ref_sq += f64::from(e) * f64::from(e);
        }
    }
    let n = (frames * channels).max(1) as f64;
    let diff_rms = (diff_sq / n).sqrt();
    let ref_rms = (ref_sq / n).sqrt();
    Comparison {
        frames_actual: actual.frames(),
        frames_expected: expected.frames(),
        channels_actual: actual.channels,
        channels_expected: expected.channels,
        max_abs_diff: max,
        max_diff_lsb16: max * 32_768.0,
        diff_rms_dbfs: dbfs(diff_rms),
        snr_db: (diff_rms > 0.0 && ref_rms > 0.0).then(|| 20.0 * (ref_rms / diff_rms).log10()),
        reference_rms_dbfs: dbfs(ref_rms),
        clipped_samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_audio_has_no_difference() {
        let a = Audio {
            sample_rate: 48_000,
            channels: 2,
            samples: vec![0.5, -0.5, 0.25, 0.0],
            integer_bits: None,
        };
        let c = compare(&a, &a);
        assert_eq!(c.max_abs_diff, 0.0);
        assert_eq!(c.diff_rms_dbfs, None);
        let mut b = a.clone();
        b.samples[0] = 0.5 + 1.0 / 32_768.0;
        let c = compare(&b, &a);
        assert!((c.max_diff_lsb16 - 1.0).abs() < 1e-3);
        assert!(c.snr_db.unwrap() > 80.0);
    }

    #[test]
    fn values_beyond_an_integer_reference_are_clipped_before_comparing() {
        let expected = Audio {
            sample_rate: 48_000,
            channels: 1,
            samples: vec![32_767.0 / 32_768.0, -1.0],
            integer_bits: Some(16),
        };
        let actual = Audio {
            samples: vec![1.09, -1.2],
            integer_bits: None,
            ..expected.clone()
        };
        let c = compare(&actual, &expected);
        assert_eq!(c.clipped_samples, 2);
        assert_eq!(c.max_abs_diff, 0.0);
    }
}
