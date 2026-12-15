//! libiamf の安全な包み。unsafe はこのファイルに閉じ込める。

use std::fmt;

use crate::ffi;

/// libiamf をリンクしてビルドされたか。
pub const fn is_available() -> bool {
    cfg!(iamf_linked)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// libiamf なしでビルドされている
    Unavailable,
    /// libiamf が負の値を返した
    Iamf {
        call: &'static str,
        code: i32,
    },
    /// 記述子（IA Sequence Header・Codec Config など）を読み切る前に入力が尽きた
    Truncated,
    InvalidArgument(String),
}

impl Error {
    fn code_name(code: i32) -> &'static str {
        match code {
            ffi::IAMF_ERR_BAD_ARG => "BAD_ARG",
            ffi::IAMF_ERR_BUFFER_TOO_SMALL => "BUFFER_TOO_SMALL",
            ffi::IAMF_ERR_INTERNAL => "INTERNAL",
            ffi::IAMF_ERR_INVALID_PACKET => "INVALID_PACKET",
            ffi::IAMF_ERR_INVALID_STATE => "INVALID_STATE",
            ffi::IAMF_ERR_UNIMPLEMENTED => "UNIMPLEMENTED",
            ffi::IAMF_ERR_ALLOC_FAIL => "ALLOC_FAIL",
            ffi::IAMF_ERR_PENDING => "PENDING",
            _ => "UNKNOWN",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unavailable => write!(
                f,
                "libiamf なしでビルドされています（IAMF_LIB_DIR か IAMF_SOURCE_DIR を指定して再ビルドしてください）"
            ),
            Error::Iamf { call, code } => {
                write!(
                    f,
                    "{call} が失敗しました: {code}（{}）",
                    Self::code_name(*code)
                )
            }
            Error::Truncated => write!(f, "IAMF の記述子が途中で切れています"),
            Error::InvalidArgument(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

/// 描画先。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputLayout {
    /// ITU-R BS.2051 の Sound System（`ffi::SOUND_SYSTEM_*`）
    SoundSystem(ffi::IAMF_SoundSystem),
    /// ヘッドホン向けバイノーラル（2 ch）
    Binaural,
}

impl OutputLayout {
    pub const STEREO: Self = Self::SoundSystem(ffi::SOUND_SYSTEM_A);
    pub const SURROUND_5_1: Self = Self::SoundSystem(ffi::SOUND_SYSTEM_B);
    pub const SURROUND_7_1_4: Self = Self::SoundSystem(ffi::SOUND_SYSTEM_J);

    /// `stereo` / `binaural` / `mono` / `5.1` / `5.1.2` / `5.1.4` / `7.1` / `7.1.2` / `7.1.4` / `3.1.2` / `9.1.6` / `ss-a`〜`ss-j`
    pub fn parse(text: &str) -> Option<Self> {
        let ss = match text.to_ascii_lowercase().as_str() {
            "binaural" | "headphones" => return Some(Self::Binaural),
            "stereo" | "2.0" | "ss-a" => ffi::SOUND_SYSTEM_A,
            "5.1" | "ss-b" => ffi::SOUND_SYSTEM_B,
            "5.1.2" | "ss-c" => ffi::SOUND_SYSTEM_C,
            "5.1.4" | "ss-d" => ffi::SOUND_SYSTEM_D,
            "ss-e" => ffi::SOUND_SYSTEM_E,
            "ss-f" => ffi::SOUND_SYSTEM_F,
            "ss-g" => ffi::SOUND_SYSTEM_G,
            "22.2" | "ss-h" => ffi::SOUND_SYSTEM_H,
            "7.1" | "ss-i" => ffi::SOUND_SYSTEM_I,
            "7.1.4" | "ss-j" => ffi::SOUND_SYSTEM_J,
            "7.1.2" => ffi::SOUND_SYSTEM_EXT_712,
            "3.1.2" => ffi::SOUND_SYSTEM_EXT_312,
            "mono" | "1.0" => ffi::SOUND_SYSTEM_MONO,
            "9.1.6" => ffi::SOUND_SYSTEM_EXT_916,
            "7.1.5.4" => ffi::SOUND_SYSTEM_EXT_7154,
            _ => return None,
        };
        Some(Self::SoundSystem(ss))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Binaural => "binaural",
            Self::SoundSystem(ss) => match ss {
                ffi::SOUND_SYSTEM_A => "stereo",
                ffi::SOUND_SYSTEM_B => "5.1",
                ffi::SOUND_SYSTEM_C => "5.1.2",
                ffi::SOUND_SYSTEM_D => "5.1.4",
                ffi::SOUND_SYSTEM_E => "ss-e (4+5+1)",
                ffi::SOUND_SYSTEM_F => "ss-f (3+7+0)",
                ffi::SOUND_SYSTEM_G => "ss-g (4+9+0)",
                ffi::SOUND_SYSTEM_H => "22.2",
                ffi::SOUND_SYSTEM_I => "7.1",
                ffi::SOUND_SYSTEM_J => "7.1.4",
                ffi::SOUND_SYSTEM_EXT_712 => "7.1.2",
                ffi::SOUND_SYSTEM_EXT_312 => "3.1.2",
                ffi::SOUND_SYSTEM_MONO => "mono",
                ffi::SOUND_SYSTEM_EXT_916 => "9.1.6",
                ffi::SOUND_SYSTEM_EXT_7154 => "7.1.5.4",
                _ => "unknown",
            },
        }
    }
}

/// 復号・描画の設定。既定値は libiamf の参照デコーダー（iamfdec）に合わせる。
#[derive(Debug, Clone, PartialEq)]
pub struct DecodeOptions {
    pub layout: OutputLayout,
    /// 出力サンプリング周波数。既定 48 kHz
    pub sample_rate: u32,
    /// 使うミックスプレゼンテーション。`None` なら libiamf が選ぶ
    pub mix_presentation_id: Option<u64>,
    /// ピークリミッターの閾値（dBFS）。`None` でリミッターを切る。既定 -1 dB
    pub limiter_threshold_db: Option<f32>,
    /// ラウドネス正規化の目標（LKFS、負の値）。`None` なら正規化しない
    pub normalization_loudness: Option<f32>,
    /// 対応する最上位プロファイル。`None` なら libiamf の既定
    pub profile: Option<ffi::IA_Profile>,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            layout: OutputLayout::STEREO,
            sample_rate: 48_000,
            mix_presentation_id: None,
            limiter_threshold_db: Some(-1.0),
            normalization_loudness: None,
            profile: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecId {
    Opus,
    Aac,
    Flac,
    Pcm,
    Unknown(i32),
}

impl CodecId {
    #[cfg_attr(not(iamf_linked), allow(dead_code))]
    fn from_raw(raw: ffi::IAMF_CodecID) -> Self {
        match raw {
            ffi::IAMF_CODEC_OPUS => Self::Opus,
            ffi::IAMF_CODEC_AAC => Self::Aac,
            ffi::IAMF_CODEC_FLAC => Self::Flac,
            ffi::IAMF_CODEC_PCM => Self::Pcm,
            other => Self::Unknown(other),
        }
    }
}

impl fmt::Display for CodecId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opus => f.write_str("Opus"),
            Self::Aac => f.write_str("AAC-LC"),
            Self::Flac => f.write_str("FLAC"),
            Self::Pcm => f.write_str("LPCM"),
            Self::Unknown(n) => write!(f, "不明({n})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// チャンネルベース（`IAChannelLayoutType` の値を持つ）
    Channel(ffi::IAChannelLayoutType),
    /// シーンベース（アンビソニックス）
    Scene,
    Object,
    Unknown(i32),
}

impl fmt::Display for ElementKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Channel(layout) => {
                let name = match *layout {
                    ffi::IA_CHANNEL_LAYOUT_MONO => "1.0",
                    ffi::IA_CHANNEL_LAYOUT_STEREO => "2.0",
                    ffi::IA_CHANNEL_LAYOUT_510 => "5.1",
                    ffi::IA_CHANNEL_LAYOUT_512 => "5.1.2",
                    ffi::IA_CHANNEL_LAYOUT_514 => "5.1.4",
                    ffi::IA_CHANNEL_LAYOUT_710 => "7.1",
                    ffi::IA_CHANNEL_LAYOUT_712 => "7.1.2",
                    ffi::IA_CHANNEL_LAYOUT_714 => "7.1.4",
                    ffi::IA_CHANNEL_LAYOUT_312 => "3.1.2",
                    ffi::IA_CHANNEL_LAYOUT_BINAURAL => "binaural",
                    _ => return write!(f, "チャンネル(配置 {layout})"),
                };
                write!(f, "チャンネル {name}")
            }
            Self::Scene => f.write_str("アンビソニックス"),
            Self::Object => f.write_str("オブジェクト"),
            Self::Unknown(n) => write!(f, "不明({n})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioElementInfo {
    pub id: u32,
    pub codec: CodecId,
    pub kind: ElementKind,
    pub channels: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MixPresentationInfo {
    pub id: u32,
    pub element_ids: Vec<u32>,
}

/// 記述子から読んだストリームの情報。
#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    pub primary_profile: i32,
    pub additional_profile: i32,
    /// 符号化時のサンプリング周波数
    pub sampling_rate: u32,
    pub samples_per_frame: u32,
    pub max_frame_size: u32,
    pub elements: Vec<AudioElementInfo>,
    pub mix_presentations: Vec<MixPresentationInfo>,
}

/// インターリーブされた 32 ビット浮動小数の PCM。
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
    pub info: StreamInfo,
    /// 実際に使われたミックスプレゼンテーション
    pub mix_presentation_id: Option<i64>,
}

impl Decoded {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }
}

/// libiamf のデコーダー 1 つ。
pub struct Decoder {
    #[cfg_attr(not(iamf_linked), allow(dead_code))]
    handle: ffi::IAMF_DecoderHandle,
    channels: u16,
}

impl fmt::Debug for Decoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

// libiamf のハンドルはスレッド局所の状態を持たないため、所有権ごと別スレッドへ移せる。
// 同時に複数スレッドから触ることは &mut self で防ぐ。
// SAFETY: 上記のとおり。Sync は実装しない。
unsafe impl Send for Decoder {}

#[cfg_attr(not(iamf_linked), allow(dead_code))]
fn check(call: &'static str, code: i32) -> Result<(), Error> {
    if code < 0 {
        Err(Error::Iamf { call, code })
    } else {
        Ok(())
    }
}

#[cfg(iamf_linked)]
impl Decoder {
    /// デコーダーを作り、出力設定を適用する。
    pub fn new(options: &DecodeOptions) -> Result<Self, Error> {
        if options.sample_rate == 0 {
            return Err(Error::InvalidArgument("サンプリング周波数が 0 です".into()));
        }
        // SAFETY: 引数を取らない生成関数。失敗時は NULL。
        let handle = unsafe { ffi::IAMF_decoder_open() };
        if handle.is_null() {
            return Err(Error::Iamf {
                call: "IAMF_decoder_open",
                code: ffi::IAMF_ERR_ALLOC_FAIL,
            });
        }
        // 以降で失敗しても Drop で閉じられるよう先に包む
        let mut decoder = Self {
            handle,
            channels: 0,
        };
        decoder.apply(options)?;
        Ok(decoder)
    }

    fn apply(&mut self, o: &DecodeOptions) -> Result<(), Error> {
        let h = self.handle;
        // SAFETY: h は IAMF_decoder_open が返した有効なハンドルで、self が生きている間は閉じない。
        // 以下の設定関数はいずれも値渡しの引数だけを取る。
        unsafe {
            if let Some(profile) = o.profile {
                check(
                    "IAMF_decoder_set_profile",
                    ffi::IAMF_decoder_set_profile(h, profile),
                )?;
            }
            let channels = match o.layout {
                OutputLayout::SoundSystem(ss) => {
                    check(
                        "IAMF_decoder_output_layout_set_sound_system",
                        ffi::IAMF_decoder_output_layout_set_sound_system(h, ss),
                    )?;
                    ffi::IAMF_layout_sound_system_channels_count(ss)
                }
                OutputLayout::Binaural => {
                    check(
                        "IAMF_decoder_output_layout_set_binaural",
                        ffi::IAMF_decoder_output_layout_set_binaural(h),
                    )?;
                    ffi::IAMF_layout_binaural_channels_count()
                }
            };
            self.channels =
                u16::try_from(channels)
                    .ok()
                    .filter(|&c| c > 0)
                    .ok_or(Error::InvalidArgument(format!(
                        "出力チャンネル数が不正です: {channels}"
                    )))?;
            check(
                "IAMF_decoder_set_bit_depth",
                ffi::IAMF_decoder_set_bit_depth(h, 32),
            )?;
            check(
                "IAMF_decoder_set_sampling_rate",
                ffi::IAMF_decoder_set_sampling_rate(h, o.sample_rate),
            )?;
            match o.limiter_threshold_db {
                Some(db) => {
                    check(
                        "IAMF_decoder_peak_limiter_enable",
                        ffi::IAMF_decoder_peak_limiter_enable(h, 1),
                    )?;
                    check(
                        "IAMF_decoder_peak_limiter_set_threshold",
                        ffi::IAMF_decoder_peak_limiter_set_threshold(h, db),
                    )?;
                }
                None => check(
                    "IAMF_decoder_peak_limiter_enable",
                    ffi::IAMF_decoder_peak_limiter_enable(h, 0),
                )?,
            }
            if let Some(lkfs) = o.normalization_loudness {
                check(
                    "IAMF_decoder_set_normalization_loudness",
                    ffi::IAMF_decoder_set_normalization_loudness(h, lkfs),
                )?;
            }
            if let Some(id) = o.mix_presentation_id {
                check(
                    "IAMF_decoder_set_mix_presentation_id",
                    ffi::IAMF_decoder_set_mix_presentation_id(h, id),
                )?;
            }
        }
        Ok(())
    }

    /// 出力チャンネル数。
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// 記述子 OBU を読む。読み切れたら `Ok(Some(消費バイト数))`、足りなければ `Ok(None)`。
    pub fn configure(&mut self, data: &[u8]) -> Result<Option<usize>, Error> {
        let size = u32::try_from(data.len())
            .map_err(|_| Error::InvalidArgument("入力が 4 GiB を超えています".into()))?;
        let mut consumed = 0u32;
        // SAFETY: data は size バイト読める。rsize は書き込み可能な u32 を指す。
        let ret =
            unsafe { ffi::IAMF_decoder_configure(self.handle, data.as_ptr(), size, &mut consumed) };
        match ret {
            ffi::IAMF_OK => Ok(Some(consumed as usize)),
            ffi::IAMF_ERR_BUFFER_TOO_SMALL => Ok(None),
            code => Err(Error::Iamf {
                call: "IAMF_decoder_configure",
                code,
            }),
        }
    }

    /// 構成後のストリーム情報。
    pub fn stream_info(&mut self) -> Result<StreamInfo, Error> {
        // SAFETY: 有効なハンドル。戻り値は libiamf が確保し、free_stream_info で返す。
        let raw = unsafe { ffi::IAMF_decoder_get_stream_info(self.handle) };
        if raw.is_null() {
            return Err(Error::Iamf {
                call: "IAMF_decoder_get_stream_info",
                code: ffi::IAMF_ERR_INVALID_STATE,
            });
        }
        // SAFETY: raw は NULL でなく、free するまで有効。各配列は *_count 個の要素を持つ
        // （NULL のときは 0 個として扱う）。
        let info = unsafe {
            let s = &*raw;
            let inner = &s.iamf_stream_info;
            let elements = slice_or_empty(inner.audio_elements, inner.audio_element_count)
                .iter()
                .map(|e| AudioElementInfo {
                    id: e.element_id,
                    codec: CodecId::from_raw(e.codec_id),
                    kind: match e.element_type {
                        ffi::AUDIO_ELEMENT_CHANNEL_BASED => ElementKind::Channel(e.channel_layout),
                        ffi::AUDIO_ELEMENT_SCENE_BASED => ElementKind::Scene,
                        ffi::AUDIO_ELEMENT_OBJECT_BASED => ElementKind::Object,
                        other => ElementKind::Unknown(other),
                    },
                    channels: e.num_channels,
                })
                .collect();
            let mix_presentations =
                slice_or_empty(inner.mix_presentations, inner.mix_presentation_count)
                    .iter()
                    .map(|m| MixPresentationInfo {
                        id: m.id,
                        element_ids: slice_or_empty(m.elements, m.num_audio_elements)
                            .iter()
                            .map(|e| e.eid)
                            .collect(),
                    })
                    .collect();
            StreamInfo {
                primary_profile: inner.primary_profile,
                additional_profile: inner.additional_profile,
                sampling_rate: u32::try_from(inner.sampling_rate).unwrap_or(0),
                samples_per_frame: inner.samples_per_channel_in_frame,
                max_frame_size: s.max_frame_size,
                elements,
                mix_presentations,
            }
        };
        // SAFETY: get_stream_info が返したものを 1 度だけ返す。
        unsafe { ffi::IAMF_decoder_free_stream_info(raw) };
        Ok(info)
    }

    /// 選ばれているミックスプレゼンテーション（構成前は `None`）。
    pub fn mix_presentation_id(&self) -> Option<i64> {
        // SAFETY: 有効なハンドル。
        let id = unsafe { ffi::IAMF_decoder_get_mix_presentation_id(self.handle) };
        (id >= 0).then_some(id)
    }

    /// 1 時間単位（Temporal Unit）を復号し、`out` に追記する。
    /// `data` が `None` なら内部に残った分を吐き出す。
    /// 戻り値は（消費バイト数, 出力フレーム数）。
    ///
    /// `scratch` は max_frame_size × チャンネル数以上の長さが必要。
    pub fn decode_into(
        &mut self,
        data: Option<&[u8]>,
        scratch: &mut [i32],
        out: &mut Vec<f32>,
    ) -> Result<(usize, usize), Error> {
        let (ptr, size) = match data {
            Some(d) => (
                d.as_ptr(),
                i32::try_from(d.len()).map_err(|_| {
                    Error::InvalidArgument("1 回の入力が 2 GiB を超えています".into())
                })?,
            ),
            None => (std::ptr::null(), 0),
        };
        let mut consumed = 0u32;
        // SAFETY: ptr は size バイト読める（NULL のときは 0）。pcm には 32 ビット整数で
        // 最大 max_frame_size × channels 個が書かれ、scratch はその長さを持つ（呼び出し側の契約）。
        let ret = unsafe {
            ffi::IAMF_decoder_decode(
                self.handle,
                ptr,
                size,
                &mut consumed,
                scratch.as_mut_ptr().cast(),
            )
        };
        if ret < 0 {
            return Err(Error::Iamf {
                call: "IAMF_decoder_decode",
                code: ret,
            });
        }
        let frames = ret as usize;
        let n = frames * usize::from(self.channels);
        if n > scratch.len() {
            return Err(Error::Iamf {
                call: "IAMF_decoder_decode",
                code: ffi::IAMF_ERR_BUFFER_TOO_SMALL,
            });
        }
        const SCALE: f32 = 1.0 / 2_147_483_648.0;
        out.extend(scratch[..n].iter().map(|&s| s as f32 * SCALE));
        Ok((consumed as usize, frames))
    }
}

#[cfg(iamf_linked)]
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: open が返したハンドルを 1 度だけ閉じる。
        unsafe { ffi::IAMF_decoder_close(self.handle) };
    }
}

#[cfg(not(iamf_linked))]
impl Decoder {
    pub fn new(_options: &DecodeOptions) -> Result<Self, Error> {
        Err(Error::Unavailable)
    }
}

/// # Safety
/// `ptr` が NULL でなければ、`len` 個の初期化済み `T` を指していること。
#[cfg(iamf_linked)]
unsafe fn slice_or_empty<'a, T>(ptr: *const T, len: u32) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        // SAFETY: 関数の契約どおり。
        unsafe { std::slice::from_raw_parts(ptr, len as usize) }
    }
}

/// 記述子だけを読んでストリーム情報を返す。
pub fn probe(data: &[u8]) -> Result<StreamInfo, Error> {
    #[cfg(iamf_linked)]
    {
        let mut decoder = Decoder::new(&DecodeOptions::default())?;
        configure_all(&mut decoder, data)?;
        decoder.stream_info()
    }
    #[cfg(not(iamf_linked))]
    {
        let _ = data;
        Err(Error::Unavailable)
    }
}

#[cfg(iamf_linked)]
fn configure_all(decoder: &mut Decoder, data: &[u8]) -> Result<usize, Error> {
    decoder.configure(data)?.ok_or(Error::Truncated)
}

/// IA Sequence（`.iamf` ファイルの中身）全体を復号・描画する。
pub fn decode(data: &[u8], options: &DecodeOptions) -> Result<Decoded, Error> {
    #[cfg(iamf_linked)]
    {
        let mut decoder = Decoder::new(options)?;
        let mut used = configure_all(&mut decoder, data)?;
        let mut info = decoder.stream_info()?;
        let channels = usize::from(decoder.channels());
        // max_frame_size は出力周波数での値。周波数変換の余裕を見て 2 倍確保する
        let mut scratch = vec![0i32; (info.max_frame_size.max(1) as usize) * channels * 2];
        let mut out = Vec::new();

        while used < data.len() {
            match decoder.decode_into(Some(&data[used..]), &mut scratch, &mut out) {
                Ok((0, _)) => break,
                Ok((consumed, _)) => used += consumed,
                // 記述子が途中で変わった（別の IA Sequence が連結されている）
                Err(Error::Iamf {
                    code: ffi::IAMF_ERR_INVALID_STATE,
                    ..
                }) => {
                    used += configure_all(&mut decoder, &data[used..])?;
                    info = decoder.stream_info()?;
                    let need = (info.max_frame_size.max(1) as usize) * channels * 2;
                    if scratch.len() < need {
                        scratch.resize(need, 0);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        // 遅延分を吐き出す
        for _ in 0..16 {
            match decoder.decode_into(None, &mut scratch, &mut out) {
                Ok((_, frames)) if frames > 0 => {}
                _ => break,
            }
        }
        Ok(Decoded {
            sample_rate: options.sample_rate,
            channels: decoder.channels(),
            samples: out,
            mix_presentation_id: decoder.mix_presentation_id(),
            info,
        })
    }
    #[cfg(not(iamf_linked))]
    {
        let _ = (data, options);
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_names_round_trip() {
        for text in [
            "stereo", "binaural", "mono", "5.1", "5.1.2", "5.1.4", "7.1", "7.1.2", "7.1.4",
            "3.1.2", "9.1.6", "7.1.5.4", "22.2",
        ] {
            let layout = OutputLayout::parse(text).unwrap();
            assert_eq!(layout.name(), text);
        }
        assert_eq!(OutputLayout::parse("quad"), None);
    }

    #[test]
    #[cfg(not(iamf_linked))]
    fn unavailable_without_libiamf() {
        assert!(!is_available());
        assert_eq!(
            decode(&[], &DecodeOptions::default()),
            Err(Error::Unavailable)
        );
    }
}
