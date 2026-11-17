//! ステレオ PCM のミキサー。
//!
//! - 素材は [`SourceBuffer`]（ステレオ・インターリーブの f32）として事前に用意する。
//! - ボイスは固定数のスロットに確保し、再生中にメモリを確保しない。
//! - フェードはフレーム単位の線形ランプ。`n` フレームのフェードは、開始フレームで現在値、
//!   `n` フレーム後に目標値となる。
//! - ループ範囲は開始を含み終了を含まない。

use std::sync::Arc;

/// ステレオ・インターリーブの素材。
#[derive(Clone, Debug, Default)]
pub struct SourceBuffer {
    samples: Arc<[f32]>,
}

impl SourceBuffer {
    /// 長さ 0 の素材（素材が見つからない場合の代替。鳴らしても無音）。
    pub fn silent() -> Self {
        Self::default()
    }

    /// # Panics
    /// サンプル数が奇数（ステレオでない）の場合。
    pub fn from_interleaved_stereo(samples: Vec<f32>) -> Self {
        assert!(
            samples.len().is_multiple_of(2),
            "ステレオのサンプル数は偶数です"
        );
        Self {
            samples: samples.into(),
        }
    }

    pub fn frames(&self) -> u64 {
        (self.samples.len() / 2) as u64
    }

    #[inline]
    fn frame(&self, index: u64) -> Option<(f32, f32)> {
        let i = usize::try_from(index).ok()?.checked_mul(2)?;
        Some((*self.samples.get(i)?, *self.samples.get(i + 1)?))
    }
}

/// ボイスの開始条件。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceStart {
    /// 素材表の添字。
    pub source: usize,
    /// 素材上の開始位置（フレーム）。
    pub position: u64,
    /// 再生を終える素材位置（ループしない場合）。
    pub end: u64,
    /// ループ範囲 `[開始, 終了)`。
    pub looping: Option<(u64, u64)>,
    pub gain: f32,
    /// 0 なら最初のフレームから最大音量。
    pub fade_in: u32,
}

/// 再生中のボイスを指すハンドル。スロットを再利用しても古いハンドルは無効になる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceHandle {
    slot: u32,
    generation: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    active: bool,
    generation: u32,
    source: usize,
    position: u64,
    end: u64,
    looping: Option<(u64, u64)>,
    gain: f32,
    envelope: f32,
    target: f32,
    step: f32,
    remaining: u32,
    releasing: bool,
}

impl Voice {
    fn ramp_to(&mut self, target: f32, frames: u32) {
        self.target = target;
        if frames == 0 {
            self.envelope = target;
            self.remaining = 0;
            self.step = 0.0;
        } else {
            self.remaining = frames;
            self.step = (target - self.envelope) / frames as f32;
        }
    }
}

/// 固定スロット数のミキサー。
#[derive(Debug)]
pub struct Mixer {
    voices: Vec<Voice>,
    dropped: u64,
}

impl Mixer {
    pub fn with_capacity(voices: usize) -> Self {
        Self {
            voices: vec![Voice::default(); voices],
            dropped: 0,
        }
    }

    /// 空きスロットがなく開始できなかったボイス数。
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    pub fn is_playing(&self, handle: VoiceHandle) -> bool {
        self.voice(handle).is_some()
    }

    fn voice(&self, handle: VoiceHandle) -> Option<&Voice> {
        self.voices
            .get(handle.slot as usize)
            .filter(|v| v.active && v.generation == handle.generation)
    }

    fn voice_mut(&mut self, handle: VoiceHandle) -> Option<&mut Voice> {
        self.voices
            .get_mut(handle.slot as usize)
            .filter(|v| v.active && v.generation == handle.generation)
    }

    /// ボイスを開始する。空きがない場合は `None`。
    pub fn start(&mut self, start: VoiceStart) -> Option<VoiceHandle> {
        let Some(slot) = self.voices.iter().position(|v| !v.active) else {
            self.dropped += 1;
            return None;
        };
        let voice = &mut self.voices[slot];
        let generation = voice.generation.wrapping_add(1);
        *voice = Voice {
            active: true,
            generation,
            source: start.source,
            position: start.position,
            end: start.end,
            looping: start.looping.filter(|(a, b)| a < b),
            gain: start.gain,
            envelope: if start.fade_in == 0 { 1.0 } else { 0.0 },
            ..Voice::default()
        };
        voice.ramp_to(1.0, start.fade_in);
        Some(VoiceHandle {
            slot: slot as u32,
            generation,
        })
    }

    /// `fade` フレームかけて音量を 0 にし、その後スロットを解放する。
    pub fn release(&mut self, handle: VoiceHandle, fade: u32) {
        if let Some(voice) = self.voice_mut(handle) {
            voice.releasing = true;
            voice.ramp_to(0.0, fade);
            if fade == 0 {
                voice.active = false;
            }
        }
    }

    /// すべてのボイスを止める。
    pub fn release_all(&mut self, fade: u32) {
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            voice.releasing = true;
            voice.ramp_to(0.0, fade);
            if fade == 0 {
                voice.active = false;
            }
        }
    }

    /// 全ボイスを `out`（ステレオ・インターリーブ）へ加算する。
    pub fn render_add(&mut self, sources: &[SourceBuffer], out: &mut [f32]) {
        let frames = out.len() / 2;
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            let Some(source) = sources.get(voice.source) else {
                voice.active = false;
                continue;
            };
            for frame in 0..frames {
                if voice.looping.is_none() && voice.position >= voice.end {
                    voice.active = false;
                    break;
                }
                let gain = voice.gain * voice.envelope;
                if gain != 0.0
                    && let Some((left, right)) = source.frame(voice.position)
                {
                    out[frame * 2] += left * gain;
                    out[frame * 2 + 1] += right * gain;
                }

                if voice.remaining > 0 {
                    voice.remaining -= 1;
                    voice.envelope = if voice.remaining == 0 {
                        voice.target
                    } else {
                        voice.envelope + voice.step
                    };
                }
                if voice.releasing && voice.remaining == 0 {
                    voice.active = false;
                    break;
                }

                voice.position += 1;
                if let Some((loop_start, loop_end)) = voice.looping
                    && voice.position >= loop_end
                {
                    voice.position = loop_start;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant(frames: usize, value: f32) -> SourceBuffer {
        SourceBuffer::from_interleaved_stereo(vec![value; frames * 2])
    }

    fn counter(frames: usize) -> SourceBuffer {
        SourceBuffer::from_interleaved_stereo(
            (0..frames).flat_map(|i| [i as f32, -(i as f32)]).collect(),
        )
    }

    fn left(out: &[f32]) -> Vec<f32> {
        out.iter().step_by(2).copied().collect()
    }

    #[test]
    fn plays_from_offset_and_stops_at_end() {
        let sources = [counter(10)];
        let mut mixer = Mixer::with_capacity(4);
        mixer.start(VoiceStart {
            source: 0,
            position: 3,
            end: 6,
            looping: None,
            gain: 1.0,
            fade_in: 0,
        });
        let mut out = vec![0.0; 10];
        mixer.render_add(&sources, &mut out);
        assert_eq!(left(&out), vec![3.0, 4.0, 5.0, 0.0, 0.0]);
        assert_eq!(out[1], -3.0);
        assert_eq!(mixer.active_voices(), 0);
    }

    #[test]
    fn loop_wraps_without_gap() {
        let sources = [counter(8)];
        let mut mixer = Mixer::with_capacity(1);
        mixer.start(VoiceStart {
            source: 0,
            position: 2,
            end: 8,
            looping: Some((2, 5)),
            gain: 1.0,
            fade_in: 0,
        });
        let mut out = vec![0.0; 16];
        // ブロックを分けても結果が同じ
        mixer.render_add(&sources, &mut out[..6]);
        mixer.render_add(&sources, &mut out[6..]);
        assert_eq!(left(&out), vec![2.0, 3.0, 4.0, 2.0, 3.0, 4.0, 2.0, 3.0]);
    }

    #[test]
    fn linear_fade_in_and_release() {
        let sources = [constant(100, 1.0)];
        let mut mixer = Mixer::with_capacity(1);
        let h = mixer
            .start(VoiceStart {
                source: 0,
                position: 0,
                end: 100,
                looping: None,
                gain: 1.0,
                fade_in: 4,
            })
            .unwrap();
        let mut out = vec![0.0; 12];
        mixer.render_add(&sources, &mut out);
        assert_eq!(left(&out), vec![0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);

        mixer.release(h, 2);
        let mut out = vec![0.0; 8];
        mixer.render_add(&sources, &mut out);
        assert_eq!(left(&out), vec![1.0, 0.5, 0.0, 0.0]);
        assert!(!mixer.is_playing(h));
    }

    #[test]
    fn stale_handles_do_not_touch_new_voices() {
        let mut mixer = Mixer::with_capacity(1);
        let start = VoiceStart {
            source: 0,
            position: 0,
            end: 100,
            looping: None,
            gain: 0.5,
            fade_in: 0,
        };
        let old = mixer.start(start).unwrap();
        mixer.release(old, 0);
        let new = mixer.start(start).unwrap();
        mixer.release(old, 0);
        assert!(mixer.is_playing(new));
        assert!(mixer.start(start).is_none());
        assert_eq!(mixer.dropped(), 1);
    }
}
