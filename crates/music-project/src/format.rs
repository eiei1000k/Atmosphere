//! `.improj`（JSON）の編集形式 v1。
//!
//! 作曲者が直接読み書きできることを優先し、時間は小節・拍・ミリ秒で書く。
//! 小節番号は DAW と同じ 1 始まりで、`loopBars: [1, 32]` は 1〜32 小節目を含む。
//! JSON にはコメントがないため、主要な要素は `note` に説明を書ける。

use serde::{Deserialize, Serialize};

pub const PROJECT_FORMAT: &str = "atmosphere.project";
pub const PROJECT_VERSION: u32 = 1;

fn default_sample_rate() -> u32 {
    music_models::REFERENCE_SAMPLE_RATE
}

fn default_time_signature() -> [u8; 2] {
    [4, 4]
}

fn default_sync() -> String {
    "nextBar".into()
}

fn default_gain_db() -> f64 {
    0.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectFile {
    /// エディター補完用の JSON Schema の場所（任意、再生には使わない）。
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// 常に `"atmosphere.project"`。
    pub format: String,
    /// 編集形式の版。
    pub version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    pub tempo: TempoSpec,
    /// 調性（表示用）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub stems: Vec<StemSpec>,
    #[serde(default)]
    pub parameters: Vec<ParameterSpec>,
    #[serde(default)]
    pub triggers: Vec<TriggerSpec>,
    pub segments: Vec<SegmentSpec>,
    #[serde(default)]
    pub layers: Vec<LayerSpec>,
    pub states: Vec<StateSpec>,
    pub initial_state: String,
    #[serde(default)]
    pub transitions: Vec<TransitionSpec>,
    #[serde(default)]
    pub layer_rules: Vec<LayerRuleSpec>,
    #[serde(default)]
    pub stingers: Vec<StingerSpec>,
    #[serde(default)]
    pub stinger_rules: Vec<StingerRuleSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TempoSpec {
    /// 四分音符基準の BPM。
    pub bpm: f64,
    #[serde(default = "default_time_signature")]
    pub time_signature: [u8; 2],
}

/// 音声素材。パスはプロジェクトファイルからの相対パス。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StemSpec {
    pub id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ParameterType {
    Float,
    Integer,
    Boolean,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParameterSpec {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ParameterType,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub default: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TriggerSpec {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SegmentSpec {
    pub id: String,
    pub length_bars: u32,
    /// ループする小節範囲（1 始まり、両端を含む）。省略時はループしない。
    #[serde(default)]
    pub loop_bars: Option<[u32; 2]>,
    #[serde(default)]
    pub markers: Vec<MarkerSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MarkerSpec {
    pub id: String,
    /// 1 始まりの小節番号。
    pub bar: u32,
    /// 1 始まりの拍（小数可）。
    #[serde(default = "one")]
    pub beat: f64,
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerSpec {
    pub id: String,
    pub segment: String,
    pub stem: String,
    #[serde(default = "default_gain_db")]
    pub gain_db: f64,
    /// 空間上の位置。省略すると配置せず、素材のステレオをそのまま鳴らす。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<PositionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateSpec {
    pub id: String,
    pub segment: String,
    /// この状態で常に鳴らすレイヤー。
    #[serde(default)]
    pub layers: Vec<String>,
    /// 次の遷移を許可するまでの最低滞在（小節、小数可）。
    #[serde(default)]
    pub min_dwell_bars: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// 条件。`{"trigger": "id"}` または `{"parameter": "id", "atLeast": 0.5}` / `{"parameter": "id", "atMost": 48}`。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransitionSpec {
    /// 省略時は `"<from>-to-<to>"`。
    #[serde(default)]
    pub id: Option<String>,
    /// 遷移元。`"*"` または省略ですべての状態から。
    #[serde(default)]
    pub from: Option<String>,
    pub to: String,
    pub when: ConditionSpec,
    /// `immediate` / `nextBeat` / `nextBar` / `nextPhrase:<小節数>` / `marker:<id>`
    #[serde(default = "default_sync")]
    pub sync: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub hysteresis: f64,
    #[serde(default)]
    pub fade_out_ms: f64,
    #[serde(default)]
    pub fade_in_ms: f64,
    #[serde(default)]
    pub stinger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerRuleSpec {
    pub layer: String,
    /// 適用する状態。省略時はレイヤーの区間を使うすべての状態。
    #[serde(default)]
    pub states: Vec<String>,
    pub when: ConditionSpec,
    #[serde(default)]
    pub hysteresis: f64,
    #[serde(default = "default_sync")]
    pub sync: String,
    #[serde(default)]
    pub fade_in_ms: f64,
    #[serde(default)]
    pub fade_out_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn default_distance() -> f64 {
    1.0
}

/// 聴取者から見た位置。方位角 0° が正面で左回りが正（+90° が真左）、仰角 +90° が真上、距離はメートル。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PositionSpec {
    pub azimuth: f64,
    #[serde(default)]
    pub elevation: f64,
    #[serde(default = "default_distance")]
    pub distance: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StingerSpec {
    pub id: String,
    pub stem: String,
    #[serde(default = "default_gain_db")]
    pub gain_db: f64,
    /// 空間上の位置。省略すると配置せず、素材のステレオをそのまま鳴らす。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<PositionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StingerRuleSpec {
    pub trigger: String,
    pub stinger: String,
    #[serde(default)]
    pub states: Vec<String>,
    #[serde(default = "default_sync")]
    pub sync: String,
}
