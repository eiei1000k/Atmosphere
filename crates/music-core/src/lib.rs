//! Atmosphere 再生コア。
//!
//! 音楽を **いつ** 変えるかを決める。各フレームでどの音を出すかは `music-dsp`、
//! 両者を素材へ適用するのは `music-runtime` の担当。
//!
//! - [`GraphDef`] — コンパイル済みの状態・区間・レイヤー・遷移規則（不変）
//! - [`Engine`] — 入力（パラメーター・Trigger）を受け、同期点で状態とレイヤーを切り替える
//! - [`EventLog`] — 判断の記録。アプリ・オフライン実行器・Unity で一致を検証する基準

mod engine;
mod graph;
mod log;

pub use engine::{Engine, EngineEvent, TimedEvent};
pub use graph::{
    Condition, GraphDef, GraphError, LayerDef, LayerRuleDef, MarkerDef, ParameterDef,
    ParameterKind, SegmentDef, StateDef, StingerDef, StingerRuleDef, TransitionDef, TriggerDef,
};
pub use log::{CancelReason, DeferReason, EventLog, IgnoreReason, LogEntry, LogKind};
pub use music_models as models;

#[cfg(test)]
mod tests;
