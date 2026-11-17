//! 遷移ログを人とツールが読める形に変換する。

use music_runtime::music_core::{
    CancelReason, DeferReason, GraphDef, IgnoreReason, LogEntry, LogKind,
};
use music_runtime::music_models::{FramePos, MusicalGrid};
use serde::Serialize;

/// JSON へ書き出す 1 件の記録。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRecord {
    pub frame: FramePos,
    pub seconds: f64,
    /// 曲頭からの「小節:拍」（1 始まり）。
    pub position: String,
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// 予約した実行位置。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<FramePos>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 曲頭からの「小節:拍」表記。
pub fn position(grid: &MusicalGrid, frame: FramePos) -> String {
    let (bar, beat) = grid.bar_beat(frame);
    format!("{bar}:{beat:.3}")
}

fn cancel_reason(reason: CancelReason) -> &'static str {
    match reason {
        CancelReason::ConditionReleased => "conditionReleased",
        CancelReason::SupersededByTransition => "supersededByTransition",
        CancelReason::Reverted => "reverted",
        CancelReason::LoopDetected => "loopDetected",
    }
}

pub fn to_record(graph: &GraphDef, entry: &LogEntry) -> LogRecord {
    let mut record = LogRecord {
        frame: entry.frame,
        seconds: graph.grid.frames_to_seconds(entry.frame),
        position: position(&graph.grid, entry.frame),
        event: String::new(),
        name: None,
        from: None,
        to: None,
        at: None,
        value: None,
        reason: None,
    };
    let state = |id: music_runtime::music_models::StateId| graph.states[id.index()].name.clone();
    let transition =
        |id: music_runtime::music_models::TransitionId| graph.transitions[id.index()].name.clone();
    let layer = |id: music_runtime::music_models::LayerId| graph.layers[id.index()].name.clone();
    let stinger =
        |id: music_runtime::music_models::StingerId| graph.stingers[id.index()].name.clone();
    let (event, name) = match entry.kind {
        LogKind::ParameterChanged { parameter, value } => {
            record.value = Some(value);
            (
                "parameterChanged",
                graph.parameters[parameter.index()].name.clone(),
            )
        }
        LogKind::TriggerReceived { trigger } => (
            "triggerReceived",
            graph.triggers[trigger.index()].name.clone(),
        ),
        LogKind::TransitionScheduled { transition: t, at } => {
            record.at = Some(at);
            record.to = Some(state(graph.transitions[t.index()].to));
            ("transitionScheduled", transition(t))
        }
        LogKind::TransitionReplaced { previous, by } => {
            record.from = Some(transition(previous));
            ("transitionReplaced", transition(by))
        }
        LogKind::TransitionIgnored {
            transition: t,
            reason,
        } => {
            record.reason = Some(
                match reason {
                    IgnoreReason::LowerPriority => "lowerPriority",
                    IgnoreReason::AlreadyInState => "alreadyInState",
                }
                .into(),
            );
            ("transitionIgnored", transition(t))
        }
        LogKind::TransitionCancelled {
            transition: t,
            reason,
        } => {
            record.reason = Some(cancel_reason(reason).into());
            ("transitionCancelled", transition(t))
        }
        LogKind::TransitionDeferred {
            transition: t,
            reason,
            earliest,
        } => {
            record.at = Some(earliest);
            record.reason = Some(match reason {
                DeferReason::MinDwell => "minDwell".into(),
                DeferReason::MarkerUnreachable(m) => {
                    format!("markerUnreachable:{}", graph.markers[m.index()].name)
                }
            });
            ("transitionDeferred", transition(t))
        }
        LogKind::SegmentStarted { segment } => (
            "segmentStarted",
            graph.segments[segment.index()].name.clone(),
        ),
        LogKind::StateChanged { from, to } => {
            record.from = from.map(state);
            ("stateChanged", state(to))
        }
        LogKind::LayerScheduled { layer: l, on, at } => {
            record.at = Some(at);
            record.to = Some(if on { "on" } else { "off" }.into());
            ("layerScheduled", layer(l))
        }
        LogKind::LayerChanged { layer: l, on } => {
            (if on { "layerOn" } else { "layerOff" }, layer(l))
        }
        LogKind::LayerCancelled {
            layer: l,
            on,
            reason,
        } => {
            record.to = Some(if on { "on" } else { "off" }.into());
            record.reason = Some(cancel_reason(reason).into());
            ("layerCancelled", layer(l))
        }
        LogKind::StingerScheduled { stinger: s, at } => {
            record.at = Some(at);
            ("stingerScheduled", stinger(s))
        }
        LogKind::StingerStarted { stinger: s } => ("stingerStarted", stinger(s)),
        LogKind::StingerDropped { stinger: s } => ("stingerDropped", stinger(s)),
    };
    record.event = event.into();
    record.name = Some(name);
    record
}

/// 端末表示用の 1 行。
pub fn format_line(record: &LogRecord) -> String {
    let mut detail = Vec::new();
    if let Some(from) = &record.from {
        detail.push(format!("from={from}"));
    }
    if let Some(to) = &record.to {
        detail.push(format!("to={to}"));
    }
    if let Some(at) = record.at {
        detail.push(format!("at={at}"));
    }
    if let Some(value) = record.value {
        detail.push(format!("value={value}"));
    }
    if let Some(reason) = &record.reason {
        detail.push(format!("reason={reason}"));
    }
    format!(
        "{:>10}  {:>10}  {:<20} {:<18} {}",
        record.frame,
        record.position,
        record.event,
        record.name.as_deref().unwrap_or(""),
        detail.join(" ")
    )
}
