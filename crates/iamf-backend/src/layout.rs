//! スピーカー配置とチャンネル順。
//!
//! - ビットストリーム上の順: 結合サブストリーム（L/R の組）が先、非結合（C、LFE）が後。
//!   例: 5.1 は `L R Ls Rs C LFE`。
//! - 描画器（ROAR / EAR）と出力 WAV の順: ITU-R BS.2051 に従い `L R C LFE …`。
//!   例: 5.1 は `L R C LFE Ls Rs`。

use aom_roar::{InputLayout, OutputLayout};

/// オーディオ要素（チャンネルベース）の `loudspeaker_layout`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoudspeakerLayout {
    Mono,
    Stereo,
    Surround5_1,
    Surround5_1_2,
    Surround5_1_4,
    Surround7_1,
    Surround7_1_2,
    Surround7_1_4,
    Surround3_1_2,
    Binaural,
    /// `loudspeaker_layout == 15` と `expanded_loudspeaker_layout`。
    Expanded(u8),
    Reserved(u8),
}

impl LoudspeakerLayout {
    pub fn from_code(code: u8, expanded: Option<u8>) -> Self {
        match code {
            0 => Self::Mono,
            1 => Self::Stereo,
            2 => Self::Surround5_1,
            3 => Self::Surround5_1_2,
            4 => Self::Surround5_1_4,
            5 => Self::Surround7_1,
            6 => Self::Surround7_1_2,
            7 => Self::Surround7_1_4,
            8 => Self::Surround3_1_2,
            9 => Self::Binaural,
            15 => Self::Expanded(expanded.unwrap_or(255)),
            other => Self::Reserved(other),
        }
    }

    /// チャンネル数（予約値・未対応の拡張配置は `None`）。
    pub fn channels(self) -> Option<usize> {
        Some(match self {
            Self::Mono => 1,
            Self::Stereo | Self::Binaural => 2,
            Self::Surround5_1 => 6,
            Self::Surround5_1_2 | Self::Surround7_1 => 8,
            Self::Surround5_1_4 | Self::Surround7_1_2 => 10,
            Self::Surround7_1_4 => 12,
            Self::Surround3_1_2 => 6,
            Self::Expanded(_) | Self::Reserved(_) => return None,
        })
    }

    /// 描画器に渡すときの入力配置。
    pub fn roar_input(self) -> Option<InputLayout> {
        Some(match self {
            Self::Mono => InputLayout::Mono,
            Self::Stereo => InputLayout::Stereo,
            Self::Binaural => InputLayout::Binaural,
            Self::Surround5_1 => InputLayout::Layout51,
            Self::Surround5_1_2 => InputLayout::Layout512,
            Self::Surround5_1_4 => InputLayout::Layout514,
            Self::Surround7_1 => InputLayout::Layout71,
            Self::Surround7_1_2 => InputLayout::Layout712,
            Self::Surround7_1_4 => InputLayout::Layout714,
            Self::Surround3_1_2 => InputLayout::Layout312,
            Self::Expanded(_) | Self::Reserved(_) => return None,
        })
    }

    /// ビットストリーム順のチャンネル `i` が、描画器順で何番目か。
    ///
    /// C と LFE を持つ配置では、ビットストリーム末尾の C・LFE を 3・4 番目へ移し、
    /// その他は 2 つ後ろへずらす。
    pub fn bitstream_to_render_index(self, i: usize) -> usize {
        let Some(n) = self.channels() else {
            return i;
        };
        if n < 6 {
            return i;
        }
        match i {
            0 | 1 => i,
            _ if i == n - 2 => 2,
            _ if i == n - 1 => 3,
            _ => i + 2,
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Mono => "Mono".into(),
            Self::Stereo => "Stereo".into(),
            Self::Surround5_1 => "5.1".into(),
            Self::Surround5_1_2 => "5.1.2".into(),
            Self::Surround5_1_4 => "5.1.4".into(),
            Self::Surround7_1 => "7.1".into(),
            Self::Surround7_1_2 => "7.1.2".into(),
            Self::Surround7_1_4 => "7.1.4".into(),
            Self::Surround3_1_2 => "3.1.2".into(),
            Self::Binaural => "Binaural".into(),
            Self::Expanded(code) => format!("Expanded({code})"),
            Self::Reserved(code) => format!("Reserved({code})"),
        }
    }
}

/// 出力先（ミックスプレゼンテーションのレイアウト、または再生側の選択）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputTarget {
    /// ITU-R BS.2051 のサウンドシステム（0 = A: ステレオ … 14 = 7.1.5.4）。
    SoundSystem(u8),
    /// ヘッドホン向けバイノーラル（2 ch）。
    Binaural,
}

impl OutputTarget {
    pub const STEREO: Self = Self::SoundSystem(0);

    /// 描画器の出力配置。対応していないサウンドシステムは `None`。
    pub fn roar_output(self) -> Option<OutputLayout> {
        Some(match self {
            Self::Binaural => OutputLayout::Binaural,
            Self::SoundSystem(code) => match code {
                0 => OutputLayout::Stereo,
                1 => OutputLayout::Layout51,
                2 => OutputLayout::Layout512,
                3 => OutputLayout::Layout514,
                4 => OutputLayout::SoundSystemE451,
                5 => OutputLayout::SoundSystemF370,
                6 => OutputLayout::SoundSystemG490,
                7 => OutputLayout::LayoutA293,
                8 => OutputLayout::Layout71,
                9 => OutputLayout::Layout714,
                10 => OutputLayout::Layout712,
                11 => OutputLayout::Layout312,
                12 => OutputLayout::Mono,
                13 => OutputLayout::Layout916,
                14 => OutputLayout::Layout7154,
                _ => return None,
            },
        })
    }

    pub fn channels(self) -> Option<usize> {
        self.roar_output().map(|l| l.channels().get())
    }

    /// 表示名（コマンド引数にも使う）。
    pub fn name(self) -> &'static str {
        match self {
            Self::Binaural => "binaural",
            Self::SoundSystem(code) => match code {
                0 => "stereo",
                1 => "5.1",
                2 => "5.1.2",
                3 => "5.1.4",
                4 => "4+5+1",
                5 => "3+7+0",
                6 => "4+9+0",
                7 => "22.2",
                8 => "7.1",
                9 => "7.1.4",
                10 => "7.1.2",
                11 => "3.1.2",
                12 => "mono",
                13 => "9.1.6",
                14 => "7.1.5.4",
                _ => "reserved",
            },
        }
    }

    /// [`Self::name`] の逆変換。
    pub fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("binaural") {
            return Some(Self::Binaural);
        }
        (0..=14)
            .map(Self::SoundSystem)
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surround_permutation_moves_centre_and_lfe() {
        let l = LoudspeakerLayout::Surround5_1;
        // L R Ls Rs C LFE → L R C LFE Ls Rs
        let order: Vec<_> = (0..6).map(|i| l.bitstream_to_render_index(i)).collect();
        assert_eq!(order, vec![0, 1, 4, 5, 2, 3]);
        let l = LoudspeakerLayout::Surround7_1_4;
        let order: Vec<_> = (0..12).map(|i| l.bitstream_to_render_index(i)).collect();
        assert_eq!(order, vec![0, 1, 4, 5, 6, 7, 8, 9, 10, 11, 2, 3]);
        assert_eq!(LoudspeakerLayout::Stereo.bitstream_to_render_index(1), 1);
    }

    #[test]
    fn channel_counts_match_the_renderer() {
        for code in 0..=9 {
            let layout = LoudspeakerLayout::from_code(code, None);
            let roar = layout.roar_input().unwrap();
            assert_eq!(
                layout.channels().unwrap(),
                roar.channels().get(),
                "{layout:?}"
            );
        }
    }

    #[test]
    fn target_names_round_trip() {
        for code in 0..=14 {
            let t = OutputTarget::SoundSystem(code);
            assert_eq!(OutputTarget::from_name(t.name()), Some(t));
        }
        assert_eq!(
            OutputTarget::from_name("Binaural"),
            Some(OutputTarget::Binaural)
        );
    }
}
