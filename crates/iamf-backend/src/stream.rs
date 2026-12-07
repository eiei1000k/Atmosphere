//! スタンドアロン IAMF ファイル（IA シーケンス）の構造。

use std::collections::BTreeMap;

use crate::IamfError;
use crate::descriptors::{AudioElement, CodecConfig, MixPresentation, SequenceHeader};
use crate::obu::{ObuType, RawObu, split_obus};

/// サブストリームごとのフレーム情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubstreamInfo {
    pub id: u32,
    pub frames: usize,
    pub bytes: usize,
    pub trim_at_start: u64,
    pub trim_at_end: u64,
}

/// 解析済みの IA シーケンス。
#[derive(Debug)]
pub struct IamfStream<'a> {
    pub sequence_header: SequenceHeader,
    pub codec_configs: Vec<CodecConfig>,
    pub audio_elements: Vec<AudioElement>,
    pub mix_presentations: Vec<MixPresentation>,
    /// 記述子の後に続く OBU（Parameter Block・Audio Frame・Temporal Delimiter など）。
    pub data_obus: Vec<RawObu<'a>>,
    /// OBU の種類ごとの数。
    pub obu_counts: BTreeMap<String, usize>,
    /// 読み飛ばした記述子の冗長コピー・予約 OBU などの注記。
    pub notes: Vec<String>,
}

impl<'a> IamfStream<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, IamfError> {
        let obus = split_obus(data)?;
        let Some(first) = obus.first() else {
            return Err(IamfError::Invalid("OBU がありません".into()));
        };
        if first.obu_type != ObuType::SequenceHeader {
            return Err(IamfError::Invalid(
                "先頭の OBU が IA Sequence Header ではありません".into(),
            ));
        }
        let sequence_header = SequenceHeader::parse(first.payload)?;

        let mut codec_configs = Vec::new();
        let mut audio_elements = Vec::new();
        let mut mix_presentations = Vec::new();
        let mut data_obus = Vec::new();
        let mut obu_counts = BTreeMap::new();
        let mut notes = Vec::new();
        let mut in_descriptors = true;

        for obu in obus.into_iter().skip(1) {
            *obu_counts.entry(obu.obu_type.name()).or_insert(0) += 1;
            if obu.obu_type.is_descriptor() {
                if !in_descriptors {
                    if obu.redundant_copy {
                        continue;
                    }
                    return Err(IamfError::Unsupported(format!(
                        "データの途中にある記述子の更新（{}、位置 {}）",
                        obu.obu_type.name(),
                        obu.offset
                    )));
                }
                if obu.redundant_copy {
                    continue;
                }
                match obu.obu_type {
                    ObuType::CodecConfig => codec_configs.push(CodecConfig::parse(obu.payload)?),
                    ObuType::AudioElement => {
                        audio_elements.push(AudioElement::parse(obu.payload)?);
                    }
                    ObuType::MixPresentation => {
                        mix_presentations.push(MixPresentation::parse(obu.payload)?);
                    }
                    ObuType::SequenceHeader => {
                        return Err(IamfError::Unsupported(
                            "IA Sequence Header が 2 つあります".into(),
                        ));
                    }
                    _ => unreachable!(),
                }
                continue;
            }
            match obu.obu_type {
                ObuType::Metadata | ObuType::Reserved(_) => {
                    notes.push(format!(
                        "{}（位置 {}）を読み飛ばしました",
                        obu.obu_type.name(),
                        obu.offset
                    ));
                }
                _ => {
                    in_descriptors = false;
                    data_obus.push(obu);
                }
            }
        }
        *obu_counts
            .entry(ObuType::SequenceHeader.name())
            .or_insert(0) += 1;

        Ok(Self {
            sequence_header,
            codec_configs,
            audio_elements,
            mix_presentations,
            data_obus,
            obu_counts,
            notes,
        })
    }

    pub fn codec_config(&self, id: u32) -> Option<&CodecConfig> {
        self.codec_configs.iter().find(|c| c.id == id)
    }

    pub fn audio_element(&self, id: u32) -> Option<&AudioElement> {
        self.audio_elements.iter().find(|e| e.id == id)
    }

    /// Audio Frame OBU の `audio_substream_id` とデータ。
    pub fn frame_of(obu: &RawObu<'a>) -> Result<(u32, &'a [u8]), IamfError> {
        match obu.obu_type {
            ObuType::AudioFrameId(id) => Ok((u32::from(id), obu.payload)),
            ObuType::AudioFrame => {
                let mut r = crate::bits::BitReader::new(obu.payload, "Audio Frame");
                let id = r.read_leb128()?;
                Ok((id, r.rest()?))
            }
            _ => Err(IamfError::Invalid("Audio Frame ではありません".into())),
        }
    }

    /// サブストリームごとのフレーム数・トリミング量。
    pub fn substreams(&self) -> Result<Vec<SubstreamInfo>, IamfError> {
        let mut map: BTreeMap<u32, SubstreamInfo> = BTreeMap::new();
        for obu in self
            .data_obus
            .iter()
            .filter(|o| o.obu_type.is_audio_frame())
        {
            let (id, data) = Self::frame_of(obu)?;
            let info = map.entry(id).or_insert(SubstreamInfo {
                id,
                frames: 0,
                bytes: 0,
                trim_at_start: 0,
                trim_at_end: 0,
            });
            info.frames += 1;
            info.bytes += data.len();
            info.trim_at_start += u64::from(obu.trim_at_start);
            info.trim_at_end += u64::from(obu.trim_at_end);
        }
        Ok(map.into_values().collect())
    }
}
