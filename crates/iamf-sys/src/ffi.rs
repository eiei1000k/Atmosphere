//! `IAMF_decoder.h` / `IAMF_defines.h`（libiamf 2026-11 時点）の手書き FFI。
//!
//! bindgen を使わないのは、Windows / macOS / Linux の開発機に libclang を要求しないため。
//! 構造体の大きさとオフセットは `tests` で C 側（64 ビット）の値と照合している。

#![allow(non_camel_case_types, non_snake_case)]

#[cfg_attr(not(iamf_linked), allow(unused_imports))]
use std::os::raw::{c_char, c_float, c_int, c_void};

pub type IA_Profile = c_int;
pub const IA_PROFILE_NONE: IA_Profile = -1;
pub const IA_PROFILE_SIMPLE: IA_Profile = 0;
pub const IA_PROFILE_BASE: IA_Profile = 1;
pub const IA_PROFILE_BASE_ENHANCED: IA_Profile = 2;
pub const IA_PROFILE_BASE_ADVANCED: IA_Profile = 3;
pub const IA_PROFILE_ADVANCED_1: IA_Profile = 4;
pub const IA_PROFILE_ADVANCED_2: IA_Profile = 5;

pub type IAMF_AudioElementType = c_int;
pub const AUDIO_ELEMENT_INVALID: IAMF_AudioElementType = -1;
pub const AUDIO_ELEMENT_CHANNEL_BASED: IAMF_AudioElementType = 0;
pub const AUDIO_ELEMENT_SCENE_BASED: IAMF_AudioElementType = 1;
pub const AUDIO_ELEMENT_OBJECT_BASED: IAMF_AudioElementType = 2;

/// 出力スピーカー配置（ITU-R BS.2051 の Sound System）。
pub type IAMF_SoundSystem = c_int;
pub const SOUND_SYSTEM_INVALID: IAMF_SoundSystem = -1;
/// 0+2+0（ステレオ）
pub const SOUND_SYSTEM_A: IAMF_SoundSystem = 0;
/// 0+5+0（5.1）
pub const SOUND_SYSTEM_B: IAMF_SoundSystem = 1;
/// 2+5+0（5.1.2）
pub const SOUND_SYSTEM_C: IAMF_SoundSystem = 2;
/// 4+5+0（5.1.4）
pub const SOUND_SYSTEM_D: IAMF_SoundSystem = 3;
/// 4+5+1
pub const SOUND_SYSTEM_E: IAMF_SoundSystem = 4;
/// 3+7+0
pub const SOUND_SYSTEM_F: IAMF_SoundSystem = 5;
/// 4+9+0
pub const SOUND_SYSTEM_G: IAMF_SoundSystem = 6;
/// 9+10+3（22.2）
pub const SOUND_SYSTEM_H: IAMF_SoundSystem = 7;
/// 0+7+0（7.1）
pub const SOUND_SYSTEM_I: IAMF_SoundSystem = 8;
/// 4+7+0（7.1.4）
pub const SOUND_SYSTEM_J: IAMF_SoundSystem = 9;
/// 2+7+0（7.1.2）
pub const SOUND_SYSTEM_EXT_712: IAMF_SoundSystem = 10;
/// 2+3+0（3.1.2）
pub const SOUND_SYSTEM_EXT_312: IAMF_SoundSystem = 11;
/// 0+1+0（モノラル）
pub const SOUND_SYSTEM_MONO: IAMF_SoundSystem = 12;
/// 6+9+0（9.1.6）
pub const SOUND_SYSTEM_EXT_916: IAMF_SoundSystem = 13;
/// 5+7+4（7.1.5.4）
pub const SOUND_SYSTEM_EXT_7154: IAMF_SoundSystem = 14;
pub const SOUND_SYSTEM_END: IAMF_SoundSystem = 15;

pub type IAMF_CodecID = c_int;
pub const IAMF_CODEC_UNKNOWN: IAMF_CodecID = 0;
pub const IAMF_CODEC_OPUS: IAMF_CodecID = 1;
pub const IAMF_CODEC_AAC: IAMF_CodecID = 2;
pub const IAMF_CODEC_FLAC: IAMF_CodecID = 3;
pub const IAMF_CODEC_PCM: IAMF_CodecID = 4;

pub const IAMF_OK: c_int = 0;
pub const IAMF_ERR_BAD_ARG: c_int = -1;
pub const IAMF_ERR_BUFFER_TOO_SMALL: c_int = -2;
pub const IAMF_ERR_INTERNAL: c_int = -3;
pub const IAMF_ERR_INVALID_PACKET: c_int = -4;
pub const IAMF_ERR_INVALID_STATE: c_int = -5;
pub const IAMF_ERR_UNIMPLEMENTED: c_int = -6;
pub const IAMF_ERR_ALLOC_FAIL: c_int = -7;
pub const IAMF_ERR_PENDING: c_int = -8;

/// 入力オーディオエレメントのチャンネル配置（`IAChannelLayoutType`）。
pub type IAChannelLayoutType = c_int;
pub const IA_CHANNEL_LAYOUT_INVALID: IAChannelLayoutType = -1;
pub const IA_CHANNEL_LAYOUT_MONO: IAChannelLayoutType = 0;
pub const IA_CHANNEL_LAYOUT_STEREO: IAChannelLayoutType = 1;
pub const IA_CHANNEL_LAYOUT_510: IAChannelLayoutType = 2;
pub const IA_CHANNEL_LAYOUT_512: IAChannelLayoutType = 3;
pub const IA_CHANNEL_LAYOUT_514: IAChannelLayoutType = 4;
pub const IA_CHANNEL_LAYOUT_710: IAChannelLayoutType = 5;
pub const IA_CHANNEL_LAYOUT_712: IAChannelLayoutType = 6;
pub const IA_CHANNEL_LAYOUT_714: IAChannelLayoutType = 7;
pub const IA_CHANNEL_LAYOUT_312: IAChannelLayoutType = 8;
pub const IA_CHANNEL_LAYOUT_BINAURAL: IAChannelLayoutType = 9;

pub type IAMF_SamplingRate = c_int;
pub type IAMF_HeadphonesRenderingMode = c_int;
pub type IAMF_BinauralFilterProfile = c_int;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct iamf_element_gain_offset_range_t {
    pub min: c_float,
    pub max: c_float,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct iamf_element_presentation_info_t {
    pub eid: u32,
    pub mode: IAMF_HeadphonesRenderingMode,
    pub profile: IAMF_BinauralFilterProfile,
    /// NULL のことがある
    pub gain_offset_range: *mut iamf_element_gain_offset_range_t,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct iamf_mix_presentation_info_t {
    pub id: u32,
    pub num_audio_elements: u32,
    pub elements: *mut iamf_element_presentation_info_t,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct iamf_audio_element_info_t {
    pub element_id: u32,
    pub codec_id: IAMF_CodecID,
    pub element_type: IAMF_AudioElementType,
    pub channel_layout: IAChannelLayoutType,
    pub num_channels: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IAMF_StreamInfoInner {
    pub primary_profile: IA_Profile,
    pub additional_profile: IA_Profile,
    pub sampling_rate: IAMF_SamplingRate,
    pub samples_per_channel_in_frame: u32,
    pub audio_element_count: u32,
    pub audio_elements: *mut iamf_audio_element_info_t,
    pub mix_presentation_count: u32,
    pub mix_presentations: *mut iamf_mix_presentation_info_t,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IAMF_StreamInfo {
    /// 1 回の `IAMF_decoder_decode` で出る最大サンプル数（チャンネルあたり）
    pub max_frame_size: u32,
    pub iamf_stream_info: IAMF_StreamInfoInner,
}

#[repr(C)]
#[derive(Debug)]
pub struct IAMF_Decoder {
    _private: [u8; 0],
}
pub type IAMF_DecoderHandle = *mut IAMF_Decoder;

#[cfg(iamf_linked)]
unsafe extern "C" {
    pub fn IAMF_decoder_open() -> IAMF_DecoderHandle;
    pub fn IAMF_decoder_close(handle: IAMF_DecoderHandle) -> c_int;
    pub fn IAMF_decoder_set_profile(handle: IAMF_DecoderHandle, profile: IA_Profile) -> c_int;
    pub fn IAMF_decoder_get_profile(handle: IAMF_DecoderHandle) -> IA_Profile;
    pub fn IAMF_decoder_configure(
        handle: IAMF_DecoderHandle,
        data: *const u8,
        size: u32,
        rsize: *mut u32,
    ) -> c_int;
    /// 戻り値は出力したサンプル数（チャンネルあたり、正）かエラー（負）。
    /// `data` に NULL・`size` に 0 を渡すと内部に残った分を吐き出す。
    pub fn IAMF_decoder_decode(
        handle: IAMF_DecoderHandle,
        data: *const u8,
        size: i32,
        rsize: *mut u32,
        pcm: *mut c_void,
    ) -> c_int;
    pub fn IAMF_decoder_set_mix_presentation_id(handle: IAMF_DecoderHandle, id: u64) -> c_int;
    pub fn IAMF_decoder_get_mix_presentation_id(handle: IAMF_DecoderHandle) -> i64;
    pub fn IAMF_decoder_output_layout_set_sound_system(
        handle: IAMF_DecoderHandle,
        ss: IAMF_SoundSystem,
    ) -> c_int;
    pub fn IAMF_decoder_output_layout_set_binaural(handle: IAMF_DecoderHandle) -> c_int;
    pub fn IAMF_layout_sound_system_channels_count(ss: IAMF_SoundSystem) -> c_int;
    pub fn IAMF_layout_binaural_channels_count() -> c_int;
    /// 戻り値は libiamf が malloc した文字列。呼び出し側が C の `free` で解放する。
    pub fn IAMF_decoder_get_codec_capability() -> *mut c_char;
    pub fn IAMF_decoder_set_normalization_loudness(
        handle: IAMF_DecoderHandle,
        loudness: c_float,
    ) -> c_int;
    pub fn IAMF_decoder_set_bit_depth(handle: IAMF_DecoderHandle, bit_depth: u32) -> c_int;
    pub fn IAMF_decoder_peak_limiter_enable(handle: IAMF_DecoderHandle, enable: u32) -> c_int;
    pub fn IAMF_decoder_peak_limiter_set_threshold(
        handle: IAMF_DecoderHandle,
        db: c_float,
    ) -> c_int;
    pub fn IAMF_decoder_peak_limiter_get_threshold(handle: IAMF_DecoderHandle) -> c_float;
    pub fn IAMF_decoder_set_sampling_rate(handle: IAMF_DecoderHandle, rate: u32) -> c_int;
    pub fn IAMF_decoder_set_audio_element_gain_offset(
        handle: IAMF_DecoderHandle,
        id: u32,
        gain: c_float,
    ) -> c_int;
    pub fn IAMF_decoder_get_audio_element_gain_offset(
        handle: IAMF_DecoderHandle,
        id: u32,
        gain: *mut c_float,
    ) -> c_int;
    pub fn IAMF_decoder_enable_head_tracking(handle: IAMF_DecoderHandle, enable: u32) -> c_int;
    pub fn IAMF_decoder_set_head_rotation(
        handle: IAMF_DecoderHandle,
        w: c_float,
        x: c_float,
        y: c_float,
        z: c_float,
    ) -> c_int;
    pub fn IAMF_decoder_get_stream_info(handle: IAMF_DecoderHandle) -> *mut IAMF_StreamInfo;
    pub fn IAMF_decoder_free_stream_info(info: *mut IAMF_StreamInfo);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// C 側（Linux x86_64・gcc）で測った値。int・ポインターの大きさが同じ LLP64（Windows）でも同じ配置になる。
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn struct_layout_matches_c() {
        assert_eq!(size_of::<IAMF_StreamInfo>(), 56);
        assert_eq!(offset_of!(IAMF_StreamInfo, iamf_stream_info), 8);
        assert_eq!(
            offset_of!(IAMF_StreamInfo, iamf_stream_info.audio_elements),
            32
        );
        assert_eq!(
            offset_of!(IAMF_StreamInfo, iamf_stream_info.mix_presentation_count),
            40
        );
        assert_eq!(
            offset_of!(IAMF_StreamInfo, iamf_stream_info.mix_presentations),
            48
        );
        assert_eq!(size_of::<iamf_audio_element_info_t>(), 20);
        assert_eq!(size_of::<iamf_mix_presentation_info_t>(), 16);
        assert_eq!(offset_of!(iamf_mix_presentation_info_t, elements), 8);
        assert_eq!(size_of::<iamf_element_presentation_info_t>(), 24);
        assert_eq!(
            offset_of!(iamf_element_presentation_info_t, gain_offset_range),
            16
        );
        assert_eq!(size_of::<iamf_element_gain_offset_range_t>(), 8);
    }
}
