//! OBU（Open Bitstream Unit）の切り出し。
//!
//! ```text
//! obu_type(5) obu_redundant_copy(1) obu_trimming_status_flag(1) obu_extension_flag(1)
//! obu_size: leb128   … 以降の OBU の長さ
//! [num_samples_to_trim_at_end, num_samples_to_trim_at_start]  … Audio Frame かつ flag のとき
//! [extension_header_size, extension_header_bytes]            … extension_flag のとき
//! payload
//! ```

use crate::IamfError;
use crate::bits::BitReader;

/// OBU の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObuType {
    CodecConfig,
    AudioElement,
    MixPresentation,
    ParameterBlock,
    TemporalDelimiter,
    /// `audio_substream_id` を明示する Audio Frame。
    AudioFrame,
    /// `audio_substream_id` が 0〜17 で暗黙の Audio Frame。
    AudioFrameId(u8),
    Metadata,
    Reserved(u8),
    SequenceHeader,
}

impl ObuType {
    pub fn from_code(code: u8) -> Self {
        match code {
            0 => Self::CodecConfig,
            1 => Self::AudioElement,
            2 => Self::MixPresentation,
            3 => Self::ParameterBlock,
            4 => Self::TemporalDelimiter,
            5 => Self::AudioFrame,
            6..=23 => Self::AudioFrameId(code - 6),
            24 => Self::Metadata,
            31 => Self::SequenceHeader,
            other => Self::Reserved(other),
        }
    }

    pub fn is_audio_frame(self) -> bool {
        matches!(self, Self::AudioFrame | Self::AudioFrameId(_))
    }

    /// 記述子 OBU（ストリームの先頭にまとめて置かれるもの）。
    pub fn is_descriptor(self) -> bool {
        matches!(
            self,
            Self::SequenceHeader | Self::CodecConfig | Self::AudioElement | Self::MixPresentation
        )
    }

    pub fn name(self) -> String {
        match self {
            Self::CodecConfig => "Codec Config".into(),
            Self::AudioElement => "Audio Element".into(),
            Self::MixPresentation => "Mix Presentation".into(),
            Self::ParameterBlock => "Parameter Block".into(),
            Self::TemporalDelimiter => "Temporal Delimiter".into(),
            Self::AudioFrame => "Audio Frame".into(),
            Self::AudioFrameId(id) => format!("Audio Frame (ID {id})"),
            Self::Metadata => "Metadata".into(),
            Self::Reserved(code) => format!("Reserved ({code})"),
            Self::SequenceHeader => "IA Sequence Header".into(),
        }
    }
}

/// 切り出した 1 つの OBU。
#[derive(Clone, Debug)]
pub struct RawObu<'a> {
    pub obu_type: ObuType,
    pub redundant_copy: bool,
    /// 種類ごとに意味が異なるフラグ（Audio Frame ではトリミング情報の有無）。
    pub type_specific_flag: bool,
    pub trim_at_end: u32,
    pub trim_at_start: u32,
    pub payload: &'a [u8],
    /// ファイル先頭からの位置（バイト）。
    pub offset: usize,
    /// ヘッダーを含む OBU 全体の長さ。
    pub total_len: usize,
}

/// IAMF の OBU は 1 つ 2 MB まで。
const MAX_OBU_SIZE: usize = 2 * 1024 * 1024;

/// `data[offset..]` の先頭にある OBU を読む。
pub fn read_obu(data: &[u8], offset: usize) -> Result<RawObu<'_>, IamfError> {
    let rest = data.get(offset..).ok_or(IamfError::Truncated("OBU"))?;
    let mut r = BitReader::new(rest, "OBU ヘッダー");
    let obu_type = ObuType::from_code(r.read_bits(5)? as u8);
    let redundant_copy = r.read_bool()?;
    let type_specific_flag = r.read_bool()?;
    let extension_flag = r.read_bool()?;
    let obu_size = r.read_leb128()? as usize;
    if obu_size > MAX_OBU_SIZE {
        return Err(IamfError::Invalid(format!(
            "OBU（位置 {offset}）の長さ {obu_size} が 2 MB を超えます"
        )));
    }
    let header_len = r.byte_position();
    let total_len = header_len + obu_size;
    let body = rest
        .get(header_len..total_len)
        .ok_or(IamfError::Truncated("OBU"))?;

    let mut b = BitReader::new(body, "OBU ヘッダー");
    let (mut trim_at_end, mut trim_at_start) = (0, 0);
    if obu_type.is_audio_frame() && type_specific_flag {
        trim_at_end = b.read_leb128()?;
        trim_at_start = b.read_leb128()?;
    }
    if extension_flag {
        let size = b.read_leb128()? as usize;
        b.read_bytes(size)?;
    }
    let payload = b.rest()?;
    Ok(RawObu {
        obu_type,
        redundant_copy,
        type_specific_flag,
        trim_at_end,
        trim_at_start,
        payload,
        offset,
        total_len,
    })
}

/// ファイル全体を OBU に分ける。
pub fn split_obus(data: &[u8]) -> Result<Vec<RawObu<'_>>, IamfError> {
    let mut obus = Vec::new();
    let mut offset = 0;
    while offset < data.len() {
        let obu = read_obu(data, offset)?;
        offset += obu.total_len;
        obus.push(obu);
    }
    Ok(obus)
}

/// OBU を書き出す（試験用）。
pub fn write_obu(out: &mut Vec<u8>, obu_type_code: u8, trim: Option<(u32, u32)>, payload: &[u8]) {
    let mut body = Vec::new();
    if let Some((end, start)) = trim {
        crate::bits::write_leb128(&mut body, end);
        crate::bits::write_leb128(&mut body, start);
    }
    body.extend_from_slice(payload);
    out.push((obu_type_code << 3) | (u8::from(trim.is_some()) << 1));
    crate::bits::write_leb128(out, body.len() as u32);
    out.extend_from_slice(&body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_trimming_and_extension() {
        let mut data = Vec::new();
        write_obu(&mut data, 6, Some((64, 3)), &[1, 2, 3, 4]);
        // 拡張ヘッダー付き Temporal Delimiter（extension_size = 2）
        data.extend_from_slice(&[(4 << 3) | 1, 3, 2, 0xaa, 0xbb]);
        let obus = split_obus(&data).unwrap();
        assert_eq!(obus.len(), 2);
        assert_eq!(obus[0].obu_type, ObuType::AudioFrameId(0));
        assert_eq!((obus[0].trim_at_end, obus[0].trim_at_start), (64, 3));
        assert_eq!(obus[0].payload, &[1, 2, 3, 4]);
        assert_eq!(obus[1].obu_type, ObuType::TemporalDelimiter);
        assert!(obus[1].payload.is_empty());
    }

    #[test]
    fn truncated_obu_is_an_error() {
        let data = [(31 << 3), 10, 0x69];
        assert!(matches!(split_obus(&data), Err(IamfError::Truncated(_))));
    }
}
