//! 試聴用の出力機器（CPAL）。
//!
//! サンプルレート変換は未実装のため、プロジェクトと同じレート（既定 48 kHz）で
//! f32 出力できる機器だけを使う。機器のチャンネル数が 2 より多い場合は先頭 2 チャンネルへ出す。

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use music_runtime::Runtime;

/// 最初に確保する描画バッファー（フレーム）。機器がこれより大きいブロックを要求した場合のみ再確保する。
const INITIAL_BLOCK: usize = 4_096;

pub struct Output {
    _stream: Stream,
    error: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl Output {
    pub fn start(runtime: Arc<Mutex<Runtime>>, sample_rate: u32) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "出力機器が見つかりません".to_string())?;
        let supported = device
            .supported_output_configs()
            .map_err(|e| format!("出力機器の設定を取得できません: {e}"))?
            .filter(|c| c.sample_format() == SampleFormat::F32 && c.channels() >= 2)
            .filter(|c| c.contains_rate(sample_rate))
            .min_by_key(|c| c.channels())
            .ok_or_else(|| {
                format!(
                    "出力機器が {sample_rate} Hz・ステレオ以上・f32 に対応していません（サンプルレート変換は未実装）"
                )
            })?
            .with_sample_rate(sample_rate);
        let config: StreamConfig = supported.config();
        let channels = usize::from(config.channels);

        let error = Arc::new(Mutex::new(None));
        let error_slot = Arc::clone(&error);
        let mut scratch = vec![0.0f32; INITIAL_BLOCK * 2];
        let stream = device
            .build_output_stream(
                config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let frames = data.len() / channels;
                    if scratch.len() < frames * 2 {
                        scratch.resize(frames * 2, 0.0);
                    }
                    let block = &mut scratch[..frames * 2];
                    match runtime.lock() {
                        Ok(mut runtime) => runtime.render(block),
                        Err(_) => block.fill(0.0),
                    }
                    for (frame, stereo) in data.chunks_mut(channels).zip(block.chunks(2)) {
                        frame[0] = stereo[0];
                        frame[1] = stereo[1];
                        frame[2..].fill(0.0);
                    }
                },
                move |e| {
                    if let Ok(mut slot) = error_slot.lock() {
                        *slot = Some(e.to_string());
                    }
                },
                None,
            )
            .map_err(|e| format!("出力を開始できません: {e}"))?;
        stream
            .play()
            .map_err(|e| format!("出力を開始できません: {e}"))?;
        Ok(Self {
            _stream: stream,
            error,
        })
    }

    /// 出力機器で起きたエラーを取り出す。
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|mut slot| slot.take())
    }
}
