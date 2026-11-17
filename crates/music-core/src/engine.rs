//! 再生スケジューラー。
//!
//! # 時刻の扱い
//! - `position` は次に描画するタイムライン位置（フレーム）。入力（パラメーター・Trigger）は
//!   この位置で受け付けたものとして判定する。ホストは入力の時刻でブロックを分割すれば、
//!   ブロック長に関係なく同じ結果になる。
//! - 拍・小節境界は「グリッド原点 + 拍番号」から毎回計算する。拍の上で区間が切り替わった場合は
//!   拍番号を引き継ぐため、遷移を何度繰り返しても曲頭からの拍位置とずれない。
//! - 区間内の素材位置（ループを含む）は区間の開始位置 `segment_origin` から求める。
//!
//! # 判断規則
//! - 同期点は「要求位置以上で最初の境界」。境界ちょうどの要求はその境界で実行する。
//! - 予約できる状態遷移は 1 件。優先度が高い要求だけが置き換え、同順位は先着を維持する。
//! - 遷移が予約されると、その位置以降に予約されていた旧状態向けのレイヤー変化は取り消す。
//! - パラメーター条件の遷移は、実行前に条件がヒステリシス幅を超えて外れると取り消す。
//! - 最低滞在時間を満たさない遷移は、満たした後の最初の同期点へ延期する。
//!
//! # 実時間性
//! [`Engine::process`] はメモリ確保・I/O・ロックを行わない（出力先 `Vec` は呼び出し側が
//! [`Engine::event_capacity_hint`] 以上の容量を確保しておくこと）。

use std::sync::Arc;

use music_models::{
    FramePos, LayerId, ParameterId, SegmentId, StateId, StingerId, SyncPoint, TransitionId,
    TriggerId,
};

use crate::graph::{Condition, GraphDef, GraphError};
use crate::log::{CancelReason, DeferReason, EventLog, IgnoreReason, LogKind};

/// 同一フレームで適用できる予約の上限（即時遷移の循環対策）。
const MAX_APPLIES_PER_FRAME: u32 = 32;

/// 予約できる Stinger の上限。
const STINGER_QUEUE_CAPACITY: usize = 32;

/// ホスト（Runtime）が音声へ反映するイベント。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EngineEvent {
    /// 区間の開始。それまで鳴っていたレイヤーは `fade_out_previous` で止める。
    SegmentStart {
        segment: SegmentId,
        fade_out_previous: u32,
    },
    /// レイヤーを素材位置 `content` から鳴らし始める。
    LayerOn {
        layer: LayerId,
        content: FramePos,
        fade: u32,
    },
    /// レイヤーを止める。
    LayerOff { layer: LayerId, fade: u32 },
    /// Stinger を先頭から鳴らす。
    Stinger { stinger: StingerId },
    /// 状態が切り替わった（音声処理は不要、通知用）。
    StateChanged { from: Option<StateId>, to: StateId },
}

/// タイムライン位置つきのイベント。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedEvent {
    pub frame: FramePos,
    pub event: EngineEvent,
}

#[derive(Clone, Copy, Debug)]
struct PendingTransition {
    id: TransitionId,
    at: FramePos,
}

#[derive(Clone, Copy, Debug)]
struct PendingLayer {
    at: FramePos,
    on: bool,
    fade: u32,
}

#[derive(Clone, Copy, Debug)]
struct PendingStinger {
    at: FramePos,
    stinger: StingerId,
}

/// 音楽グラフの再生状態。
#[derive(Debug)]
pub struct Engine {
    graph: Arc<GraphDef>,
    core: Core,
}

#[derive(Debug)]
struct Core {
    position: FramePos,
    started: bool,
    state: StateId,
    state_entered: FramePos,
    segment: SegmentId,
    segment_origin: FramePos,
    grid_origin: FramePos,
    grid_phase: u64,
    params: Vec<f64>,
    layer_on: Vec<bool>,
    rule_active: Vec<bool>,
    pending_transition: Option<PendingTransition>,
    pending_layers: Vec<Option<PendingLayer>>,
    pending_stingers: Vec<PendingStinger>,
    log: EventLog,
}

impl Engine {
    /// `log_capacity` は [`Engine::log_mut`] で取り出すまでに保持できるログ件数。
    pub fn new(graph: Arc<GraphDef>, log_capacity: usize) -> Result<Self, GraphError> {
        graph.validate()?;
        let initial = graph.initial_state;
        let core = Core {
            position: 0,
            started: false,
            state: initial,
            state_entered: 0,
            segment: graph.states[initial.index()].segment,
            segment_origin: 0,
            grid_origin: 0,
            grid_phase: 0,
            params: graph
                .parameters
                .iter()
                .map(|p| p.normalize(p.default))
                .collect(),
            layer_on: vec![false; graph.layers.len()],
            rule_active: vec![false; graph.layer_rules.len()],
            pending_transition: None,
            pending_layers: vec![None; graph.layers.len()],
            pending_stingers: Vec::with_capacity(STINGER_QUEUE_CAPACITY),
            log: EventLog::with_capacity(log_capacity),
        };
        Ok(Self { graph, core })
    }

    pub fn graph(&self) -> &Arc<GraphDef> {
        &self.graph
    }

    /// 次に描画するタイムライン位置。
    pub fn position(&self) -> FramePos {
        self.core.position
    }

    pub fn state(&self) -> StateId {
        self.core.state
    }

    pub fn segment(&self) -> SegmentId {
        self.core.segment
    }

    /// 現在の区間が始まったタイムライン位置。
    pub fn segment_origin(&self) -> FramePos {
        self.core.segment_origin
    }

    pub fn parameter(&self, parameter: ParameterId) -> f64 {
        self.core.params[parameter.index()]
    }

    pub fn is_layer_on(&self, layer: LayerId) -> bool {
        self.core.layer_on[layer.index()]
    }

    /// 予約中の状態遷移と実行位置。
    pub fn pending_transition(&self) -> Option<(TransitionId, FramePos)> {
        self.core.pending_transition.map(|p| (p.id, p.at))
    }

    pub fn log(&self) -> &EventLog {
        &self.core.log
    }

    pub fn log_mut(&mut self) -> &mut EventLog {
        &mut self.core.log
    }

    /// 1 回の [`Engine::process`] で出力し得るイベント数の目安。
    pub fn event_capacity_hint(&self) -> usize {
        (self.graph.layers.len() + 4) * 4 + STINGER_QUEUE_CAPACITY
    }

    /// 現在の区間における、タイムライン位置 `frame` の素材位置。
    pub fn content_position(&self, frame: FramePos) -> FramePos {
        self.core.content_at(&self.graph, frame)
    }

    /// パラメーターを更新する。範囲外の値は丸める。
    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) {
        self.core.set_parameter(&self.graph, parameter, value);
    }

    /// Trigger を送る。
    pub fn trigger(&mut self, trigger: TriggerId) {
        self.core.trigger(&self.graph, trigger);
    }

    /// `frames` フレーム分だけ時間を進め、その間に実行したイベントを `out` へ追加する。
    pub fn process(&mut self, frames: u32, out: &mut Vec<TimedEvent>) {
        self.core.process(&self.graph, frames, out);
    }
}

impl Core {
    fn content_at(&self, g: &GraphDef, frame: FramePos) -> FramePos {
        let segment = &g.segments[self.segment.index()];
        segment
            .content_position(frame.saturating_sub(self.segment_origin))
            .unwrap_or(segment.length)
    }

    fn set_parameter(&mut self, g: &GraphDef, parameter: ParameterId, value: f64) {
        let Some(def) = g.parameters.get(parameter.index()) else {
            return;
        };
        let value = def.normalize(value);
        if self.params[parameter.index()] == value {
            return;
        }
        self.params[parameter.index()] = value;
        let now = self.position;
        self.log
            .push(now, LogKind::ParameterChanged { parameter, value });
        if !self.started {
            // 初期状態に入るときにまとめて評価する
            return;
        }

        if let Some(pending) = self.pending_transition {
            let def = &g.transitions[pending.id.index()];
            if def.condition.parameter() == Some(parameter)
                && def.condition.released(&self.params, def.hysteresis)
            {
                self.pending_transition = None;
                self.log.push(
                    now,
                    LogKind::TransitionCancelled {
                        transition: pending.id,
                        reason: CancelReason::ConditionReleased,
                    },
                );
            }
        }
        self.evaluate_level_transitions(g, now);
        self.evaluate_layer_rules(g, now);
    }

    fn trigger(&mut self, g: &GraphDef, trigger: TriggerId) {
        if trigger.index() >= g.triggers.len() {
            return;
        }
        let now = self.position;
        self.log.push(now, LogKind::TriggerReceived { trigger });

        let candidate = self.best_transition(
            g,
            |c, _| matches!(c, Condition::Trigger(t) if *t == trigger),
        );
        if let Some(id) = candidate {
            self.schedule_transition(g, id, now, false);
        }

        for rule in &g.stinger_rules {
            if rule.trigger != trigger
                || !(rule.states.is_empty() || rule.states.contains(&self.state))
            {
                continue;
            }
            let at = self.resolve_sync(g, rule.sync, now, None);
            if self.pending_stingers.len() < self.pending_stingers.capacity() {
                self.pending_stingers.push(PendingStinger {
                    at,
                    stinger: rule.stinger,
                });
                self.log.push(
                    now,
                    LogKind::StingerScheduled {
                        stinger: rule.stinger,
                        at,
                    },
                );
            } else {
                self.log.push(
                    now,
                    LogKind::StingerDropped {
                        stinger: rule.stinger,
                    },
                );
            }
        }
    }

    /// 現在の状態から実行できる遷移のうち、条件を満たす最も優先度の高いもの。
    fn best_transition(
        &self,
        g: &GraphDef,
        accept: impl Fn(&Condition, &[f64]) -> bool,
    ) -> Option<TransitionId> {
        let mut best: Option<(usize, i32)> = None;
        for (i, t) in g.transitions.iter().enumerate() {
            if !t.applies_from(self.state)
                || t.to == self.state
                || !accept(&t.condition, &self.params)
            {
                continue;
            }
            if best.is_none_or(|(_, priority)| t.priority > priority) {
                best = Some((i, t.priority));
            }
        }
        best.map(|(i, _)| TransitionId::from_index(i))
    }

    fn evaluate_level_transitions(&mut self, g: &GraphDef, now: FramePos) {
        let candidate = self.best_transition(g, |c, params| c.is_level() && c.holds(params));
        if let Some(id) = candidate {
            self.schedule_transition(g, id, now, true);
        }
    }

    /// 遷移を予約する。`quiet` はパラメーター更新のたびに出る不採用ログを抑える。
    fn schedule_transition(&mut self, g: &GraphDef, id: TransitionId, now: FramePos, quiet: bool) {
        let def = &g.transitions[id.index()];
        if let Some(pending) = self.pending_transition {
            if pending.id == id {
                return;
            }
            let previous = &g.transitions[pending.id.index()];
            if def.priority <= previous.priority {
                if !quiet {
                    self.log.push(
                        now,
                        LogKind::TransitionIgnored {
                            transition: id,
                            reason: IgnoreReason::LowerPriority,
                        },
                    );
                }
                return;
            }
            self.pending_transition = None;
            self.log.push(
                now,
                LogKind::TransitionReplaced {
                    previous: pending.id,
                    by: id,
                },
            );
        }
        if def.to == self.state {
            if !quiet {
                self.log.push(
                    now,
                    LogKind::TransitionIgnored {
                        transition: id,
                        reason: IgnoreReason::AlreadyInState,
                    },
                );
            }
            return;
        }

        let dwell_until = self.state_entered + g.states[self.state.index()].min_dwell;
        let earliest = now.max(dwell_until);
        if earliest > now {
            self.log.push(
                now,
                LogKind::TransitionDeferred {
                    transition: id,
                    reason: DeferReason::MinDwell,
                    earliest,
                },
            );
        }
        let at = self.resolve_sync(g, def.sync, earliest, Some(id));
        self.pending_transition = Some(PendingTransition { id, at });
        self.log
            .push(now, LogKind::TransitionScheduled { transition: id, at });

        // 遷移位置以降に予約されていた旧状態向けのレイヤー変化は不要になる
        for (index, slot) in self.pending_layers.iter_mut().enumerate() {
            if let Some(layer) = *slot
                && layer.at >= at
            {
                *slot = None;
                self.log.push(
                    now,
                    LogKind::LayerCancelled {
                        layer: LayerId::from_index(index),
                        on: layer.on,
                        reason: CancelReason::SupersededByTransition,
                    },
                );
            }
        }
    }

    /// 同期点を、`from` 以上の具体的なタイムライン位置へ解決する。
    fn resolve_sync(
        &mut self,
        g: &GraphDef,
        sync: SyncPoint,
        from: FramePos,
        transition: Option<TransitionId>,
    ) -> FramePos {
        let grid = &g.grid;
        let rel = from - self.grid_origin;
        let bar_boundary =
            |phase| self.grid_origin + grid.boundary_at_or_after(rel, phase, grid.beats_per_bar());
        match sync {
            SyncPoint::Immediate => from,
            SyncPoint::Marker(marker) => {
                let def = &g.markers[marker.index()];
                if def.segment == self.segment {
                    let segment = &g.segments[self.segment.index()];
                    if let Some(delta) =
                        segment.frames_until_content(from - self.segment_origin, def.offset)
                    {
                        return from + delta;
                    }
                }
                if let Some(transition) = transition {
                    self.log.push(
                        self.position,
                        LogKind::TransitionDeferred {
                            transition,
                            reason: DeferReason::MarkerUnreachable(marker),
                            earliest: from,
                        },
                    );
                }
                bar_boundary(self.grid_phase)
            }
            other => {
                let unit = other
                    .unit_beats(grid)
                    .expect("拍単位の同期点は単位拍数を持つ");
                self.grid_origin + grid.boundary_at_or_after(rel, self.grid_phase, unit)
            }
        }
    }

    fn evaluate_layer_rules(&mut self, g: &GraphDef, now: FramePos) {
        for (index, rule) in g.layer_rules.iter().enumerate() {
            if !g.rule_applies(rule, self.state) {
                continue;
            }
            let was = self.rule_active[index];
            let is = if was {
                !rule.condition.released(&self.params, rule.hysteresis)
            } else {
                rule.condition.holds(&self.params)
            };
            if is != was {
                self.rule_active[index] = is;
                self.update_layer_target(g, rule.layer, now, index);
            }
        }
    }

    /// 状態 `state` でレイヤーを鳴らすべきか。
    fn layer_desired(&self, g: &GraphDef, layer: LayerId, state: StateId) -> bool {
        let def = &g.states[state.index()];
        if g.layers[layer.index()].segment != def.segment {
            return false;
        }
        def.layers.contains(&layer)
            || g.layer_rules.iter().enumerate().any(|(i, rule)| {
                rule.layer == layer && self.rule_active[i] && g.rule_applies(rule, state)
            })
    }

    fn update_layer_target(&mut self, g: &GraphDef, layer: LayerId, now: FramePos, rule: usize) {
        let index = layer.index();
        let desired = self.layer_desired(g, layer, self.state);
        if desired == self.layer_on[index] {
            if let Some(pending) = self.pending_layers[index].take() {
                self.log.push(
                    now,
                    LogKind::LayerCancelled {
                        layer,
                        on: pending.on,
                        reason: CancelReason::Reverted,
                    },
                );
            }
            return;
        }
        if self.pending_layers[index].is_some_and(|p| p.on == desired) {
            return;
        }
        let def = &g.layer_rules[rule];
        let at = self.resolve_sync(g, def.sync, now, None);
        if let Some(transition) = self.pending_transition
            && transition.at <= at
        {
            // 状態遷移の後に来る変化は旧状態向けなので実行しない
            self.pending_layers[index] = None;
            self.log.push(
                now,
                LogKind::LayerCancelled {
                    layer,
                    on: desired,
                    reason: CancelReason::SupersededByTransition,
                },
            );
            return;
        }
        let fade = if desired { def.fade_in } else { def.fade_out };
        self.pending_layers[index] = Some(PendingLayer {
            at,
            on: desired,
            fade,
        });
        self.log.push(
            now,
            LogKind::LayerScheduled {
                layer,
                on: desired,
                at,
            },
        );
    }

    fn enter_state(
        &mut self,
        g: &GraphDef,
        to: StateId,
        at: FramePos,
        fade_out: u32,
        fade_in: u32,
        out: &mut Vec<TimedEvent>,
    ) {
        let from = self.started.then_some(self.state);
        let to_segment = g.states[to.index()].segment;
        let segment_changed = !self.started || to_segment != self.segment;

        if segment_changed {
            if self.started {
                for (index, on) in self.layer_on.iter_mut().enumerate() {
                    if *on {
                        *on = false;
                        self.log.push(
                            at,
                            LogKind::LayerChanged {
                                layer: LayerId::from_index(index),
                                on: false,
                            },
                        );
                    }
                }
                // 拍の上で切り替わったなら拍番号を引き継ぎ、そうでなければ新しい原点を置く
                match g.grid.beat_exactly_at(at - self.grid_origin) {
                    Some(beat) => self.grid_phase = beat,
                    None => {
                        self.grid_origin = at;
                        self.grid_phase = 0;
                    }
                }
            } else {
                self.grid_origin = at;
                self.grid_phase = 0;
            }
            self.started = true;
            self.segment = to_segment;
            self.segment_origin = at;
            out.push(TimedEvent {
                frame: at,
                event: EngineEvent::SegmentStart {
                    segment: to_segment,
                    fade_out_previous: fade_out,
                },
            });
            self.log.push(
                at,
                LogKind::SegmentStarted {
                    segment: to_segment,
                },
            );
        }

        self.state = to;
        self.state_entered = at;
        self.log.push(at, LogKind::StateChanged { from, to });
        out.push(TimedEvent {
            frame: at,
            event: EngineEvent::StateChanged { from, to },
        });

        for (index, slot) in self.pending_layers.iter_mut().enumerate() {
            if let Some(pending) = slot.take() {
                self.log.push(
                    at,
                    LogKind::LayerCancelled {
                        layer: LayerId::from_index(index),
                        on: pending.on,
                        reason: CancelReason::SupersededByTransition,
                    },
                );
            }
        }

        // 新しい状態で有効なレイヤー規則を評価し直す（ヒステリシスの記憶は維持）
        for (index, rule) in g.layer_rules.iter().enumerate() {
            self.rule_active[index] = if g.rule_applies(rule, to) {
                if self.rule_active[index] {
                    !rule.condition.released(&self.params, rule.hysteresis)
                } else {
                    rule.condition.holds(&self.params)
                }
            } else {
                false
            };
        }

        for index in 0..g.layers.len() {
            if g.layers[index].segment != to_segment {
                continue;
            }
            let layer = LayerId::from_index(index);
            let desired = self.layer_desired(g, layer, to);
            if desired == self.layer_on[index] {
                continue;
            }
            self.layer_on[index] = desired;
            let event = if desired {
                EngineEvent::LayerOn {
                    layer,
                    content: self.content_at(g, at),
                    fade: fade_in,
                }
            } else {
                EngineEvent::LayerOff {
                    layer,
                    fade: fade_out,
                }
            };
            out.push(TimedEvent { frame: at, event });
            self.log
                .push(at, LogKind::LayerChanged { layer, on: desired });
        }

        self.evaluate_level_transitions(g, at);
    }

    fn next_due(&self) -> Option<FramePos> {
        let mut next = self.pending_transition.map(|p| p.at);
        let mut consider = |at: FramePos| next = Some(next.map_or(at, |n: FramePos| n.min(at)));
        for pending in self.pending_layers.iter().flatten() {
            consider(pending.at);
        }
        for pending in &self.pending_stingers {
            consider(pending.at);
        }
        next
    }

    fn apply_due(&mut self, g: &GraphDef, at: FramePos, out: &mut Vec<TimedEvent>) {
        if let Some(pending) = self.pending_transition
            && pending.at == at
        {
            self.pending_transition = None;
            let def = &g.transitions[pending.id.index()];
            self.enter_state(g, def.to, at, def.fade_out, def.fade_in, out);
            if let Some(stinger) = def.stinger {
                out.push(TimedEvent {
                    frame: at,
                    event: EngineEvent::Stinger { stinger },
                });
                self.log.push(at, LogKind::StingerStarted { stinger });
            }
        }

        for index in 0..self.pending_layers.len() {
            let Some(pending) = self.pending_layers[index] else {
                continue;
            };
            if pending.at != at {
                continue;
            }
            self.pending_layers[index] = None;
            self.layer_on[index] = pending.on;
            let layer = LayerId::from_index(index);
            let event = if pending.on {
                EngineEvent::LayerOn {
                    layer,
                    content: self.content_at(g, at),
                    fade: pending.fade,
                }
            } else {
                EngineEvent::LayerOff {
                    layer,
                    fade: pending.fade,
                }
            };
            out.push(TimedEvent { frame: at, event });
            self.log.push(
                at,
                LogKind::LayerChanged {
                    layer,
                    on: pending.on,
                },
            );
        }

        let mut i = 0;
        while i < self.pending_stingers.len() {
            if self.pending_stingers[i].at == at {
                let stinger = self.pending_stingers.swap_remove(i).stinger;
                out.push(TimedEvent {
                    frame: at,
                    event: EngineEvent::Stinger { stinger },
                });
                self.log.push(at, LogKind::StingerStarted { stinger });
            } else {
                i += 1;
            }
        }
    }

    fn process(&mut self, g: &GraphDef, frames: u32, out: &mut Vec<TimedEvent>) {
        let end = self.position + u64::from(frames);
        if !self.started {
            self.enter_state(g, g.initial_state, self.position, 0, 0, out);
        }
        let mut last = FramePos::MAX;
        let mut applies_at_same_frame = 0;
        while let Some(at) = self.next_due() {
            if at >= end {
                break;
            }
            if at == last {
                applies_at_same_frame += 1;
                if applies_at_same_frame >= MAX_APPLIES_PER_FRAME
                    && let Some(pending) = self.pending_transition.take()
                {
                    self.log.push(
                        at,
                        LogKind::TransitionCancelled {
                            transition: pending.id,
                            reason: CancelReason::LoopDetected,
                        },
                    );
                }
            } else {
                last = at;
                applies_at_same_frame = 0;
            }
            self.position = at;
            self.apply_due(g, at, out);
        }
        self.position = end;
    }
}
