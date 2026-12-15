//! IAMF（Eclipsa Audio）ファイルの描画。
//!
//! libiamf（`iamf-sys`）で `.iamf`（IA Sequence）を復号し、ステレオ・バイノーラル・
//! スピーカー配置へ描画する。Runtime との統合（`iamf-backend`）の前段として、
//! 復号と描画が成り立つことを出力機器なしで確かめるためのもの。

use std::path::{Path, PathBuf};

pub use iamf_sys::{DecodeOptions, Decoded, OutputLayout, StreamInfo};

#[derive(Debug)]
pub enum IamfError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Decode {
        path: PathBuf,
        source: iamf_sys::Error,
    },
}

impl std::fmt::Display for IamfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Decode { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for IamfError {}

fn read(path: &Path) -> Result<Vec<u8>, IamfError> {
    std::fs::read(path).map_err(|source| IamfError::Io {
        path: path.to_owned(),
        source,
    })
}

/// 記述子だけを読む。
pub fn probe_iamf(path: &Path) -> Result<StreamInfo, IamfError> {
    let data = read(path)?;
    iamf_sys::probe(&data).map_err(|source| IamfError::Decode {
        path: path.to_owned(),
        source,
    })
}

/// ファイル全体を指定の配置へ描画する。
pub fn render_iamf(path: &Path, options: &DecodeOptions) -> Result<Decoded, IamfError> {
    let data = read(path)?;
    iamf_sys::decode(&data, options).map_err(|source| IamfError::Decode {
        path: path.to_owned(),
        source,
    })
}

/// 複数の配置へ書き出すとき、出力名に配置名を差し込む（`out.wav` → `out.binaural.wav`）。
pub fn output_path_for(base: &Path, layout: OutputLayout, multiple: bool) -> PathBuf {
    if !multiple {
        return base.to_owned();
    }
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = base
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wav".into());
    base.with_file_name(format!("{stem}.{}.{ext}", layout.name().replace(' ', "_")))
}

/// チャンネルごとのピーク（dBFS 計算用）と RMS。
pub fn channel_levels(audio: &Decoded) -> Vec<(f32, f32)> {
    let ch = usize::from(audio.channels.max(1));
    let mut peak = vec![0.0f32; ch];
    let mut sum = vec![0.0f64; ch];
    for frame in audio.samples.chunks_exact(ch) {
        for (i, &s) in frame.iter().enumerate() {
            peak[i] = peak[i].max(s.abs());
            sum[i] += f64::from(s) * f64::from(s);
        }
    }
    let frames = audio.frames().max(1) as f64;
    peak.into_iter()
        .zip(sum)
        .map(|(p, s)| (p, (s / frames).sqrt() as f32))
        .collect()
}
