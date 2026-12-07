//! 最小の IAMF 書き出し（LPCM 16 bit・ステレオ 1 要素）。
//!
//! 試験と検証のための簡易版。製品の書き出し（段階④以降の IAMF 出力）では、
//! 公式ツール（iamf-tools）で作った素材との照合を経てから使う。

use crate::bits::write_leb128;
use crate::layout::OutputTarget;
use crate::obu::write_obu;

/// 書き出す内容。
#[derive(Clone, Debug)]
pub struct LpcmStereoSpec {
    pub sample_rate: u32,
    pub frame_size: u32,
    /// インターリーブのステレオ 16 bit サンプル。先頭 `trim_at_start` フレームは捨てられる前提の素材。
    pub samples: Vec<i16>,
    pub trim_at_start: u32,
    pub element_mix_gain_db: f32,
    pub output_mix_gain_db: f32,
    /// 0 = ステレオ、1 = バイノーラル（ワールドロック）。
    pub headphones_rendering_mode: u8,
    pub layouts: Vec<OutputTarget>,
}

fn q7_8(db: f32) -> [u8; 2] {
    ((db * 256.0).round() as i16).to_be_bytes()
}

fn mix_gain(out: &mut Vec<u8>, parameter_id: u32, rate: u32, db: f32) {
    write_leb128(out, parameter_id);
    write_leb128(out, rate);
    out.push(0x80); // param_definition_mode = 1（時間割りはブロック側）
    out.extend_from_slice(&q7_8(db));
}

/// IA シーケンスを組み立てる。
pub fn write_lpcm_stereo(spec: &LpcmStereoSpec) -> Vec<u8> {
    let mut out = Vec::new();
    // IA Sequence Header（Simple / Simple）
    let mut p = b"iamf".to_vec();
    p.extend_from_slice(&[0, 0]);
    write_obu(&mut out, 31, None, &p);
    // Codec Config
    let mut p = Vec::new();
    write_leb128(&mut p, 0);
    p.extend_from_slice(b"ipcm");
    write_leb128(&mut p, spec.frame_size);
    p.extend_from_slice(&0i16.to_be_bytes());
    p.extend_from_slice(&[1, 16]);
    p.extend_from_slice(&spec.sample_rate.to_be_bytes());
    write_obu(&mut out, 0, None, &p);
    // Audio Element（チャンネルベース、ステレオ 1 層、結合サブストリーム 1 本）
    let mut p = Vec::new();
    write_leb128(&mut p, 1);
    p.push(0x00);
    write_leb128(&mut p, 0);
    write_leb128(&mut p, 1);
    write_leb128(&mut p, 0);
    write_leb128(&mut p, 0);
    p.push(1 << 5);
    p.extend_from_slice(&[1 << 4, 1, 1]);
    write_obu(&mut out, 1, None, &p);
    // Mix Presentation
    let mut p = Vec::new();
    write_leb128(&mut p, 42);
    write_leb128(&mut p, 0);
    write_leb128(&mut p, 1);
    write_leb128(&mut p, 1);
    write_leb128(&mut p, 1);
    p.push(spec.headphones_rendering_mode << 6);
    write_leb128(&mut p, 0);
    mix_gain(&mut p, 100, spec.sample_rate, spec.element_mix_gain_db);
    mix_gain(&mut p, 101, spec.sample_rate, spec.output_mix_gain_db);
    write_leb128(&mut p, spec.layouts.len() as u32);
    for layout in &spec.layouts {
        match layout {
            OutputTarget::SoundSystem(code) => p.push((2 << 6) | (code << 2)),
            OutputTarget::Binaural => p.push(3 << 6),
        }
        p.extend_from_slice(&[0, 0, 0, 0, 0]);
    }
    write_obu(&mut out, 2, None, &p);

    // Audio Frame（暗黙の ID 0）
    let frame = spec.frame_size as usize;
    let total = spec.samples.len() / 2;
    let frames = total.div_ceil(frame).max(1);
    for f in 0..frames {
        let mut data = Vec::with_capacity(frame * 4);
        for i in 0..frame {
            let index = f * frame + i;
            let (l, r) = if index < total {
                (spec.samples[index * 2], spec.samples[index * 2 + 1])
            } else {
                (0, 0)
            };
            data.extend_from_slice(&l.to_le_bytes());
            data.extend_from_slice(&r.to_le_bytes());
        }
        let start = if f == 0 { spec.trim_at_start } else { 0 };
        let end = if f == frames - 1 {
            (frames * frame - total) as u32
        } else {
            0
        };
        let trim = (start > 0 || end > 0).then_some((end, start));
        write_obu(&mut out, 6, trim, &data);
    }
    out
}
