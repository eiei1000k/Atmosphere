//! music-core の判断規則の試験。

use std::sync::Arc;

use music_models::{
    FramePos, LayerId, MusicalGrid, ParameterId, SegmentId, StateId, StingerId, SyncPoint, Tempo,
    TimeSignature, TransitionId, TriggerId,
};

use crate::{
    CancelReason, Condition, DeferReason, Engine, EngineEvent, GraphDef, IgnoreReason, LayerDef,
    LayerRuleDef, LogEntry, LogKind, MarkerDef, ParameterDef, ParameterKind, SegmentDef, StateDef,
    StingerDef, StingerRuleDef, TimedEvent, TransitionDef, TriggerDef,
};

const SR: u32 = 48_000;

struct Builder {
    g: GraphDef,
}

impl Builder {
    fn new(bpm: f64) -> Self {
        let grid = MusicalGrid::new(SR, Tempo::from_bpm(bpm).unwrap(), TimeSignature::FOUR_FOUR);
        Self {
            g: GraphDef {
                name: "test".into(),
                grid,
                stems: vec![],
                parameters: vec![],
                triggers: vec![],
                segments: vec![],
                markers: vec![],
                layers: vec![],
                states: vec![],
                transitions: vec![],
                layer_rules: vec![],
                stingers: vec![],
                stinger_rules: vec![],
                initial_state: StateId(0),
            },
        }
    }

    fn bar(&self, n: u64) -> FramePos {
        self.g.grid.bar_offset(n)
    }

    fn segment(&mut self, name: &str, bars: u64, looped: bool) -> SegmentId {
        let length = self.bar(bars);
        self.g.segments.push(SegmentDef {
            name: name.into(),
            length,
            loop_range: looped.then_some((0, length)),
        });
        SegmentId::from_index(self.g.segments.len() - 1)
    }

    fn stem(&mut self, name: &str) -> music_models::StemId {
        self.g.stems.push(name.into());
        music_models::StemId::from_index(self.g.stems.len() - 1)
    }

    fn layer(&mut self, name: &str, segment: SegmentId) -> LayerId {
        let stem = self.stem(name);
        self.g.layers.push(LayerDef {
            name: name.into(),
            segment,
            stem,
            gain: 1.0,
            position: None,
        });
        LayerId::from_index(self.g.layers.len() - 1)
    }

    fn state(
        &mut self,
        name: &str,
        segment: SegmentId,
        layers: &[LayerId],
        dwell_bars: u64,
    ) -> StateId {
        let min_dwell = self.bar(dwell_bars);
        self.g.states.push(StateDef {
            name: name.into(),
            segment,
            layers: layers.to_vec(),
            min_dwell,
        });
        StateId::from_index(self.g.states.len() - 1)
    }

    fn trigger(&mut self, name: &str) -> TriggerId {
        self.g.triggers.push(TriggerDef { name: name.into() });
        TriggerId::from_index(self.g.triggers.len() - 1)
    }

    fn param(&mut self, name: &str, min: f64, max: f64, default: f64) -> ParameterId {
        self.g.parameters.push(ParameterDef {
            name: name.into(),
            kind: ParameterKind::Float,
            min,
            max,
            default,
        });
        ParameterId::from_index(self.g.parameters.len() - 1)
    }

    fn stinger(&mut self, name: &str) -> StingerId {
        let stem = self.stem(name);
        self.g.stingers.push(StingerDef {
            name: name.into(),
            stem,
            gain: 1.0,
            position: None,
        });
        StingerId::from_index(self.g.stingers.len() - 1)
    }

    #[allow(clippy::too_many_arguments)]
    fn transition(
        &mut self,
        name: &str,
        from: Option<StateId>,
        to: StateId,
        condition: Condition,
        hysteresis: f64,
        sync: SyncPoint,
        priority: i32,
    ) -> TransitionId {
        self.g.transitions.push(TransitionDef {
            name: name.into(),
            from,
            to,
            condition,
            hysteresis,
            sync,
            priority,
            fade_out: 0,
            fade_in: 0,
            stinger: None,
        });
        TransitionId::from_index(self.g.transitions.len() - 1)
    }

    fn build(self) -> Arc<GraphDef> {
        Arc::new(self.g)
    }
}

#[derive(Clone, Copy)]
enum In {
    T(TriggerId),
    P(ParameterId, f64),
}

struct Run {
    log: Vec<LogEntry>,
    events: Vec<TimedEvent>,
    engine: Engine,
}

impl Run {
    /// 初期状態への進入を除いた状態変化。
    fn state_changes(&self) -> Vec<(FramePos, StateId)> {
        self.log
            .iter()
            .filter_map(|e| match e.kind {
                LogKind::StateChanged { from: Some(_), to } => Some((e.frame, to)),
                _ => None,
            })
            .collect()
    }

    fn has(&self, kind: LogKind) -> bool {
        self.log.iter().any(|e| e.kind == kind)
    }

    fn layer_changes(&self, layer: LayerId) -> Vec<(FramePos, bool)> {
        self.log
            .iter()
            .filter_map(|e| match e.kind {
                LogKind::LayerChanged { layer: l, on } if l == layer => Some((e.frame, on)),
                _ => None,
            })
            .collect()
    }
}

/// 入力の時刻でブロックを分割しながら `until` まで進める。
fn run(graph: &Arc<GraphDef>, inputs: &[(FramePos, In)], until: FramePos, block: u32) -> Run {
    let mut engine = Engine::new(Arc::clone(graph), 1 << 16).unwrap();
    let mut inputs = inputs.to_vec();
    inputs.sort_by_key(|(frame, _)| *frame);
    let mut log = Vec::new();
    let mut events = Vec::new();
    let mut buffer = Vec::with_capacity(engine.event_capacity_hint());
    let mut next_input = 0;
    while engine.position() < until {
        while next_input < inputs.len() && inputs[next_input].0 <= engine.position() {
            match inputs[next_input].1 {
                In::T(t) => engine.trigger(t),
                In::P(p, v) => engine.set_parameter(p, v),
            }
            next_input += 1;
        }
        let position = engine.position();
        let next = inputs
            .get(next_input)
            .map_or(until, |(f, _)| (*f).min(until));
        let frames = u64::from(block).min(next - position);
        buffer.clear();
        engine.process(frames as u32, &mut buffer);
        events.extend_from_slice(&buffer);
        engine.log_mut().drain_into(&mut log);
    }
    Run {
        log,
        events,
        engine,
    }
}

struct TwoSegments {
    graph: Arc<GraphDef>,
    go: TriggerId,
    back: TriggerId,
    first: StateId,
    second: StateId,
    layer_b: LayerId,
}

fn two_segments(bpm: f64, go_sync: SyncPoint, back_sync: SyncPoint) -> TwoSegments {
    let mut b = Builder::new(bpm);
    let seg_a = b.segment("a", 4, true);
    let seg_b = b.segment("b", 4, true);
    let layer_a = b.layer("a", seg_a);
    let layer_b = b.layer("b", seg_b);
    let first = b.state("first", seg_a, &[layer_a], 0);
    let second = b.state("second", seg_b, &[layer_b], 0);
    let go = b.trigger("go");
    let back = b.trigger("back");
    b.transition(
        "go",
        Some(first),
        second,
        Condition::Trigger(go),
        0.0,
        go_sync,
        0,
    );
    b.transition(
        "back",
        Some(second),
        first,
        Condition::Trigger(back),
        0.0,
        back_sync,
        0,
    );
    TwoSegments {
        graph: b.build(),
        go,
        back,
        first,
        second,
        layer_b,
    }
}

/// 受け入れ条件①: 48kHz・120 BPM・4/4 で、曲頭直後に送った NextBar 要求が 96,000 フレーム目で発火する。
#[test]
fn next_bar_request_just_after_start_fires_at_frame_96000() {
    let t = two_segments(120.0, SyncPoint::NextBar, SyncPoint::NextBar);
    let r = run(&t.graph, &[(1, In::T(t.go))], 288_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, t.second)]);
    assert!(r.events.contains(&TimedEvent {
        frame: 96_000,
        event: EngineEvent::LayerOn {
            layer: t.layer_b,
            content: 0,
            fade: 0
        }
    }));
    assert!(r.has(LogKind::TransitionScheduled {
        transition: TransitionId(0),
        at: 96_000
    }));
}

#[test]
fn request_exactly_on_a_bar_line_uses_that_bar() {
    let t = two_segments(120.0, SyncPoint::NextBar, SyncPoint::NextBar);
    let r = run(&t.graph, &[(96_000, In::T(t.go))], 288_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, t.second)]);
    let r = run(&t.graph, &[(95_999, In::T(t.go))], 288_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, t.second)]);
    let r = run(&t.graph, &[(96_001, In::T(t.go))], 288_000, 256);
    assert_eq!(r.state_changes(), vec![(192_000, t.second)]);
}

#[test]
fn result_does_not_depend_on_block_size() {
    let t = two_segments(120.0, SyncPoint::NextBar, SyncPoint::NextBeat);
    let inputs = [
        (50_001, In::T(t.go)),
        (130_000, In::T(t.back)),
        (131_000, In::T(t.go)),
        (300_123, In::T(t.back)),
    ];
    let reference = run(&t.graph, &inputs, 480_000, 256);
    assert!(!reference.state_changes().is_empty());
    for block in [1, 7, 4_096, 1_000_000] {
        let r = run(&t.graph, &inputs, 480_000, block);
        assert_eq!(r.log, reference.log, "block {block}");
        assert_eq!(r.events, reference.events, "block {block}");
    }
}

/// DEV-001: 連続した遷移要求で拍ずれが発生しない（小数 BPM を含む）。
#[test]
fn repeated_requests_never_drift_from_the_bar_grid() {
    for bpm in [96.0, 93.7, 87.3, 141.111] {
        let t = two_segments(bpm, SyncPoint::NextBar, SyncPoint::NextBar);
        let grid = t.graph.grid;
        let mut inputs = Vec::new();
        let mut expected = Vec::new();
        for k in 0..200u64 {
            let start = grid.bar_offset(k);
            let length = grid.bar_offset(k + 1) - start;
            let inside = 1 + (k * 7_919) % (length - 1);
            let (trigger, to) = if k % 2 == 0 {
                (t.go, t.second)
            } else {
                (t.back, t.first)
            };
            inputs.push((start + inside, In::T(trigger)));
            expected.push((grid.bar_offset(k + 1), to));
        }
        let r = run(&t.graph, &inputs, grid.bar_offset(202), 512);
        assert_eq!(r.state_changes(), expected, "bpm {bpm}");
    }
}

#[test]
fn next_beat_and_next_phrase() {
    let t = two_segments(
        120.0,
        SyncPoint::NextBeat,
        SyncPoint::NextPhrase { bars: 2 },
    );
    let r = run(
        &t.graph,
        &[(1, In::T(t.go)), (24_001, In::T(t.back))],
        480_000,
        256,
    );
    // go: 次の拍 = 24,000。second は拍番号 1 から始まるので、2 小節フレーズの境界は拍番号 9 = 216,000
    assert_eq!(
        r.state_changes(),
        vec![(24_000, t.second), (216_000, t.first)]
    );
}

#[test]
fn segment_started_on_a_beat_keeps_absolute_beat_numbers() {
    let t = two_segments(120.0, SyncPoint::NextBeat, SyncPoint::NextBar);
    let r = run(
        &t.graph,
        &[(30_000, In::T(t.go)), (50_000, In::T(t.back))],
        480_000,
        256,
    );
    // second は拍番号 2（48,000）から始まり、その 1 小節後は拍番号 6（144,000）
    assert_eq!(
        r.state_changes(),
        vec![(48_000, t.second), (144_000, t.first)]
    );
}

#[test]
fn immediate_transition_reanchors_the_grid() {
    let t = two_segments(120.0, SyncPoint::Immediate, SyncPoint::NextBar);
    let r = run(
        &t.graph,
        &[(10_000, In::T(t.go)), (10_001, In::T(t.back))],
        480_000,
        256,
    );
    assert_eq!(
        r.state_changes(),
        vec![(10_000, t.second), (106_000, t.first)]
    );
}

#[test]
fn priority_replaces_and_equal_priority_keeps_first() {
    let mut b = Builder::new(120.0);
    let seg = b.segment("loop", 4, true);
    let base = b.layer("base", seg);
    let start = b.state("start", seg, &[base], 0);
    let x = b.state("x", seg, &[base], 0);
    let y = b.state("y", seg, &[base], 0);
    let lo = b.trigger("lo");
    let eq = b.trigger("eq");
    let hi = b.trigger("hi");
    let t_lo = b.transition(
        "lo",
        Some(start),
        x,
        Condition::Trigger(lo),
        0.0,
        SyncPoint::NextBar,
        1,
    );
    let t_eq = b.transition(
        "eq",
        Some(start),
        y,
        Condition::Trigger(eq),
        0.0,
        SyncPoint::NextBar,
        1,
    );
    let t_hi = b.transition(
        "hi",
        Some(start),
        y,
        Condition::Trigger(hi),
        0.0,
        SyncPoint::NextBar,
        10,
    );
    let g = b.build();
    let r = run(
        &g,
        &[
            (1, In::T(lo)),
            (2, In::T(eq)),
            (3, In::T(hi)),
            (4, In::T(lo)),
        ],
        200_000,
        256,
    );
    assert_eq!(r.state_changes(), vec![(96_000, y)]);
    assert!(r.has(LogKind::TransitionIgnored {
        transition: t_eq,
        reason: IgnoreReason::LowerPriority
    }));
    assert!(r.has(LogKind::TransitionReplaced {
        previous: t_lo,
        by: t_hi
    }));
    assert!(r.has(LogKind::TransitionIgnored {
        transition: t_lo,
        reason: IgnoreReason::LowerPriority
    }));
}

#[test]
fn min_dwell_defers_the_return() {
    let mut b = Builder::new(120.0);
    let seg_a = b.segment("a", 4, true);
    let seg_b = b.segment("b", 4, true);
    let la = b.layer("a", seg_a);
    let lb = b.layer("b", seg_b);
    let first = b.state("first", seg_a, &[la], 0);
    let second = b.state("second", seg_b, &[lb], 4);
    let go = b.trigger("go");
    let back = b.trigger("back");
    b.transition(
        "go",
        Some(first),
        second,
        Condition::Trigger(go),
        0.0,
        SyncPoint::NextBar,
        0,
    );
    let t_back = b.transition(
        "back",
        Some(second),
        first,
        Condition::Trigger(back),
        0.0,
        SyncPoint::NextBar,
        0,
    );
    let g = b.build();
    let r = run(&g, &[(1, In::T(go)), (96_001, In::T(back))], 700_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, second), (480_000, first)]);
    assert!(r.has(LogKind::TransitionDeferred {
        transition: t_back,
        reason: DeferReason::MinDwell,
        earliest: 480_000
    }));
}

struct Boss {
    graph: Arc<GraphDef>,
    hp: ParameterId,
    defeated: TriggerId,
    battle: StateId,
    victory: StateId,
    tension: LayerId,
    stinger: StingerId,
}

fn boss() -> Boss {
    let mut b = Builder::new(120.0);
    let battle_loop = b.segment("battle_loop", 8, true);
    let tail = b.segment("victory_tail", 2, false);
    let base = b.layer("base", battle_loop);
    let drums = b.layer("drums", battle_loop);
    let tension = b.layer("tension", battle_loop);
    let stinger = b.stinger("victory");
    let hp = b.param("boss_hp", 0.0, 100.0, 100.0);
    let defeated = b.trigger("boss_defeated");
    let battle = b.state("battle", battle_loop, &[base, drums], 0);
    let victory = b.state("victory", tail, &[], 0);
    let t = b.transition(
        "victory",
        Some(battle),
        victory,
        Condition::Trigger(defeated),
        0.0,
        SyncPoint::NextBar,
        100,
    );
    b.g.transitions[t.index()].stinger = Some(stinger);
    b.g.layer_rules.push(LayerRuleDef {
        layer: tension,
        states: vec![battle],
        condition: Condition::AtMost {
            parameter: hp,
            value: 48.0,
        },
        hysteresis: 2.0,
        sync: SyncPoint::NextBar,
        fade_in: 0,
        fade_out: 24_000,
    });
    Boss {
        graph: b.build(),
        hp,
        defeated,
        battle,
        victory,
        tension,
        stinger,
    }
}

/// 「ボス HP が 48 になったら次小節で Tension を追加し、その直前に撃破された場合は Victory を優先する」
#[test]
fn defeat_before_the_bar_overrides_pending_tension() {
    let b = boss();
    let bar = |n| b.graph.grid.bar_offset(n);
    let r = run(
        &b.graph,
        &[
            (bar(1) + 1, In::P(b.hp, 70.0)),
            (bar(2) + 48_000, In::P(b.hp, 48.0)),
            (bar(2) + 80_000, In::T(b.defeated)),
        ],
        bar(5),
        256,
    );
    assert_eq!(r.state_changes(), vec![(bar(3), b.victory)]);
    assert!(r.layer_changes(b.tension).is_empty());
    assert!(r.has(LogKind::LayerCancelled {
        layer: b.tension,
        on: true,
        reason: CancelReason::SupersededByTransition
    }));
    assert!(
        r.log
            .iter()
            .any(|e| e.frame == bar(3) && e.kind == LogKind::StingerStarted { stinger: b.stinger })
    );
    assert_eq!(r.engine.state(), b.victory);
}

#[test]
fn tension_enters_when_defeat_comes_later() {
    let b = boss();
    let bar = |n| b.graph.grid.bar_offset(n);
    let r = run(
        &b.graph,
        &[
            (bar(2) + 48_000, In::P(b.hp, 48.0)),
            (bar(4) + 1_000, In::T(b.defeated)),
        ],
        bar(6),
        256,
    );
    assert_eq!(
        r.layer_changes(b.tension),
        vec![(bar(3), true), (bar(5), false)]
    );
    assert_eq!(r.state_changes(), vec![(bar(5), b.victory)]);
    assert_eq!(b.battle, StateId(0));
}

#[test]
fn layer_hysteresis_and_revert() {
    let b = boss();
    let r = run(
        &b.graph,
        &[
            (1, In::P(b.hp, 48.0)),
            (100_000, In::P(b.hp, 49.0)),
            (110_000, In::P(b.hp, 50.0)),
            (120_000, In::P(b.hp, 51.0)),
            (150_000, In::P(b.hp, 47.0)),
        ],
        300_000,
        256,
    );
    assert_eq!(r.layer_changes(b.tension), vec![(96_000, true)]);
    assert!(r.has(LogKind::LayerScheduled {
        layer: b.tension,
        on: false,
        at: 192_000
    }));
    assert!(r.has(LogKind::LayerCancelled {
        layer: b.tension,
        on: false,
        reason: CancelReason::Reverted
    }));
    assert!(r.engine.is_layer_on(b.tension));
}

#[test]
fn level_transition_is_cancelled_when_its_condition_releases() {
    let mut b = Builder::new(120.0);
    let seg = b.segment("loop", 4, true);
    let base = b.layer("base", seg);
    let explore = b.state("explore", seg, &[base], 0);
    let combat = b.state("combat", seg, &[base], 0);
    let intensity = b.param("intensity", 0.0, 1.0, 0.0);
    let t = b.transition(
        "engage",
        Some(explore),
        combat,
        Condition::AtLeast {
            parameter: intensity,
            value: 0.5,
        },
        0.1,
        SyncPoint::NextBar,
        0,
    );
    let g = b.build();
    let r = run(
        &g,
        &[
            (1, In::P(intensity, 0.6)),
            (1_000, In::P(intensity, 0.45)),
            (2_000, In::P(intensity, 0.3)),
            (100_000, In::P(intensity, 0.7)),
        ],
        300_000,
        256,
    );
    assert!(r.has(LogKind::TransitionCancelled {
        transition: t,
        reason: CancelReason::ConditionReleased
    }));
    assert_eq!(r.state_changes(), vec![(192_000, combat)]);
}

#[test]
fn marker_sync_waits_for_the_loop_to_come_around() {
    let mut b = Builder::new(120.0);
    let seg_a = b.segment("a", 4, true);
    let seg_b = b.segment("b", 4, true);
    let la = b.layer("a", seg_a);
    let lb = b.layer("b", seg_b);
    let first = b.state("first", seg_a, &[la], 0);
    let second = b.state("second", seg_b, &[lb], 0);
    let go = b.trigger("go");
    let offset = b.bar(1);
    b.g.markers.push(MarkerDef {
        name: "drop".into(),
        segment: seg_a,
        offset,
    });
    b.transition(
        "go",
        Some(first),
        second,
        Condition::Trigger(go),
        0.0,
        SyncPoint::Marker(music_models::MarkerId(0)),
        0,
    );
    let g = b.build();
    let r = run(&g, &[(50_000, In::T(go))], 600_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, second)]);
    // 素材位置 200,000 から、ループ終端 384,000 を回って 96,000 に到達するのは 480,000
    let r = run(&g, &[(200_000, In::T(go))], 600_000, 256);
    assert_eq!(r.state_changes(), vec![(480_000, second)]);
}

#[test]
fn vertical_remix_keeps_the_shared_playhead() {
    let mut b = Builder::new(120.0);
    let seg = b.segment("loop", 8, true);
    let base = b.layer("base", seg);
    let extra = b.layer("extra", seg);
    let calm = b.state("calm", seg, &[base], 0);
    let intense = b.state("intense", seg, &[base, extra], 0);
    let go = b.trigger("go");
    b.transition(
        "go",
        Some(calm),
        intense,
        Condition::Trigger(go),
        0.0,
        SyncPoint::NextBar,
        0,
    );
    let g = b.build();
    let r = run(&g, &[(1, In::T(go))], 200_000, 256);
    assert_eq!(r.state_changes(), vec![(96_000, intense)]);
    let at_bar: Vec<_> = r.events.iter().filter(|e| e.frame == 96_000).collect();
    assert!(
        at_bar
            .iter()
            .all(|e| !matches!(e.event, EngineEvent::SegmentStart { .. }))
    );
    assert!(at_bar.iter().any(|e| e.event
        == EngineEvent::LayerOn {
            layer: extra,
            content: 96_000,
            fade: 0
        }));
}

#[test]
fn immediate_ping_pong_is_stopped() {
    let mut b = Builder::new(120.0);
    let seg = b.segment("loop", 4, true);
    let base = b.layer("base", seg);
    let a = b.state("a", seg, &[base], 0);
    let c = b.state("c", seg, &[base], 0);
    let x = b.param("x", 0.0, 1.0, 0.0);
    let cond = Condition::AtLeast {
        parameter: x,
        value: 0.5,
    };
    b.transition("ac", Some(a), c, cond, 0.0, SyncPoint::Immediate, 0);
    b.transition("ca", Some(c), a, cond, 0.0, SyncPoint::Immediate, 0);
    let g = b.build();
    let r = run(&g, &[(10, In::P(x, 1.0))], 1_000, 256);
    assert!(r.log.iter().any(|e| matches!(
        e.kind,
        LogKind::TransitionCancelled {
            reason: CancelReason::LoopDetected,
            ..
        }
    )));
}

#[test]
fn stinger_rule_plays_on_next_beat() {
    let mut b = Builder::new(120.0);
    let seg = b.segment("loop", 4, true);
    let base = b.layer("base", seg);
    b.state("only", seg, &[base], 0);
    let hit = b.trigger("hit");
    let stinger = b.stinger("hit");
    b.g.stinger_rules.push(StingerRuleDef {
        trigger: hit,
        stinger,
        states: vec![],
        sync: SyncPoint::NextBeat,
    });
    let g = b.build();
    let r = run(&g, &[(1, In::T(hit))], 50_000, 256);
    assert!(r.events.contains(&TimedEvent {
        frame: 24_000,
        event: EngineEvent::Stinger { stinger }
    }));
}

#[test]
fn validate_rejects_layer_from_another_segment() {
    let mut b = Builder::new(120.0);
    let seg_a = b.segment("a", 4, true);
    let seg_b = b.segment("b", 4, true);
    let lb = b.layer("b", seg_b);
    b.state("first", seg_a, &[lb], 0);
    assert!(Engine::new(b.build(), 16).is_err());
}
