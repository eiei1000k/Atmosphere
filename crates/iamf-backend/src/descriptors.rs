//! 記述子 OBU（IA Sequence Header / Codec Config / Audio Element / Mix Presentation）。
//!
//! 構文は IAMF 仕様と参照実装（iamf-tools `iamf/obu/`）に合わせている。
//! 対応外の部分（Opus・AAC・FLAC の詳細、シーンベース・オブジェクトベースの設定など）は
//! 種類だけを記録し、OBU の長さで読み飛ばす。

use crate::IamfError;
use crate::bits::BitReader;
use crate::layout::{LoudspeakerLayout, OutputTarget};

pub const IA_CODE: u32 = u32::from_be_bytes(*b"iamf");
pub const CODEC_OPUS: u32 = u32::from_be_bytes(*b"Opus");
pub const CODEC_FLAC: u32 = u32::from_be_bytes(*b"fLaC");
pub const CODEC_LPCM: u32 = u32::from_be_bytes(*b"ipcm");
pub const CODEC_AAC: u32 = u32::from_be_bytes(*b"mp4a");

/// プロファイル名。
pub fn profile_name(profile: u8) -> &'static str {
    match profile {
        0 => "Simple",
        1 => "Base",
        2 => "Base-Enhanced",
        3 => "Base-Advanced",
        4 => "Advanced-1",
        5 => "Advanced-2",
        _ => "Reserved",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceHeader {
    pub primary_profile: u8,
    pub additional_profile: u8,
}

impl SequenceHeader {
    pub fn parse(payload: &[u8]) -> Result<Self, IamfError> {
        let mut r = BitReader::new(payload, "IA Sequence Header");
        let code = r.read_u32()?;
        if code != IA_CODE {
            return Err(IamfError::Invalid(
                "ia_code が 'iamf' ではありません".into(),
            ));
        }
        Ok(Self {
            primary_profile: r.read_u8()?,
            additional_profile: r.read_u8()?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Codec {
    Lpcm {
        little_endian: bool,
        sample_size: u8,
        sample_rate: u32,
    },
    Opus {
        output_channel_count: u8,
        pre_skip: u16,
        input_sample_rate: u32,
    },
    Flac,
    Aac,
    Unknown(u32),
}

impl Codec {
    pub fn name(&self) -> String {
        match self {
            Self::Lpcm {
                sample_size,
                little_endian,
                ..
            } => format!(
                "LPCM {sample_size} bit {}",
                if *little_endian { "LE" } else { "BE" }
            ),
            Self::Opus { .. } => "Opus".into(),
            Self::Flac => "FLAC".into(),
            Self::Aac => "AAC-LC".into(),
            Self::Unknown(id) => format!("不明 (0x{id:08x})"),
        }
    }

    /// 出力サンプルレート（分かる場合）。
    pub fn sample_rate(&self) -> Option<u32> {
        match self {
            Self::Lpcm { sample_rate, .. } => Some(*sample_rate),
            // Opus のデコード出力は常に 48 kHz
            Self::Opus { .. } => Some(48_000),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodecConfig {
    pub id: u32,
    pub codec: Codec,
    pub num_samples_per_frame: u32,
    pub audio_roll_distance: i16,
}

impl CodecConfig {
    pub fn parse(payload: &[u8]) -> Result<Self, IamfError> {
        let mut r = BitReader::new(payload, "Codec Config");
        let id = r.read_leb128()?;
        let codec_id = r.read_u32()?;
        let num_samples_per_frame = r.read_leb128()?;
        if num_samples_per_frame == 0 {
            return Err(IamfError::Invalid("num_samples_per_frame が 0 です".into()));
        }
        let audio_roll_distance = r.read_i16()?;
        let codec = match codec_id {
            CODEC_LPCM => {
                let flags = r.read_u8()?;
                let sample_size = r.read_u8()?;
                let sample_rate = r.read_u32()?;
                if !matches!(sample_size, 16 | 24 | 32) {
                    return Err(IamfError::Invalid(format!(
                        "LPCM の sample_size {sample_size} は不正です"
                    )));
                }
                Codec::Lpcm {
                    little_endian: flags & 1 == 1,
                    sample_size,
                    sample_rate,
                }
            }
            CODEC_OPUS => {
                let _version = r.read_u8()?;
                let output_channel_count = r.read_u8()?;
                let pre_skip = r.read_u16()?;
                let input_sample_rate = r.read_u32()?;
                Codec::Opus {
                    output_channel_count,
                    pre_skip,
                    input_sample_rate,
                }
            }
            CODEC_FLAC => Codec::Flac,
            CODEC_AAC => Codec::Aac,
            other => Codec::Unknown(other),
        };
        Ok(Self {
            id,
            codec,
            num_samples_per_frame,
            audio_roll_distance,
        })
    }
}

/// パラメーターの時間割り（サブブロック）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub duration: u32,
    pub constant_subblock_duration: u32,
    /// `constant_subblock_duration == 0` のときの各サブブロックの長さ。
    pub subblock_durations: Vec<u32>,
}

impl Schedule {
    /// サブブロックの長さの列。
    pub fn durations(&self) -> Vec<u32> {
        if self.constant_subblock_duration == 0 {
            return self.subblock_durations.clone();
        }
        let mut out = Vec::new();
        let mut left = self.duration;
        while left > 0 {
            let d = left.min(self.constant_subblock_duration);
            out.push(d);
            left -= d;
        }
        out
    }
}

/// `param_definition()` の共通部分。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamDefinition {
    pub parameter_id: u32,
    pub parameter_rate: u32,
    /// `param_definition_mode == 0` のとき、時間割りは定義側にある。
    pub schedule: Option<Schedule>,
}

impl ParamDefinition {
    fn parse(r: &mut BitReader<'_>) -> Result<Self, IamfError> {
        let parameter_id = r.read_leb128()?;
        let parameter_rate = r.read_leb128()?;
        let mode = r.read_bits(1)?;
        r.read_bits(7)?;
        if parameter_rate == 0 {
            return Err(IamfError::Invalid("parameter_rate が 0 です".into()));
        }
        let schedule = if mode == 0 {
            let duration = r.read_leb128()?;
            let constant_subblock_duration = r.read_leb128()?;
            let mut subblock_durations = Vec::new();
            if constant_subblock_duration == 0 {
                let num = r.read_leb128()?;
                if num == 0 || num > duration {
                    return Err(IamfError::Invalid("num_subblocks が不正です".into()));
                }
                for _ in 0..num {
                    subblock_durations.push(r.read_leb128()?);
                }
            }
            Some(Schedule {
                duration,
                constant_subblock_duration,
                subblock_durations,
            })
        } else {
            None
        };
        Ok(Self {
            parameter_id,
            parameter_rate,
            schedule,
        })
    }
}

/// ミックスゲインの定義（既定値は dB）。
#[derive(Clone, Debug, PartialEq)]
pub struct MixGainDefinition {
    pub param: ParamDefinition,
    pub default_db: f32,
}

impl MixGainDefinition {
    fn parse(r: &mut BitReader<'_>) -> Result<Self, IamfError> {
        let param = ParamDefinition::parse(r)?;
        let default_db = q7_8(r.read_i16()?);
        Ok(Self { param, default_db })
    }
}

/// Q7.8 固定小数（dB など）。
pub fn q7_8(value: i16) -> f32 {
    f32::from(value) / 256.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    ChannelBased,
    SceneBased,
    ObjectBased,
    Reserved(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelLayer {
    pub layout: LoudspeakerLayout,
    pub output_gain: Option<(u8, f32)>,
    pub recon_gain_is_present: bool,
    pub substream_count: u8,
    pub coupled_substream_count: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioElement {
    pub id: u32,
    pub kind: ElementKind,
    pub codec_config_id: u32,
    pub substream_ids: Vec<u32>,
    /// 要素が持つパラメーター定義の種類（1 = Demixing、2 = Recon Gain、それ以外は拡張）。
    pub param_types: Vec<u32>,
    pub demixing: Option<ParamDefinition>,
    pub recon_gain: Option<ParamDefinition>,
    /// チャンネルベースの層（スケーラブル構成）。
    pub layers: Vec<ChannelLayer>,
}

impl AudioElement {
    pub fn parse(payload: &[u8]) -> Result<Self, IamfError> {
        let mut r = BitReader::new(payload, "Audio Element");
        let id = r.read_leb128()?;
        let kind = match r.read_bits(3)? as u8 {
            0 => ElementKind::ChannelBased,
            1 => ElementKind::SceneBased,
            2 => ElementKind::ObjectBased,
            other => ElementKind::Reserved(other),
        };
        r.read_bits(5)?;
        let codec_config_id = r.read_leb128()?;
        let num_substreams = r.read_leb128()?;
        let mut substream_ids = Vec::new();
        for _ in 0..num_substreams {
            substream_ids.push(r.read_leb128()?);
        }
        let num_parameters = r.read_leb128()?;
        let mut param_types = Vec::new();
        let (mut demixing, mut recon_gain) = (None, None);
        for _ in 0..num_parameters {
            let param_type = r.read_leb128()?;
            param_types.push(param_type);
            match param_type {
                0 => {
                    return Err(IamfError::Invalid(
                        "Audio Element に Mix Gain のパラメーターは置けません".into(),
                    ));
                }
                1 => {
                    let def = ParamDefinition::parse(&mut r)?;
                    // default_demixing_info_parameter_data: dmixp_mode(3) reserved(5) default_w(4) reserved(4)
                    r.read_bits(16)?;
                    demixing = Some(def);
                }
                2 => recon_gain = Some(ParamDefinition::parse(&mut r)?),
                _ => {
                    let size = r.read_leb128()? as usize;
                    r.read_bytes(size)?;
                }
            }
        }
        let mut layers = Vec::new();
        if kind == ElementKind::ChannelBased {
            let num_layers = r.read_bits(3)?;
            r.read_bits(5)?;
            if num_layers == 0 || num_layers > 6 {
                return Err(IamfError::Invalid(format!(
                    "num_layers {num_layers} は不正です"
                )));
            }
            for _ in 0..num_layers {
                let code = r.read_bits(4)? as u8;
                let output_gain_is_present = r.read_bool()?;
                let recon_gain_is_present = r.read_bool()?;
                r.read_bits(2)?;
                let substream_count = r.read_u8()?;
                let coupled_substream_count = r.read_u8()?;
                let output_gain = if output_gain_is_present {
                    let flags = r.read_bits(6)? as u8;
                    r.read_bits(2)?;
                    Some((flags, q7_8(r.read_i16()?)))
                } else {
                    None
                };
                let expanded = if code == 15 { Some(r.read_u8()?) } else { None };
                layers.push(ChannelLayer {
                    layout: LoudspeakerLayout::from_code(code, expanded),
                    output_gain,
                    recon_gain_is_present,
                    substream_count,
                    coupled_substream_count,
                });
            }
            let total: usize = layers.iter().map(|l| usize::from(l.substream_count)).sum();
            if total != substream_ids.len() {
                return Err(IamfError::Invalid(format!(
                    "層のサブストリーム数の合計 {total} が num_substreams {} と一致しません",
                    substream_ids.len()
                )));
            }
        }
        Ok(Self {
            id,
            kind,
            codec_config_id,
            substream_ids,
            param_types,
            demixing,
            recon_gain,
            layers,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubMixElement {
    pub element_id: u32,
    pub annotations: Vec<String>,
    /// 0 = ステレオ（バイノーラル化しない）、1 = ワールドロック、2 = ヘッドロック。
    pub headphones_rendering_mode: u8,
    pub binaural_filter_profile: u8,
    pub mix_gain: MixGainDefinition,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    pub info_type: u8,
    pub integrated_lufs: f32,
    pub digital_peak_db: f32,
    pub true_peak_db: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixLayout {
    /// 描画先。予約値のレイアウトは `None`。
    pub target: Option<OutputTarget>,
    pub loudness: Loudness,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubMix {
    pub elements: Vec<SubMixElement>,
    pub output_mix_gain: MixGainDefinition,
    pub layouts: Vec<MixLayout>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixPresentation {
    pub id: u32,
    pub languages: Vec<String>,
    pub annotations: Vec<String>,
    pub sub_mixes: Vec<SubMix>,
    /// IAMF v1.1 以降のタグ（`content_language` など）。
    pub tags: Vec<(String, String)>,
}

impl MixPresentation {
    pub fn parse(payload: &[u8]) -> Result<Self, IamfError> {
        let mut r = BitReader::new(payload, "Mix Presentation");
        let id = r.read_leb128()?;
        let count_label = r.read_leb128()?;
        if count_label > 256 {
            return Err(IamfError::Invalid("count_label が大きすぎます".into()));
        }
        let mut languages = Vec::new();
        for _ in 0..count_label {
            languages.push(r.read_string()?);
        }
        let mut annotations = Vec::new();
        for _ in 0..count_label {
            annotations.push(r.read_string()?);
        }
        let num_sub_mixes = r.read_leb128()?;
        if num_sub_mixes == 0 || num_sub_mixes > 28 {
            return Err(IamfError::Invalid(format!(
                "num_sub_mixes {num_sub_mixes} は不正です"
            )));
        }
        let mut sub_mixes = Vec::new();
        for _ in 0..num_sub_mixes {
            sub_mixes.push(Self::parse_sub_mix(&mut r, count_label)?);
        }
        // v1.1 以降: 残りがあれば mix_presentation_tags。読めなくても再生には影響しない。
        let mut tags = Vec::new();
        if r.bytes_remaining() > 0 {
            let mut t = r.clone();
            if let Ok(num_tags) = t.read_u8() {
                for _ in 0..num_tags {
                    match (t.read_string(), t.read_string()) {
                        (Ok(name), Ok(value)) => tags.push((name, value)),
                        _ => break,
                    }
                }
            }
        }
        Ok(Self {
            id,
            languages,
            annotations,
            sub_mixes,
            tags,
        })
    }

    fn parse_sub_mix(r: &mut BitReader<'_>, count_label: u32) -> Result<SubMix, IamfError> {
        let num_elements = r.read_leb128()?;
        let mut elements = Vec::new();
        for _ in 0..num_elements {
            let element_id = r.read_leb128()?;
            let mut annotations = Vec::new();
            for _ in 0..count_label {
                annotations.push(r.read_string()?);
            }
            // rendering_config
            let headphones_rendering_mode = r.read_bits(2)? as u8;
            let _element_gain_offset_flag = r.read_bool()?;
            let binaural_filter_profile = r.read_bits(2)? as u8;
            r.read_bits(3)?;
            let extension_size = r.read_leb128()? as usize;
            r.read_bytes(extension_size)?;
            let mix_gain = MixGainDefinition::parse(r)?;
            elements.push(SubMixElement {
                element_id,
                annotations,
                headphones_rendering_mode,
                binaural_filter_profile,
                mix_gain,
            });
        }
        let output_mix_gain = MixGainDefinition::parse(r)?;
        let num_layouts = r.read_leb128()?;
        let mut layouts = Vec::new();
        for _ in 0..num_layouts {
            let layout_type = r.read_bits(2)?;
            let target = match layout_type {
                2 => {
                    let sound_system = r.read_bits(4)? as u8;
                    r.read_bits(2)?;
                    (sound_system <= 14).then_some(OutputTarget::SoundSystem(sound_system))
                }
                3 => {
                    r.read_bits(6)?;
                    Some(OutputTarget::Binaural)
                }
                _ => {
                    r.read_bits(6)?;
                    None
                }
            };
            layouts.push(MixLayout {
                target,
                loudness: Self::parse_loudness(r)?,
            });
        }
        Ok(SubMix {
            elements,
            output_mix_gain,
            layouts,
        })
    }

    fn parse_loudness(r: &mut BitReader<'_>) -> Result<Loudness, IamfError> {
        let info_type = r.read_u8()?;
        let integrated_lufs = q7_8(r.read_i16()?);
        let digital_peak_db = q7_8(r.read_i16()?);
        let true_peak_db = if info_type & 0x01 != 0 {
            Some(q7_8(r.read_i16()?))
        } else {
            None
        };
        if info_type & 0x02 != 0 {
            let num_anchored = r.read_u8()?;
            for _ in 0..num_anchored {
                r.read_u8()?;
                r.read_i16()?;
            }
        }
        if info_type & 0xfc != 0 {
            let size = r.read_leb128()? as usize;
            r.read_bytes(size)?;
        }
        Ok(Loudness {
            info_type,
            integrated_lufs,
            digital_peak_db,
            true_peak_db,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lpcm_codec_config() {
        // id=200, "ipcm", frame=128, roll=0, LE, 16 bit, 16000 Hz
        let mut p = vec![0xc8, 0x01];
        p.extend_from_slice(b"ipcm");
        p.extend_from_slice(&[0x80, 0x01, 0, 0, 1, 16]);
        p.extend_from_slice(&16_000u32.to_be_bytes());
        let c = CodecConfig::parse(&p).unwrap();
        assert_eq!(c.id, 200);
        assert_eq!(c.num_samples_per_frame, 128);
        assert_eq!(
            c.codec,
            Codec::Lpcm {
                little_endian: true,
                sample_size: 16,
                sample_rate: 16_000
            }
        );
    }

    #[test]
    fn schedule_with_constant_subblocks() {
        let s = Schedule {
            duration: 10,
            constant_subblock_duration: 4,
            subblock_durations: vec![],
        };
        assert_eq!(s.durations(), vec![4, 4, 2]);
    }
}
