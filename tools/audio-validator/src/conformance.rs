//! 公式準拠試験ベクター（libiamf `tests/`）との照合。
//!
//! 対象は `tests/fixtures/iamf/conformance.json` に列挙する。ベクター本体は
//! `tools/audio-validator/fetch-conformance.sh` で固定コミットから取得する（Git の管理対象外）。

use std::path::{Path, PathBuf};
use std::time::Instant;

use iamf_backend::{DecodeOptions, IamfStream, OutputTarget, decode};
use serde::{Deserialize, Serialize};

use crate::{Audio, Comparison, compare, read_wav};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub source: String,
    pub commit: String,
    pub license: String,
    #[serde(default)]
    pub note: Option<String>,
    /// 照合はせず、取得だけする素材（`iamf-sys` の試験など、`iamf-backend` の対応範囲外のもの）。
    #[serde(default)]
    pub extra_files: Vec<ExtraFile>,
    pub vectors: Vec<Vector>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtraFile {
    pub file: String,
    pub sha256: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Vector {
    pub id: String,
    pub description: String,
    pub file: String,
    pub sha256: String,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    /// 出力先（`stereo` / `5.1` / `7.1.4` / `binaural` など）。
    pub target: String,
    #[serde(default)]
    pub mix: Option<u32>,
    /// 正解 WAV。
    pub reference: String,
    pub sha256: String,
    /// 差分の最大値の許容（16 bit の LSB 数）。省略時は 1。
    #[serde(default)]
    pub max_diff_lsb16: Option<f32>,
    /// 差分の許容を SNR（dB）で指定する場合。指定時は `max_diff_lsb16` より優先。
    #[serde(default)]
    pub min_snr_db: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
}

/// 1 件の照合結果。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub vector: String,
    pub description: String,
    pub target: String,
    pub reference: String,
    /// `passed` / `failed` / `skipped`
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    pub decode_ms: f64,
    pub audio_seconds: f64,
    /// 実時間に対する処理速度（音声の長さ ÷ 処理時間）。
    pub realtime_factor: f64,
    pub frame_size: usize,
    pub temporal_units: usize,
    pub trimmed_at_start: u64,
    pub trimmed_at_end: u64,
    pub notes: Vec<String>,
}

impl CheckResult {
    fn skipped(vector: &Vector, check: &Check, reason: String) -> Self {
        Self {
            vector: vector.id.clone(),
            description: vector.description.clone(),
            target: check.target.clone(),
            reference: check.reference.clone(),
            status: "skipped".into(),
            reason: Some(reason),
            comparison: None,
            decode_ms: 0.0,
            audio_seconds: 0.0,
            realtime_factor: 0.0,
            frame_size: 0,
            temporal_units: 0,
            trimmed_at_start: 0,
            trimmed_at_end: 0,
            notes: vec![],
        }
    }
}

pub fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// マニフェストの全照合を実行する。ベクターが無ければ `skipped`。
pub fn run(manifest: &Manifest, vectors_dir: &Path) -> Vec<CheckResult> {
    let mut results = Vec::new();
    for vector in &manifest.vectors {
        let iamf_path: PathBuf = vectors_dir.join(&vector.file);
        let bytes = match std::fs::read(&iamf_path) {
            Ok(bytes) => bytes,
            Err(_) => {
                for check in &vector.checks {
                    results.push(CheckResult::skipped(
                        vector,
                        check,
                        format!(
                            "{} がありません（fetch-conformance.sh で取得）",
                            iamf_path.display()
                        ),
                    ));
                }
                continue;
            }
        };
        for check in &vector.checks {
            results.push(run_check(vector, check, &bytes, vectors_dir));
        }
    }
    results
}

fn run_check(vector: &Vector, check: &Check, bytes: &[u8], dir: &Path) -> CheckResult {
    let mut result = CheckResult::skipped(vector, check, String::new());
    result.status = "failed".into();
    let Some(target) = OutputTarget::from_name(&check.target) else {
        result.reason = Some(format!("出力 '{}' は不明です", check.target));
        return result;
    };
    let reference = match read_wav(&dir.join(&check.reference)) {
        Ok(audio) => audio,
        Err(e) => {
            result.status = "skipped".into();
            result.reason = Some(e);
            return result;
        }
    };
    let started = Instant::now();
    let rendered = IamfStream::parse(bytes).and_then(|stream| {
        decode(
            &stream,
            &DecodeOptions {
                mix_presentation_id: check.mix,
                target,
                ..DecodeOptions::default()
            },
        )
    });
    let elapsed = started.elapsed().as_secs_f64();
    let rendered = match rendered {
        Ok(r) => r,
        Err(e) => {
            result.reason = Some(e.to_string());
            return result;
        }
    };
    let audio = Audio {
        sample_rate: rendered.sample_rate,
        channels: rendered.channels,
        samples: rendered.samples,
        integer_bits: None,
    };
    result.decode_ms = elapsed * 1000.0;
    result.audio_seconds = audio.seconds();
    result.realtime_factor = if elapsed > 0.0 {
        audio.seconds() / elapsed
    } else {
        0.0
    };
    result.frame_size = rendered.frame_size;
    result.temporal_units = rendered.temporal_units;
    result.trimmed_at_start = rendered.trimmed_at_start;
    result.trimmed_at_end = rendered.trimmed_at_end;
    result.notes = rendered.notes;

    let comparison = compare(&audio, &reference);
    let mut problems = Vec::new();
    if audio.sample_rate != reference.sample_rate {
        problems.push(format!(
            "サンプルレート {} ≠ 正解 {}",
            audio.sample_rate, reference.sample_rate
        ));
    }
    if comparison.channels_actual != comparison.channels_expected {
        problems.push(format!(
            "チャンネル数 {} ≠ 正解 {}",
            comparison.channels_actual, comparison.channels_expected
        ));
    }
    if comparison.frames_actual != comparison.frames_expected {
        problems.push(format!(
            "長さ {} ≠ 正解 {}",
            comparison.frames_actual, comparison.frames_expected
        ));
    }
    match check.min_snr_db {
        Some(min) => {
            let snr = comparison.snr_db.unwrap_or(f64::INFINITY);
            if snr < min {
                problems.push(format!("SNR {snr:.1} dB < 許容 {min} dB"));
            }
        }
        None => {
            let limit = check.max_diff_lsb16.unwrap_or(1.0);
            if comparison.max_diff_lsb16 > limit {
                problems.push(format!(
                    "最大差 {:.2} LSB > 許容 {limit} LSB",
                    comparison.max_diff_lsb16
                ));
            }
        }
    }
    result.comparison = Some(comparison);
    if problems.is_empty() {
        result.status = "passed".into();
        result.reason = None;
    } else {
        result.reason = Some(problems.join(" / "));
    }
    result
}

/// 結果を Markdown の表にする（docs/compatibility 用）。
pub fn markdown(manifest: &Manifest, results: &[CheckResult], environment: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "照合元: {}（commit `{}`）\n\n実行環境: {environment}\n\n",
        manifest.source,
        &manifest.commit[..manifest.commit.len().min(12)]
    ));
    out.push_str("| ベクター | 内容 | 出力 | 結果 | 長さ（秒） | 先頭/末尾トリミング | 最大差（16 bit LSB） | SNR | 処理速度 |\n");
    out.push_str("|---|---|---|---|---|---|---|---|---|\n");
    for r in results {
        let (max, snr) = r.comparison.as_ref().map_or(("—".into(), "—".into()), |c| {
            (
                format!("{:.2}", c.max_diff_lsb16),
                c.snr_db.map_or("完全一致".into(), |s| format!("{s:.1} dB")),
            )
        });
        let status = match r.status.as_str() {
            "passed" => "合格".to_string(),
            "failed" => format!("不合格: {}", r.reason.clone().unwrap_or_default()),
            _ => format!("未実施: {}", r.reason.clone().unwrap_or_default()),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {:.3} | {} / {} | {} | {} | {:.0}× |\n",
            r.vector,
            r.description,
            r.target,
            status,
            r.audio_seconds,
            r.trimmed_at_start,
            r.trimmed_at_end,
            max,
            snr,
            r.realtime_factor
        ));
    }
    out
}
