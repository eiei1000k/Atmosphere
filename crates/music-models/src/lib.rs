//! Atmosphere 共通型。
//!
//! - 音楽時計の単位は **サンプルフレーム**（ステレオの左右を合わせて 1 フレーム）。
//!   位置は 64 ビット整数 [`FramePos`] で表し、浮動小数の累積誤差を持ち込まない。
//! - 拍・小節の境界は [`MusicalGrid`] が「原点からの絶対拍番号」から毎回計算する。
//!   直前の境界に拍長を足していく方式は使わないため、何千小節進んでも拍ずれが生じない。
//! - テンポは四分音符基準の BPM（Logic Pro と同じ）。内部では 1/1000 BPM の整数で保持する。

/// タイムライン上のサンプルフレーム位置。
pub type FramePos = u64;

/// 基準サンプルレート。最初の製品対象はこのレートのみを保証する。
pub const REFERENCE_SAMPLE_RATE: u32 = 48_000;

/// ミキサーの出力チャンネル数（インターリーブ・ステレオ）。
pub const OUTPUT_CHANNELS: usize = 2;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(transparent)]
        pub struct $name(pub u32);

        impl $name {
            /// 定義表の添字として使う。
            #[inline]
            pub const fn index(self) -> usize {
                self.0 as usize
            }

            /// 定義表の添字から ID を作る。
            ///
            /// # Panics
            /// 添字が `u32` に収まらない場合。
            #[inline]
            pub fn from_index(index: usize) -> Self {
                Self(u32::try_from(index).expect("ID の範囲を超えました"))
            }
        }
    };
}

define_id!(
    /// 状態（Explore / Combat 等）。
    StateId
);
define_id!(
    /// 区間（ループや Intro などの再生単位）。
    SegmentId
);
define_id!(
    /// 区間に重ねるレイヤー（ステム）。
    LayerId
);
define_id!(
    /// ゲームから送られる連続値。
    ParameterId
);
define_id!(
    /// ゲームから送られる単発イベント。
    TriggerId
);
define_id!(
    /// 単発で重ねる短い音（勝利ジングル等）。
    StingerId
);
define_id!(
    /// 音声素材ファイル。
    StemId
);
define_id!(
    /// 状態遷移ルール。
    TransitionId
);
define_id!(
    /// 区間内の名前付き位置。
    MarkerId
);

/// テンポ（四分音符基準）。1/1000 BPM の整数で保持する。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tempo {
    milli_bpm: u32,
}

impl Tempo {
    pub const MIN_BPM: f64 = 10.0;
    pub const MAX_BPM: f64 = 999.0;

    /// BPM から作る。範囲外・非有限値は `None`。小数第 4 位以下は丸める。
    pub fn from_bpm(bpm: f64) -> Option<Self> {
        if !bpm.is_finite() || !(Self::MIN_BPM..=Self::MAX_BPM).contains(&bpm) {
            return None;
        }
        Some(Self {
            milli_bpm: (bpm * 1000.0).round() as u32,
        })
    }

    /// 1/1000 BPM の整数値から作る。
    ///
    /// # Panics
    /// `milli_bpm` が 0 の場合。
    pub const fn from_milli_bpm(milli_bpm: u32) -> Self {
        assert!(milli_bpm > 0, "テンポは正の値が必要です");
        Self { milli_bpm }
    }

    pub const fn milli_bpm(self) -> u32 {
        self.milli_bpm
    }

    pub fn bpm(self) -> f64 {
        f64::from(self.milli_bpm) / 1000.0
    }
}

/// 拍子。拍の単位は分母の音符（6/8 なら 8 分音符が 1 拍）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    numerator: u8,
    denominator: u8,
}

impl TimeSignature {
    pub const FOUR_FOUR: Self = Self {
        numerator: 4,
        denominator: 4,
    };

    /// 分子は 1〜32、分母は 1/2/4/8/16/32 のみ受け付ける。
    pub fn new(numerator: u8, denominator: u8) -> Option<Self> {
        let valid_denominator = matches!(denominator, 1 | 2 | 4 | 8 | 16 | 32);
        if (1..=32).contains(&numerator) && valid_denominator {
            Some(Self {
                numerator,
                denominator,
            })
        } else {
            None
        }
    }

    pub const fn numerator(self) -> u8 {
        self.numerator
    }

    pub const fn denominator(self) -> u8 {
        self.denominator
    }
}

/// 拍・小節とフレーム位置の対応表。
///
/// すべての位置は「グリッド原点からのオフセット」（フレーム）で扱う。
/// 拍 `n` の位置は `round(n × フレーム/拍)` を有理数演算で求めるため、
/// 拍数が増えても誤差が蓄積しない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MusicalGrid {
    sample_rate: u32,
    tempo: Tempo,
    time_signature: TimeSignature,
}

impl MusicalGrid {
    /// # Panics
    /// `sample_rate` が 0 の場合。
    pub fn new(sample_rate: u32, tempo: Tempo, time_signature: TimeSignature) -> Self {
        assert!(sample_rate > 0, "サンプルレートは正の値が必要です");
        Self {
            sample_rate,
            tempo,
            time_signature,
        }
    }

    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub const fn tempo(&self) -> Tempo {
        self.tempo
    }

    pub const fn time_signature(&self) -> TimeSignature {
        self.time_signature
    }

    /// 1 小節の拍数。
    pub const fn beats_per_bar(&self) -> u64 {
        self.time_signature.numerator as u64
    }

    /// フレーム/拍 = 分子 / 分母 の有理数。
    /// sr × 60 × 4 / (BPM × 分母) = sr × 240000 / (milliBPM × 分母)
    #[inline]
    fn frames_per_beat_ratio(&self) -> (u128, u128) {
        let num = u128::from(self.sample_rate) * 240_000;
        let den = u128::from(self.tempo.milli_bpm) * u128::from(self.time_signature.denominator);
        (num, den)
    }

    /// 1 拍のフレーム数（表示・概算用）。境界計算には使わない。
    pub fn frames_per_beat(&self) -> f64 {
        let (num, den) = self.frames_per_beat_ratio();
        num as f64 / den as f64
    }

    /// 1 小節のフレーム数（表示・概算用）。
    pub fn frames_per_bar(&self) -> f64 {
        self.frames_per_beat() * self.beats_per_bar() as f64
    }

    /// 原点から `beat` 拍目（0 始まり）の開始位置。四捨五入（0.5 は切り上げ）。
    pub fn beat_offset(&self, beat: u64) -> FramePos {
        let (num, den) = self.frames_per_beat_ratio();
        // round(beat × num / den) = floor((2 × beat × num + den) / (2 × den))
        ((2 * u128::from(beat) * num + den) / (2 * den)) as FramePos
    }

    /// 原点から `bar` 小節目（0 始まり）の開始位置。
    pub fn bar_offset(&self, bar: u64) -> FramePos {
        self.beat_offset(bar * self.beats_per_bar())
    }

    /// 開始位置が `offset` 以上となる最初の拍番号（0 始まり）。
    pub fn beat_at_or_after(&self, offset: FramePos) -> u64 {
        let (num, den) = self.frames_per_beat_ratio();
        // 概算値から前後に補正する（丸めの影響は 1 拍未満）。
        let mut k = (u128::from(offset) * den / num) as u64;
        while k > 0 && self.beat_offset(k - 1) >= offset {
            k -= 1;
        }
        while self.beat_offset(k) < offset {
            k += 1;
        }
        k
    }

    /// `offset` が拍の開始位置ちょうどなら、その拍番号。
    pub fn beat_exactly_at(&self, offset: FramePos) -> Option<u64> {
        let beat = self.beat_at_or_after(offset);
        (self.beat_offset(beat) == offset).then_some(beat)
    }

    /// `offset` 以上で、拍番号 `phase_beat` から `unit_beats` 拍ごとに並ぶ最初の境界。
    ///
    /// `phase_beat` は区間の 1 小節目が始まった拍番号。区間が拍の途中から始まっても、
    /// 拍番号を基準にするため境界位置は曲頭からの絶対拍位置と一致し続ける。
    ///
    /// 境界ちょうどの位置を渡した場合はその位置を返す（まだ描画されていない境界は「次」に含める）。
    ///
    /// # Panics
    /// `unit_beats` が 0 の場合。
    pub fn boundary_at_or_after(
        &self,
        offset: FramePos,
        phase_beat: u64,
        unit_beats: u64,
    ) -> FramePos {
        assert!(unit_beats > 0, "境界の単位は 1 拍以上が必要です");
        let beat = self.beat_at_or_after(offset);
        let target = if beat <= phase_beat {
            phase_beat
        } else {
            phase_beat + (beat - phase_beat).div_ceil(unit_beats) * unit_beats
        };
        self.beat_offset(target)
    }

    /// 原点を位相 0 とした [`Self::boundary_at_or_after`]。
    pub fn next_boundary(&self, offset: FramePos, unit_beats: u64) -> FramePos {
        self.boundary_at_or_after(offset, 0, unit_beats)
    }

    /// 1 始まりの小節番号と、1 始まりの拍（小数部は拍内の位置）。
    pub fn bar_beat(&self, offset: FramePos) -> (u64, f64) {
        let beats = offset as f64 / self.frames_per_beat();
        let bpb = self.beats_per_bar() as f64;
        let bar = (beats / bpb).floor();
        let beat = beats - bar * bpb;
        (bar as u64 + 1, beat + 1.0)
    }

    /// 1 始まりの小節・拍（拍は小数可）からオフセットを求める。
    /// 整数拍の部分は誤差なく、小数部のみ浮動小数で計算する。
    pub fn offset_of_bar_beat(&self, bar: u64, beat: f64) -> Option<FramePos> {
        if bar == 0 || !beat.is_finite() || beat < 1.0 {
            return None;
        }
        let beat0 = beat - 1.0;
        let whole = beat0.floor();
        let frac = beat0 - whole;
        let total_beats = (bar - 1) * self.beats_per_bar() + whole as u64;
        let base = self.beat_offset(total_beats);
        Some(base + (frac * self.frames_per_beat()).round() as FramePos)
    }

    /// ミリ秒をフレーム数へ変換する（フェード長など）。負値は 0。
    pub fn millis_to_frames(&self, millis: f64) -> u32 {
        if !millis.is_finite() || millis <= 0.0 {
            return 0;
        }
        let frames = (millis * f64::from(self.sample_rate) / 1000.0).round();
        frames.min(f64::from(u32::MAX)) as u32
    }

    /// フレーム位置を秒へ変換する（表示用）。
    pub fn frames_to_seconds(&self, frames: FramePos) -> f64 {
        frames as f64 / f64::from(self.sample_rate)
    }
}

/// 遷移・レイヤー変化・Stinger を実行する同期点。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SyncPoint {
    /// 要求を受けた位置ですぐに実行する。
    Immediate,
    /// 次の拍の頭。
    NextBeat,
    /// 次の小節の頭。
    NextBar,
    /// 区間先頭から数えて `bars` 小節ごとのフレーズ境界。
    NextPhrase { bars: u32 },
    /// 区間内の Marker に再生位置が到達したとき。
    Marker(MarkerId),
}

impl SyncPoint {
    /// 拍単位で表せる同期点の単位拍数。`Immediate` と `Marker` は `None`。
    pub fn unit_beats(self, grid: &MusicalGrid) -> Option<u64> {
        match self {
            Self::NextBeat => Some(1),
            Self::NextBar => Some(grid.beats_per_bar()),
            Self::NextPhrase { bars } => Some(grid.beats_per_bar() * u64::from(bars.max(1))),
            Self::Immediate | Self::Marker(_) => None,
        }
    }
}

/// 聴取者から見た音源の位置（頭部中心の球座標）。
///
/// 向きは ITU-R BS.2051 / ADM と同じ: 方位角 0° が正面、正の値が左回り（+90° が真左）。
/// 仰角は 0° が水平、+90° が真上。距離はメートル。IAMF の書き出しでもこの値を使う。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialPosition {
    /// -180〜180 度。
    pub azimuth: f32,
    /// -90〜90 度。
    pub elevation: f32,
    /// メートル（0 より大きい）。
    pub distance: f32,
}

impl SpatialPosition {
    pub const AZIMUTH_RANGE: (f32, f32) = (-180.0, 180.0);
    pub const ELEVATION_RANGE: (f32, f32) = (-90.0, 90.0);
    /// 距離の上限（メートル）。
    pub const MAX_DISTANCE: f32 = 100.0;

    /// 範囲外の値を丸めて作る。距離は 0.01〜[`Self::MAX_DISTANCE`]。
    pub fn clamped(azimuth: f32, elevation: f32, distance: f32) -> Self {
        let wrap = |a: f32| {
            if a.is_finite() {
                let r = (a + 180.0).rem_euclid(360.0) - 180.0;
                // 180 と -180 は同じ向き。180 を残す
                if r == -180.0 && a > 0.0 { 180.0 } else { r }
            } else {
                0.0
            }
        };
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        Self {
            azimuth: wrap(azimuth),
            elevation: finite(elevation, 0.0).clamp(-90.0, 90.0),
            distance: finite(distance, 1.0).clamp(0.01, Self::MAX_DISTANCE),
        }
    }
}

/// dB をリニアゲインへ変換する。
pub fn db_to_gain(db: f64) -> f32 {
    if db <= -144.0 {
        0.0
    } else {
        10f64.powf(db / 20.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(bpm: f64, num: u8, den: u8) -> MusicalGrid {
        MusicalGrid::new(
            REFERENCE_SAMPLE_RATE,
            Tempo::from_bpm(bpm).unwrap(),
            TimeSignature::new(num, den).unwrap(),
        )
    }

    #[test]
    fn bar_length_120bpm_4_4_is_96000_frames() {
        let g = grid(120.0, 4, 4);
        assert_eq!(g.beat_offset(1), 24_000);
        assert_eq!(g.bar_offset(1), 96_000);
        assert_eq!(g.bar_offset(10), 960_000);
    }

    #[test]
    fn bar_length_96bpm_4_4_is_120000_frames() {
        let g = grid(96.0, 4, 4);
        assert_eq!(g.beat_offset(1), 30_000);
        assert_eq!(g.bar_offset(1), 120_000);
        assert_eq!(g.bar_offset(32), 3_840_000);
    }

    #[test]
    fn six_eight_counts_eighth_notes() {
        // 四分音符 = 120 BPM、6/8 → 8 分音符 1 拍 = 12000 フレーム、1 小節 = 72000
        let g = grid(120.0, 6, 8);
        assert_eq!(g.beat_offset(1), 12_000);
        assert_eq!(g.bar_offset(1), 72_000);
    }

    #[test]
    fn fractional_tempo_does_not_drift() {
        // 93.7 BPM: 1 拍 = 48000×60/93.7 ≒ 30736.39 フレーム
        let g = grid(93.7, 4, 4);
        let exact = |beat: u64| (beat as f64 * 48_000.0 * 60.0 / 93.7).round() as u64;
        for beat in [1, 7, 100, 4_000, 123_457] {
            assert_eq!(g.beat_offset(beat), exact(beat), "beat {beat}");
        }
    }

    #[test]
    fn next_boundary_is_at_or_after() {
        let g = grid(120.0, 4, 4);
        let bar = g.beats_per_bar();
        assert_eq!(g.next_boundary(0, bar), 0);
        assert_eq!(g.next_boundary(1, bar), 96_000);
        assert_eq!(g.next_boundary(95_999, bar), 96_000);
        assert_eq!(g.next_boundary(96_000, bar), 96_000);
        assert_eq!(g.next_boundary(96_001, bar), 192_000);
        assert_eq!(g.next_boundary(1, 1), 24_000);
        assert_eq!(g.next_boundary(96_001, bar * 4), 384_000);
    }

    #[test]
    fn next_boundary_matches_bruteforce_for_odd_tempo() {
        let g = grid(87.3, 7, 8);
        for offset in (0..5_000_000).step_by(9_973) {
            for unit in [1, 7, 28] {
                let got = g.next_boundary(offset, unit);
                let mut k = 0;
                while g.beat_offset(k * unit) < offset {
                    k += 1;
                }
                assert_eq!(got, g.beat_offset(k * unit), "offset {offset} unit {unit}");
            }
        }
    }

    #[test]
    fn phased_boundaries_follow_absolute_beats() {
        let g = grid(120.0, 4, 4);
        // 区間が 3 拍目（拍番号 2）から始まった場合、小節境界は拍番号 2, 6, 10 …
        assert_eq!(g.boundary_at_or_after(1, 2, 4), g.beat_offset(2));
        assert_eq!(g.boundary_at_or_after(48_001, 2, 4), g.beat_offset(6));
        assert_eq!(g.beat_exactly_at(48_000), Some(2));
        assert_eq!(g.beat_exactly_at(48_001), None);
    }

    #[test]
    fn bar_beat_round_trip() {
        let g = grid(96.0, 4, 4);
        assert_eq!(g.offset_of_bar_beat(1, 1.0), Some(0));
        assert_eq!(g.offset_of_bar_beat(3, 1.0), Some(240_000));
        assert_eq!(g.offset_of_bar_beat(2, 3.5), Some(120_000 + 75_000));
        assert_eq!(g.bar_beat(240_000), (3, 1.0));
        assert_eq!(g.offset_of_bar_beat(0, 1.0), None);
    }

    #[test]
    fn tempo_and_signature_validation() {
        assert!(Tempo::from_bpm(0.0).is_none());
        assert!(Tempo::from_bpm(f64::NAN).is_none());
        assert_eq!(Tempo::from_bpm(96.0).unwrap().milli_bpm(), 96_000);
        assert!(TimeSignature::new(4, 3).is_none());
        assert!(TimeSignature::new(0, 4).is_none());
    }

    #[test]
    fn millis_conversion() {
        let g = grid(120.0, 4, 4);
        assert_eq!(g.millis_to_frames(500.0), 24_000);
        assert_eq!(g.millis_to_frames(-1.0), 0);
        assert!((db_to_gain(-6.0) - 0.501_187).abs() < 1e-5);
        assert_eq!(db_to_gain(-200.0), 0.0);
    }

    #[test]
    fn spatial_position_clamps_and_wraps() {
        let p = SpatialPosition::clamped(270.0, 120.0, 0.0);
        assert_eq!(p.azimuth, -90.0);
        assert_eq!(p.elevation, 90.0);
        assert_eq!(p.distance, 0.01);
        assert_eq!(SpatialPosition::clamped(180.0, 0.0, 1.0).azimuth, 180.0);
        assert_eq!(SpatialPosition::clamped(-180.0, 0.0, 1.0).azimuth, -180.0);
        assert_eq!(
            SpatialPosition::clamped(f32::NAN, f32::NAN, f32::NAN).distance,
            1.0
        );
    }
}
