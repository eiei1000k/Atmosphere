//! コンパイル済みの音楽グラフ（不変データ）。
//!
//! 編集形式（`.improj`）は `music-project` が検証・変換してここへ渡す。
//! 再生中は `Arc<GraphDef>` を共有し、音声スレッドからは読み取りのみ行う。

use music_models::{
    FramePos, LayerId, MarkerId, MusicalGrid, ParameterId, SegmentId, SpatialPosition, StateId,
    StemId, StingerId, SyncPoint, TransitionId, TriggerId,
};

/// パラメーターの型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterKind {
    Float,
    Integer,
    Boolean,
}

#[derive(Clone, Debug)]
pub struct ParameterDef {
    pub name: String,
    pub kind: ParameterKind,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

impl ParameterDef {
    /// 範囲と型に合わせて値を正規化する。NaN は既定値に置き換える。
    pub fn normalize(&self, value: f64) -> f64 {
        let v = if value.is_nan() {
            self.default
        } else {
            value.clamp(self.min, self.max)
        };
        match self.kind {
            ParameterKind::Float => v,
            ParameterKind::Integer => v.round(),
            ParameterKind::Boolean => {
                if v >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TriggerDef {
    pub name: String,
}

/// 再生区間。ループ範囲は開始を含み終了を含まない（フレーム、区間先頭基準）。
#[derive(Clone, Debug)]
pub struct SegmentDef {
    pub name: String,
    pub length: FramePos,
    pub loop_range: Option<(FramePos, FramePos)>,
}

impl SegmentDef {
    /// 区間開始からの経過フレームを、素材上の再生位置へ変換する。
    /// ループしない区間の終端を過ぎた場合は `None`。
    pub fn content_position(&self, elapsed: FramePos) -> Option<FramePos> {
        match self.loop_range {
            Some((start, end)) if elapsed >= end => Some(start + (elapsed - end) % (end - start)),
            _ if elapsed < self.length => Some(elapsed),
            _ => None,
        }
    }

    /// 経過 `elapsed` から、素材位置 `target` に到達するまでのフレーム数。到達しない場合は `None`。
    pub fn frames_until_content(&self, elapsed: FramePos, target: FramePos) -> Option<FramePos> {
        let current = self.content_position(elapsed)?;
        match self.loop_range {
            None => (target >= current && target < self.length).then(|| target - current),
            Some((start, end)) => {
                if target >= current && target < end {
                    Some(target - current)
                } else if target >= start && target < end {
                    // ループ先頭へ戻ってから到達する
                    Some((end - current) + (target - start))
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct MarkerDef {
    pub name: String,
    pub segment: SegmentId,
    /// 区間先頭からのフレーム位置。
    pub offset: FramePos,
}

/// 区間に重ねるレイヤー。同じ区間のレイヤーは同じ再生位置を共有する。
#[derive(Clone, Debug)]
pub struct LayerDef {
    pub name: String,
    pub segment: SegmentId,
    pub stem: StemId,
    pub gain: f32,
    /// 空間上の位置。`None` は素材のステレオをそのまま鳴らす（配置しない）。
    pub position: Option<SpatialPosition>,
}

#[derive(Clone, Debug)]
pub struct StateDef {
    pub name: String,
    pub segment: SegmentId,
    /// この状態で常に鳴らすレイヤー。
    pub layers: Vec<LayerId>,
    /// この状態に入ってから、次の遷移を許可するまでの最低フレーム数。
    pub min_dwell: FramePos,
}

/// 遷移・レイヤーの条件。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// Trigger を受け取ったとき。
    Trigger(TriggerId),
    /// パラメーターが `value` 以上のとき。
    AtLeast { parameter: ParameterId, value: f64 },
    /// パラメーターが `value` 以下のとき。
    AtMost { parameter: ParameterId, value: f64 },
}

impl Condition {
    /// 値で判定する条件（パラメーター条件）か。
    pub const fn is_level(&self) -> bool {
        !matches!(self, Self::Trigger(_))
    }

    pub const fn parameter(&self) -> Option<ParameterId> {
        match self {
            Self::AtLeast { parameter, .. } | Self::AtMost { parameter, .. } => Some(*parameter),
            Self::Trigger(_) => None,
        }
    }

    /// 条件が成立しているか（Trigger 条件は常に `false`）。
    pub fn holds(&self, params: &[f64]) -> bool {
        match *self {
            Self::AtLeast { parameter, value } => params[parameter.index()] >= value,
            Self::AtMost { parameter, value } => params[parameter.index()] <= value,
            Self::Trigger(_) => false,
        }
    }

    /// ヒステリシス幅を超えて条件が外れたか。
    /// 例: `AtMost 48`・幅 2 なら、値が 50 を超えたときに解除する。
    pub fn released(&self, params: &[f64], hysteresis: f64) -> bool {
        match *self {
            Self::AtLeast { parameter, value } => params[parameter.index()] < value - hysteresis,
            Self::AtMost { parameter, value } => params[parameter.index()] > value + hysteresis,
            Self::Trigger(_) => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TransitionDef {
    pub name: String,
    /// 遷移元。`None` はすべての状態から。
    pub from: Option<StateId>,
    pub to: StateId,
    pub condition: Condition,
    pub hysteresis: f64,
    pub sync: SyncPoint,
    /// 大きいほど優先。同順位は先に予約された遷移を維持する。
    pub priority: i32,
    pub fade_out: u32,
    pub fade_in: u32,
    /// 遷移と同時に鳴らす Stinger。
    pub stinger: Option<StingerId>,
}

impl TransitionDef {
    pub fn applies_from(&self, state: StateId) -> bool {
        self.from.is_none_or(|from| from == state)
    }
}

/// パラメーターに応じてレイヤーを出し入れする規則。
#[derive(Clone, Debug)]
pub struct LayerRuleDef {
    pub layer: LayerId,
    /// 適用する状態。空ならレイヤーの区間を使うすべての状態。
    pub states: Vec<StateId>,
    pub condition: Condition,
    pub hysteresis: f64,
    pub sync: SyncPoint,
    pub fade_in: u32,
    pub fade_out: u32,
}

#[derive(Clone, Debug)]
pub struct StingerDef {
    pub name: String,
    pub stem: StemId,
    pub gain: f32,
    /// 空間上の位置。`None` は配置しない。
    pub position: Option<SpatialPosition>,
}

#[derive(Clone, Debug)]
pub struct StingerRuleDef {
    pub trigger: TriggerId,
    pub stinger: StingerId,
    /// 適用する状態。空ならすべて。
    pub states: Vec<StateId>,
    pub sync: SyncPoint,
}

/// コンパイル済みの音楽グラフ。
#[derive(Clone, Debug)]
pub struct GraphDef {
    pub name: String,
    pub grid: MusicalGrid,
    pub stems: Vec<String>,
    pub parameters: Vec<ParameterDef>,
    pub triggers: Vec<TriggerDef>,
    pub segments: Vec<SegmentDef>,
    pub markers: Vec<MarkerDef>,
    pub layers: Vec<LayerDef>,
    pub states: Vec<StateDef>,
    pub transitions: Vec<TransitionDef>,
    pub layer_rules: Vec<LayerRuleDef>,
    pub stingers: Vec<StingerDef>,
    pub stinger_rules: Vec<StingerRuleDef>,
    pub initial_state: StateId,
}

/// グラフの整合性エラー（参照切れなど）。通常は `music-project` の検証で先に検出される。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphError(pub String);

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "音楽グラフが不正です: {}", self.0)
    }
}

impl std::error::Error for GraphError {}

impl GraphDef {
    pub fn sample_rate(&self) -> u32 {
        self.grid.sample_rate()
    }

    pub fn find_state(&self, name: &str) -> Option<StateId> {
        self.states
            .iter()
            .position(|s| s.name == name)
            .map(StateId::from_index)
    }

    pub fn find_parameter(&self, name: &str) -> Option<ParameterId> {
        self.parameters
            .iter()
            .position(|p| p.name == name)
            .map(ParameterId::from_index)
    }

    pub fn find_trigger(&self, name: &str) -> Option<TriggerId> {
        self.triggers
            .iter()
            .position(|t| t.name == name)
            .map(TriggerId::from_index)
    }

    pub fn find_layer(&self, name: &str) -> Option<LayerId> {
        self.layers
            .iter()
            .position(|l| l.name == name)
            .map(LayerId::from_index)
    }

    pub fn find_stinger(&self, name: &str) -> Option<StingerId> {
        self.stingers
            .iter()
            .position(|s| s.name == name)
            .map(StingerId::from_index)
    }

    pub fn find_transition(&self, name: &str) -> Option<TransitionId> {
        self.transitions
            .iter()
            .position(|t| t.name == name)
            .map(TransitionId::from_index)
    }

    pub fn find_marker(&self, name: &str) -> Option<MarkerId> {
        self.markers
            .iter()
            .position(|m| m.name == name)
            .map(MarkerId::from_index)
    }

    /// レイヤー規則が状態に適用されるか。
    pub fn rule_applies(&self, rule: &LayerRuleDef, state: StateId) -> bool {
        let same_segment =
            self.layers[rule.layer.index()].segment == self.states[state.index()].segment;
        same_segment && (rule.states.is_empty() || rule.states.contains(&state))
    }

    /// 参照の範囲と基本的な値の妥当性を確認する。
    pub fn validate(&self) -> Result<(), GraphError> {
        let err = |msg: String| Err(GraphError(msg));
        let check = |kind: &str, index: usize, len: usize| -> Result<(), GraphError> {
            if index < len {
                Ok(())
            } else {
                Err(GraphError(format!("{kind} #{index} が存在しません")))
            }
        };
        if self.states.is_empty() {
            return err("状態が 1 つもありません".into());
        }
        check("初期状態", self.initial_state.index(), self.states.len())?;
        for (i, s) in self.segments.iter().enumerate() {
            if s.length == 0 {
                return err(format!("区間 {} の長さが 0 です", s.name));
            }
            if let Some((a, b)) = s.loop_range
                && (a >= b || b > s.length)
            {
                return err(format!("区間 #{i} のループ範囲が不正です"));
            }
        }
        for m in &self.markers {
            check("区間", m.segment.index(), self.segments.len())?;
        }
        for l in &self.layers {
            check("区間", l.segment.index(), self.segments.len())?;
            check("素材", l.stem.index(), self.stems.len())?;
        }
        for s in &self.states {
            check("区間", s.segment.index(), self.segments.len())?;
            for l in &s.layers {
                check("レイヤー", l.index(), self.layers.len())?;
                if self.layers[l.index()].segment != s.segment {
                    return err(format!("状態 {} に別区間のレイヤーがあります", s.name));
                }
            }
        }
        let check_condition = |c: &Condition| -> Result<(), GraphError> {
            match c {
                Condition::Trigger(t) => check("Trigger", t.index(), self.triggers.len()),
                Condition::AtLeast { parameter, .. } | Condition::AtMost { parameter, .. } => {
                    check("パラメーター", parameter.index(), self.parameters.len())
                }
            }
        };
        let check_sync = |s: &SyncPoint| -> Result<(), GraphError> {
            match s {
                SyncPoint::Marker(m) => check("Marker", m.index(), self.markers.len()),
                _ => Ok(()),
            }
        };
        for t in &self.transitions {
            if let Some(from) = t.from {
                check("状態", from.index(), self.states.len())?;
            }
            check("状態", t.to.index(), self.states.len())?;
            check_condition(&t.condition)?;
            check_sync(&t.sync)?;
            if let Some(s) = t.stinger {
                check("Stinger", s.index(), self.stingers.len())?;
            }
        }
        for r in &self.layer_rules {
            check("レイヤー", r.layer.index(), self.layers.len())?;
            if !r.condition.is_level() {
                return err("レイヤー規則には Trigger 条件を使えません".into());
            }
            check_condition(&r.condition)?;
            check_sync(&r.sync)?;
            for s in &r.states {
                check("状態", s.index(), self.states.len())?;
            }
        }
        for s in &self.stingers {
            check("素材", s.stem.index(), self.stems.len())?;
        }
        for r in &self.stinger_rules {
            check("Trigger", r.trigger.index(), self.triggers.len())?;
            check("Stinger", r.stinger.index(), self.stingers.len())?;
            check_sync(&r.sync)?;
            for s in &r.states {
                check("状態", s.index(), self.states.len())?;
            }
        }
        for p in &self.parameters {
            if !(p.min <= p.default && p.default <= p.max) {
                return err(format!("パラメーター {} の既定値が範囲外です", p.name));
            }
        }
        Ok(())
    }
}
