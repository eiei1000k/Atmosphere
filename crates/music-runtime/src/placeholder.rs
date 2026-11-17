//! 仮音源（ガイド音）の生成。
//!
//! 作曲者がステムを書き出す前でも、遷移の位置と構成を耳で確認できるようにする。
//! 拍ごとに短い正弦波の「ピッ」を鳴らし、小節頭は 1 オクターブ上・強めにする。
//! 素材ごとに音程を変えるため、どのレイヤーが鳴っているかを聞き分けられる。
//! これは作品の素材ではなく、確認用の信号である。
//! 5 素材が同時に鳴っても 0 dBFS を超えない音量にしている。

use music_core::GraphDef;
use music_dsp::SourceBuffer;
use music_models::{FramePos, StemId};

/// ペンタトニックの音程（A3 基準の半音数）。素材の番号順に割り当てる。
const SEMITONES: [i32; 10] = [0, 3, 5, 7, 10, 12, 15, 17, 19, 22];

fn frequency(stem: StemId) -> f32 {
    let semitone = SEMITONES[stem.index() % SEMITONES.len()];
    220.0 * 2f32.powf(semitone as f32 / 12.0)
}

/// 素材が必要とする長さ（フレーム）。レイヤーなら区間長、Stinger なら 1 小節。
fn required_length(graph: &GraphDef, stem: StemId) -> FramePos {
    let layer_length = graph
        .layers
        .iter()
        .filter(|l| l.stem == stem)
        .map(|l| graph.segments[l.segment.index()].length)
        .max();
    let stinger_length = graph
        .stingers
        .iter()
        .any(|s| s.stem == stem)
        .then(|| graph.grid.bar_offset(1));
    layer_length.max(stinger_length).unwrap_or(0)
}

fn add_blip(
    out: &mut [f32],
    start: usize,
    freq: f32,
    amplitude: f32,
    sample_rate: f32,
    length: usize,
) {
    for i in 0..length {
        let index = start + i;
        if index * 2 + 1 >= out.len() {
            break;
        }
        let t = i as f32 / sample_rate;
        let envelope = (1.0 - i as f32 / length as f32).powi(2);
        let value = (std::f32::consts::TAU * freq * t).sin() * amplitude * envelope;
        out[index * 2] += value;
        out[index * 2 + 1] += value;
    }
}

/// 素材 `stem` の仮音源を作る。
pub fn generate(graph: &GraphDef, stem: StemId) -> SourceBuffer {
    let length = required_length(graph, stem) as usize;
    let mut samples = vec![0.0f32; length * 2];
    let sample_rate = graph.sample_rate() as f32;
    let freq = frequency(stem);
    let blip = (sample_rate * 0.08) as usize;
    let is_stinger = graph.stingers.iter().any(|s| s.stem == stem)
        && !graph.layers.iter().any(|l| l.stem == stem);

    if is_stinger {
        // 分散和音（1 拍ずつ 3 音 + 最後に和音）
        let beat = graph.grid.beat_offset(1) as usize;
        for (k, ratio) in [1.0, 1.26, 1.5].iter().enumerate() {
            add_blip(
                &mut samples,
                beat * k / 2,
                freq * 2.0 * ratio,
                0.2,
                sample_rate,
                blip * 3,
            );
        }
        for ratio in [1.0, 1.26, 1.5, 2.0] {
            add_blip(
                &mut samples,
                beat * 2,
                freq * 2.0 * ratio,
                0.08,
                sample_rate,
                beat * 2,
            );
        }
    } else {
        let beats_per_bar = graph.grid.beats_per_bar();
        let mut beat = 0u64;
        loop {
            let start = graph.grid.beat_offset(beat) as usize;
            if start >= length {
                break;
            }
            let downbeat = beat.is_multiple_of(beats_per_bar);
            let (f, a) = if downbeat {
                (freq * 2.0, 0.16)
            } else {
                (freq, 0.09)
            };
            add_blip(&mut samples, start, f, a, sample_rate, blip);
            beat += 1;
        }
    }
    SourceBuffer::from_interleaved_stereo(samples)
}
