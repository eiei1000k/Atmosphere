//! IAMF のデコードと描画（オフライン・全長）。
//!
//! 対応範囲（段階③）:
//! - コーデック: LPCM（16 / 24 / 32 bit、リトル / ビッグエンディアン）
//! - オーディオ要素: チャンネルベースの単一層（Mono〜7.1.4、3.1.2、バイノーラル）
//! - ミックス: 複数のサブミックス・複数要素、要素 / 出力ミックスゲイン（Step / Linear / Bezier）
//! - 出力: ROAR でステレオ・各スピーカー配置・バイノーラルへ描画
//! - トリミング: Audio Frame の先頭 / 末尾トリミングを適用
//!
//! ラウドネス正規化は行わない（描画結果は参照デコーダーの正解 WAV と同じ水準）。
//! リミッターは既定で無効（有効にすると出力ミックスゲインの後段ではなく前段で働く）。

use std::collections::HashMap;

use aom_roar::{
    AudioElementConfig, BinauralFilterProfile, ChannelBasedConfig, Config, ElementRenderingConfig,
    HeadphonesRenderingMode, PlanarBufferMut, PlanarBufferRef, RoarRenderer, SampleRate, Samples,
};

use crate::IamfError;
use crate::descriptors::{Codec, ElementKind, MixGainDefinition, MixPresentation};
use crate::layout::{LoudspeakerLayout, OutputTarget};
use crate::obu::ObuType;
use crate::parameters::{GainTimeline, ParamKind, ParamRegistry, apply_parameter_block};
use crate::stream::IamfStream;

/// デコードの指定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodeOptions {
    /// 使うミックスプレゼンテーション。`None` なら処理できる最初のもの。
    pub mix_presentation_id: Option<u32>,
    pub target: OutputTarget,
    /// ROAR の出力リミッター。
    pub limiter: bool,
    /// バイノーラル出力のとき、`headphones_rendering_mode = stereo` の要素もバイノーラル化する。
    pub force_binaural: bool,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            mix_presentation_id: None,
            target: OutputTarget::STEREO,
            limiter: false,
            force_binaural: false,
        }
    }
}

/// 描画結果。
#[derive(Clone, Debug)]
pub struct Rendered {
    pub sample_rate: u32,
    pub channels: usize,
    /// インターリーブ PCM（トリミング後）。
    pub samples: Vec<f32>,
    pub mix_presentation_id: u32,
    pub target: OutputTarget,
    pub frame_size: usize,
    pub temporal_units: usize,
    /// トリミング前のサンプル数（チャンネルあたり）。
    pub untrimmed_frames: u64,
    pub trimmed_at_start: u64,
    pub trimmed_at_end: u64,
    pub notes: Vec<String>,
}

impl Rendered {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }
}

/// ミックスプレゼンテーションを処理できるか。できない場合は理由。
pub fn check_support(stream: &IamfStream<'_>, mix: &MixPresentation) -> Result<(), String> {
    let mut format: Option<(u32, u32)> = None;
    for sub in &mix.sub_mixes {
        for e in &sub.elements {
            let element = stream
                .audio_element(e.element_id)
                .ok_or_else(|| format!("オーディオ要素 {} がありません", e.element_id))?;
            match element.kind {
                ElementKind::ChannelBased => {}
                ElementKind::SceneBased => return Err("シーンベース（Ambisonics）は未対応".into()),
                ElementKind::ObjectBased => return Err("オブジェクトベースは未対応".into()),
                ElementKind::Reserved(k) => return Err(format!("予約された要素種別 {k}")),
            }
            if element.layers.len() != 1 {
                return Err(format!(
                    "スケーラブル構成（{} 層）は未対応",
                    element.layers.len()
                ));
            }
            let layer = &element.layers[0];
            let channels = layer
                .layout
                .channels()
                .ok_or_else(|| format!("スピーカー配置 {} は未対応", layer.layout.name()))?;
            let coded = usize::from(layer.coupled_substream_count) * 2
                + usize::from(layer.substream_count - layer.coupled_substream_count);
            if coded != channels {
                return Err(format!(
                    "サブストリームのチャンネル数 {coded} が配置 {} と一致しません",
                    layer.layout.name()
                ));
            }
            let codec = stream
                .codec_config(element.codec_config_id)
                .ok_or_else(|| format!("Codec Config {} がありません", element.codec_config_id))?;
            let Codec::Lpcm { sample_rate, .. } = codec.codec else {
                return Err(format!("コーデック {} は未対応", codec.codec.name()));
            };
            let this = (sample_rate, codec.num_samples_per_frame);
            if format.is_some_and(|f| f != this) {
                return Err("要素ごとにサンプルレートかフレーム長が異なります".into());
            }
            format = Some(this);
        }
    }
    if format.is_none() {
        return Err("オーディオ要素がありません".into());
    }
    Ok(())
}

struct ElementPlan {
    element_id: u32,
    layout: LoudspeakerLayout,
    mix_gain: MixGainDefinition,
    /// （サブストリーム ID、ビットストリーム上の先頭チャンネル、チャンネル数）
    substreams: Vec<(u32, usize, usize)>,
    little_endian: bool,
    sample_size: u8,
    /// 描画器順のチャンネルごとのバッファ。
    inputs: Vec<Vec<f32>>,
}

/// 1 サブストリームの 1 フレーム。
#[derive(Clone, Copy)]
struct FrameRef<'a> {
    data: &'a [u8],
    trim_at_start: u32,
    trim_at_end: u32,
}

struct SubMixPlan {
    elements: Vec<ElementPlan>,
    output_mix_gain: MixGainDefinition,
}

fn roar_error(context: &str) -> impl Fn(aom_roar::OarError) -> IamfError + '_ {
    move |e| IamfError::Render(format!("{context}: {e}"))
}

fn headphones_mode(code: u8, force_binaural: bool) -> HeadphonesRenderingMode {
    match code {
        0 if force_binaural => HeadphonesRenderingMode::WorldLocked,
        0 => HeadphonesRenderingMode::WorldLockedRestricted,
        1 => HeadphonesRenderingMode::WorldLocked,
        2 => HeadphonesRenderingMode::HeadLocked,
        _ => HeadphonesRenderingMode::Reserved,
    }
}

fn filter_profile(code: u8) -> BinauralFilterProfile {
    match code {
        1 => BinauralFilterProfile::Direct,
        2 => BinauralFilterProfile::Reverberant,
        _ => BinauralFilterProfile::Ambient,
    }
}

fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// LPCM の 1 フレームを、描画器順のチャンネルバッファへ書き込む。
fn decode_lpcm(
    data: &[u8],
    little_endian: bool,
    sample_size: u8,
    channels: usize,
    destination: &mut [Vec<f32>],
    targets: &[usize],
    frame_size: usize,
) -> Result<usize, IamfError> {
    let bytes_per_sample = usize::from(sample_size / 8);
    let stride = bytes_per_sample * channels;
    if !data.len().is_multiple_of(stride) {
        return Err(IamfError::Invalid(format!(
            "LPCM フレームの長さ {} がサンプル境界に揃っていません",
            data.len()
        )));
    }
    let samples = data.len() / stride;
    if samples > frame_size {
        return Err(IamfError::Invalid(format!(
            "LPCM フレームのサンプル数 {samples} が num_samples_per_frame {frame_size} を超えます"
        )));
    }
    let scale = 1.0 / (1u64 << (sample_size - 1)) as f64;
    for (s, chunk) in data.chunks_exact(stride).enumerate() {
        for (c, bytes) in chunk.chunks_exact(bytes_per_sample).enumerate() {
            let mut raw: i64 = 0;
            for k in 0..bytes_per_sample {
                let byte = if little_endian {
                    bytes[bytes_per_sample - 1 - k]
                } else {
                    bytes[k]
                };
                raw = (raw << 8) | i64::from(byte);
            }
            // 符号拡張
            let shift = 64 - u32::from(sample_size);
            let value = (raw << shift) >> shift;
            destination[targets[c]][s] = (value as f64 * scale) as f32;
        }
    }
    for &t in targets {
        destination[t][samples..].fill(0.0);
    }
    Ok(samples)
}

/// 全長をデコードして描画する。
pub fn decode(stream: &IamfStream<'_>, options: &DecodeOptions) -> Result<Rendered, IamfError> {
    // ミックスの選択
    let mix = match options.mix_presentation_id {
        Some(id) => {
            let mix = stream
                .mix_presentations
                .iter()
                .find(|m| m.id == id)
                .ok_or_else(|| {
                    IamfError::Invalid(format!("ミックスプレゼンテーション {id} がありません"))
                })?;
            check_support(stream, mix).map_err(IamfError::Unsupported)?;
            mix
        }
        None => {
            let mut reasons = Vec::new();
            let mut chosen = None;
            for mix in &stream.mix_presentations {
                match check_support(stream, mix) {
                    Ok(()) => {
                        chosen = Some(mix);
                        break;
                    }
                    Err(reason) => reasons.push(format!("ミックス {}: {reason}", mix.id)),
                }
            }
            chosen.ok_or_else(|| {
                IamfError::Unsupported(if reasons.is_empty() {
                    "ミックスプレゼンテーションがありません".into()
                } else {
                    reasons.join(" / ")
                })
            })?
        }
    };

    let output_layout = options.target.roar_output().ok_or_else(|| {
        IamfError::Unsupported(format!("出力 {} は未対応", options.target.name()))
    })?;
    let out_channels = output_layout.channels().get();
    let mut notes = Vec::new();

    // 要素の構成
    let mut sample_rate = 0;
    let mut frame_size = 0;
    let mut sub_plans = Vec::new();
    for sub in &mix.sub_mixes {
        let mut elements = Vec::new();
        for e in &sub.elements {
            let element = stream
                .audio_element(e.element_id)
                .expect("check_support 済み");
            let codec = stream
                .codec_config(element.codec_config_id)
                .expect("check_support 済み");
            let Codec::Lpcm {
                little_endian,
                sample_size,
                sample_rate: rate,
            } = codec.codec
            else {
                unreachable!("check_support 済み");
            };
            sample_rate = rate;
            frame_size = codec.num_samples_per_frame as usize;
            let layer = &element.layers[0];
            if layer.output_gain.is_some() {
                notes.push(format!(
                    "要素 {} の output_gain は単一層では適用していません",
                    element.id
                ));
            }
            let layout = layer.layout;
            let channels = layout.channels().expect("check_support 済み");
            let mut substreams = Vec::new();
            let mut offset = 0;
            for (i, id) in element.substream_ids.iter().enumerate() {
                let n = if i < usize::from(layer.coupled_substream_count) {
                    2
                } else {
                    1
                };
                substreams.push((*id, offset, n));
                offset += n;
            }
            elements.push(ElementPlan {
                element_id: element.id,
                layout,
                mix_gain: e.mix_gain.clone(),
                substreams,
                little_endian,
                sample_size,
                inputs: vec![vec![0.0; frame_size]; channels],
            });
        }
        sub_plans.push(SubMixPlan {
            elements,
            output_mix_gain: sub.output_mix_gain.clone(),
        });
    }

    // 描画器（サブミックスごと）
    let samples = Samples::new(frame_size as u32).map_err(roar_error("フレーム長"))?;
    let config = Config::new(
        output_layout,
        samples,
        SampleRate::new(sample_rate).map_err(roar_error("サンプルレート"))?,
    )
    .map_err(roar_error("描画設定"))?;
    let mut renderers = Vec::new();
    for (sub, plan) in mix.sub_mixes.iter().zip(&sub_plans) {
        let mut renderer = RoarRenderer::create(&config).map_err(roar_error("描画器の作成"))?;
        renderer
            .enable_limiter(options.limiter)
            .map_err(roar_error("リミッター"))?;
        let group = renderer.add_audio_group().map_err(roar_error("グループ"))?;
        for (e, element) in sub.elements.iter().zip(&plan.elements) {
            let rendering_config =
                (options.target == OutputTarget::Binaural).then(|| ElementRenderingConfig {
                    headphones_rendering_mode: headphones_mode(
                        e.headphones_rendering_mode,
                        options.force_binaural,
                    ),
                    binaural_filter_profile: filter_profile(e.binaural_filter_profile),
                });
            let input = element.layout.roar_input().expect("check_support 済み");
            renderer
                .add_element(
                    group,
                    element.element_id,
                    &AudioElementConfig::ChannelBased(ChannelBasedConfig {
                        layout: input,
                        downmix_info: None,
                        rendering_config,
                    }),
                )
                .map_err(roar_error("要素の追加"))?;
        }
        renderers.push(renderer);
    }

    // パラメーターとフレームの収集
    let mut registry = ParamRegistry::default();
    for sub in &mix.sub_mixes {
        for e in &sub.elements {
            registry.insert(&e.mix_gain.param, ParamKind::MixGain);
        }
        registry.insert(&sub.output_mix_gain.param, ParamKind::MixGain);
    }
    for element in &stream.audio_elements {
        if let Some(def) = &element.demixing {
            registry.insert(def, ParamKind::Demixing);
        }
        if let Some(def) = &element.recon_gain {
            registry.insert(def, ParamKind::ReconGain);
        }
    }
    let mut timelines: HashMap<u32, GainTimeline> = HashMap::new();
    let mut frames: HashMap<u32, Vec<FrameRef<'_>>> = HashMap::new();
    for obu in &stream.data_obus {
        match obu.obu_type {
            ObuType::ParameterBlock => {
                apply_parameter_block(obu.payload, &registry, &mut timelines)?;
            }
            t if t.is_audio_frame() => {
                let (id, data) = IamfStream::frame_of(obu)?;
                frames.entry(id).or_default().push(FrameRef {
                    data,
                    trim_at_start: obu.trim_at_start,
                    trim_at_end: obu.trim_at_end,
                });
            }
            _ => {}
        }
    }
    let needed: Vec<u32> = sub_plans
        .iter()
        .flat_map(|s| s.elements.iter())
        .flat_map(|e| e.substreams.iter().map(|(id, _, _)| *id))
        .collect();
    let counts: Vec<usize> = needed
        .iter()
        .map(|id| frames.get(id).map_or(0, Vec::len))
        .collect();
    let temporal_units = counts.iter().copied().min().unwrap_or(0);
    if counts.iter().any(|&c| c != temporal_units) {
        notes.push(format!(
            "サブストリームごとのフレーム数が揃っていません（{counts:?}）。短い方に合わせました"
        ));
    }

    // 描画
    let mut output = Vec::with_capacity(temporal_units * frame_size * out_channels);
    let mut mixed = vec![vec![0.0f32; frame_size]; out_channels];
    let mut sub_output = vec![vec![0.0f32; frame_size]; out_channels];
    let gain_at = |def: &MixGainDefinition, sample: u64| -> f32 {
        let db = timelines
            .get(&def.param.parameter_id)
            .map_or(def.default_db, |t| {
                t.db_at(sample, sample_rate, def.default_db)
            });
        db_to_linear(db)
    };
    let (mut trimmed_at_start, mut trimmed_at_end) = (0u64, 0u64);
    // トリミング量は最初のサブストリームのフレームから読む（同じ時間単位では全サブストリーム共通）
    let first_substream = needed.first().map_or(&[][..], |id| frames[id].as_slice());
    for (tu, first) in first_substream.iter().enumerate().take(temporal_units) {
        let tu_start = (tu * frame_size) as u64;
        let (trim_start, trim_end) = (first.trim_at_start, first.trim_at_end);
        for row in &mut mixed {
            row.fill(0.0);
        }
        for (plan, renderer) in sub_plans.iter_mut().zip(&mut renderers) {
            for element in &mut plan.elements {
                for &(id, offset, n) in &element.substreams {
                    let data = frames[&id][tu].data;
                    let targets: Vec<usize> = (offset..offset + n)
                        .map(|c| element.layout.bitstream_to_render_index(c))
                        .collect();
                    decode_lpcm(
                        data,
                        element.little_endian,
                        element.sample_size,
                        n,
                        &mut element.inputs,
                        &targets,
                        frame_size,
                    )?;
                }
                for i in 0..frame_size {
                    let g = gain_at(&element.mix_gain, tu_start + i as u64);
                    if g != 1.0 {
                        for channel in &mut element.inputs {
                            channel[i] *= g;
                        }
                    }
                }
            }
            let refs: Vec<Vec<&[f32]>> = plan
                .elements
                .iter()
                .map(|e| e.inputs.iter().map(Vec::as_slice).collect())
                .collect();
            let mut buffers = Vec::with_capacity(refs.len());
            for (element, channel_refs) in plan.elements.iter().zip(&refs) {
                buffers.push((
                    element.element_id,
                    PlanarBufferRef::new(channel_refs, channel_refs.len(), samples)
                        .map_err(roar_error("入力バッファ"))?,
                ));
            }
            let mut out_refs: Vec<&mut [f32]> =
                sub_output.iter_mut().map(Vec::as_mut_slice).collect();
            let mut out = PlanarBufferMut::new(&mut out_refs, out_channels, samples)
                .map_err(roar_error("出力バッファ"))?;
            renderer
                .render(&buffers, &mut out)
                .map_err(roar_error("描画"))?;
            for i in 0..frame_size {
                let g = gain_at(&plan.output_mix_gain, tu_start + i as u64);
                for (m, s) in mixed.iter_mut().zip(&sub_output) {
                    m[i] += s[i] * g;
                }
            }
        }

        let start = (trim_start as usize).min(frame_size);
        let end = frame_size.saturating_sub(trim_end as usize).max(start);
        trimmed_at_start += start as u64;
        trimmed_at_end += (frame_size - end) as u64;
        for i in start..end {
            for channel in &mixed {
                output.push(channel[i]);
            }
        }
    }

    Ok(Rendered {
        sample_rate,
        channels: out_channels,
        samples: output,
        mix_presentation_id: mix.id,
        target: options.target,
        frame_size,
        temporal_units,
        untrimmed_frames: (temporal_units * frame_size) as u64,
        trimmed_at_start,
        trimmed_at_end,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpcm_sign_extension_and_endianness() {
        let mut out = vec![vec![0.0; 4]; 2];
        // 24 bit LE ステレオ 1 サンプル: L = -1 (0xffffff), R = 0x400000 (= 0.5)
        let data = [0xff, 0xff, 0xff, 0x00, 0x00, 0x40];
        let n = decode_lpcm(&data, true, 24, 2, &mut out, &[0, 1], 4).unwrap();
        assert_eq!(n, 1);
        assert_eq!(out[0][0], -1.0 / 8_388_608.0);
        assert_eq!(out[1][0], 0.5);
        assert_eq!(out[0][1..], [0.0; 3]);
        // 16 bit BE モノラル: 0x8000 = -1.0
        let mut out = vec![vec![0.0; 2]; 1];
        decode_lpcm(&[0x80, 0x00, 0x7f, 0xff], false, 16, 1, &mut out, &[0], 2).unwrap();
        assert_eq!(out[0][0], -1.0);
        assert!((out[0][1] - 0.999_97).abs() < 1e-4);
    }
}
