//! 遷移ログ。
//!
//! 「どの入力を、どの位置で、どう判断したか」を記録する。制作アプリ・オフライン実行器・
//! Unity Player が同じバンクとイベント列から同じログを出すことを回帰試験の基準にする。
//! 容量は生成時に確保し、満杯になった場合は破棄数だけを数える（音声スレッドで再確保しない）。

use music_models::{
    FramePos, LayerId, MarkerId, ParameterId, SegmentId, StateId, StingerId, TransitionId,
    TriggerId,
};

/// 予約が取り消された理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelReason {
    /// 条件がヒステリシス幅を超えて外れた。
    ConditionReleased,
    /// 同じ位置以前に状態遷移が予約され、旧状態向けの変化が不要になった。
    SupersededByTransition,
    /// 実行前に目標が元の状態へ戻った。
    Reverted,
    /// 同一フレームで遷移が循環した。
    LoopDetected,
}

/// 遷移要求を採用しなかった理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IgnoreReason {
    /// 予約済みの遷移の優先度以下。
    LowerPriority,
    /// すでにその状態にいる。
    AlreadyInState,
}

/// 予約位置を後ろへずらした理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeferReason {
    /// 最低滞在時間を満たしていない。
    MinDwell,
    /// Marker に到達しないため、次の小節へ代替した。
    MarkerUnreachable(MarkerId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LogKind {
    ParameterChanged {
        parameter: ParameterId,
        value: f64,
    },
    TriggerReceived {
        trigger: TriggerId,
    },
    TransitionScheduled {
        transition: TransitionId,
        at: FramePos,
    },
    TransitionReplaced {
        previous: TransitionId,
        by: TransitionId,
    },
    TransitionIgnored {
        transition: TransitionId,
        reason: IgnoreReason,
    },
    TransitionCancelled {
        transition: TransitionId,
        reason: CancelReason,
    },
    TransitionDeferred {
        transition: TransitionId,
        reason: DeferReason,
        earliest: FramePos,
    },
    SegmentStarted {
        segment: SegmentId,
    },
    StateChanged {
        from: Option<StateId>,
        to: StateId,
    },
    LayerScheduled {
        layer: LayerId,
        on: bool,
        at: FramePos,
    },
    LayerChanged {
        layer: LayerId,
        on: bool,
    },
    LayerCancelled {
        layer: LayerId,
        on: bool,
        reason: CancelReason,
    },
    StingerScheduled {
        stinger: StingerId,
        at: FramePos,
    },
    StingerStarted {
        stinger: StingerId,
    },
    StingerDropped {
        stinger: StingerId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogEntry {
    /// 判断・実行したタイムライン位置。
    pub frame: FramePos,
    pub kind: LogKind,
}

/// 固定容量のログバッファー。
#[derive(Debug)]
pub struct EventLog {
    entries: Vec<LogEntry>,
    dropped: u64,
}

impl EventLog {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
            dropped: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, frame: FramePos, kind: LogKind) {
        if self.entries.len() < self.entries.capacity() {
            self.entries.push(LogEntry { frame, kind });
        } else {
            self.dropped += 1;
        }
    }

    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    /// 容量不足で記録できなかった件数。
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// 記録を取り出して空にする（容量は維持）。
    pub fn drain_into(&mut self, out: &mut Vec<LogEntry>) {
        out.extend_from_slice(&self.entries);
        self.entries.clear();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
