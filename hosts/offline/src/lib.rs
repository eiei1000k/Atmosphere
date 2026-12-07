//! Atmosphere オフライン実行器。
//!
//! 出力機器を使わず、制作アプリ・Unity と同じ Runtime をシナリオどおりに駆動して、
//! 比較できる PCM（WAV）と遷移ログ（JSON）を作る。

pub mod iamf;
pub mod report;
pub mod scenario;

use std::path::{Path, PathBuf};

pub use report::{LogRecord, format_line};
pub use scenario::{ScenarioError, ScenarioOutcome, run_scenario};

/// ステレオ PCM を 32 ビット浮動小数の WAV として書き出す。
pub fn write_wav(path: &Path, sample_rate: u32, samples: &[f32]) -> Result<(), hound::Error> {
    write_wav_channels(path, sample_rate, 2, samples)
}

/// インターリーブ PCM（任意のチャンネル数）を 32 ビット浮動小数の WAV として書き出す。
pub fn write_wav_channels(
    path: &Path,
    sample_rate: u32,
    channels: u16,
    samples: &[f32],
) -> Result<(), hound::Error> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for &sample in samples {
        writer.write_sample(sample)?;
    }
    writer.finalize()
}

/// 遷移ログを JSON で書き出す。
pub fn write_log(path: &Path, outcome: &ScenarioOutcome) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let document = serde_json::json!({
        "format": "atmosphere.transition-log",
        "version": 1,
        "scenario": outcome.name,
        "project": outcome.graph.name,
        "sampleRate": outcome.graph.sample_rate(),
        "frames": outcome.frames,
        "passed": outcome.passed(),
        "failures": outcome.failures,
        "records": outcome.records,
    });
    let text = serde_json::to_string_pretty(&document).map_err(std::io::Error::other)?;
    std::fs::write(path, text + "\n")
}

/// ファイルはそのまま、ディレクトリは直下の `*.json` を名前順に集める。
pub fn collect_scenarios(paths: &[PathBuf]) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(path)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect();
            entries.sort();
            found.extend(entries);
        } else {
            found.push(path.clone());
        }
    }
    Ok(found)
}

/// ピーク値（クリップ確認用）。
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}
