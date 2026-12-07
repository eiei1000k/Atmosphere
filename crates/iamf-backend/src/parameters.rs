//! Parameter Block OBU とミックスゲインの時間変化。
//!
//! 同じ `parameter_id` のパラメーターブロックは時間的に連続しており、
//! 最初のブロックはストリームの先頭（トリミング前の 0 サンプル目）から始まる。
//! ブロックで覆われていない区間は定義の既定値を使う。

use std::collections::HashMap;

use crate::IamfError;
use crate::bits::BitReader;
use crate::descriptors::{ParamDefinition, Schedule, q7_8};

/// パラメーターの種類。
#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    MixGain,
    Demixing,
    ReconGain,
}

/// ミックスゲインの 1 サブブロック（時間は `parameter_rate` 単位）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainSegment {
    pub start: u64,
    pub duration: u32,
    pub curve: GainCurve,
}

/// dB の時間変化。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GainCurve {
    Step {
        start_db: f32,
    },
    Linear {
        start_db: f32,
        end_db: f32,
    },
    /// 2 次ベジェ。`control_time` は 0〜1。
    Bezier {
        start_db: f32,
        end_db: f32,
        control_db: f32,
        control_time: f32,
    },
}

impl GainCurve {
    /// サブブロック内の位置 `n`（0..d）での dB。
    pub fn at(&self, n: u32, d: u32) -> f32 {
        match *self {
            Self::Step { start_db } => start_db,
            Self::Linear { start_db, end_db } => {
                let a = if d == 0 { 0.0 } else { n as f32 / d as f32 };
                (1.0 - a) * start_db + a * end_db
            }
            Self::Bezier {
                start_db,
                end_db,
                control_db,
                control_time,
            } => {
                // 仕様 7.4: 時間軸もベジェで表し、n に対応する α を解いてから値を求める
                let a = if d == 0 { 0.0 } else { n as f64 / d as f64 };
                let c = f64::from(control_time);
                // x(α) = 2α(1-α)c + α² = a を α について解く
                let qa = 1.0 - 2.0 * c;
                let alpha = if qa.abs() < 1e-9 {
                    a
                } else {
                    (-2.0 * c + (4.0 * c * c + 4.0 * qa * a).max(0.0).sqrt()) / (2.0 * qa)
                };
                let alpha = alpha.clamp(0.0, 1.0) as f32;
                (1.0 - alpha) * (1.0 - alpha) * start_db
                    + 2.0 * (1.0 - alpha) * alpha * control_db
                    + alpha * alpha * end_db
            }
        }
    }
}

/// 1 つの `parameter_id` のミックスゲインの時間変化。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GainTimeline {
    pub parameter_rate: u32,
    pub segments: Vec<GainSegment>,
    next_start: u64,
}

impl GainTimeline {
    pub fn new(parameter_rate: u32) -> Self {
        Self {
            parameter_rate,
            segments: Vec::new(),
            next_start: 0,
        }
    }

    /// サンプル位置 `sample`（`sample_rate` 基準、トリミング前）での dB。
    /// ブロックで覆われていなければ `default_db`（同じ ID でも用途ごとに既定値が異なる）。
    pub fn db_at(&self, sample: u64, sample_rate: u32, default_db: f32) -> f32 {
        let t = sample * u64::from(self.parameter_rate) / u64::from(sample_rate.max(1));
        // 区間は時刻順に並ぶので二分探索する
        let index = self.segments.partition_point(|s| s.start <= t);
        if index == 0 {
            return default_db;
        }
        let segment = &self.segments[index - 1];
        let n = t - segment.start;
        if n >= u64::from(segment.duration) {
            return default_db;
        }
        segment.curve.at(n as u32, segment.duration)
    }

    fn push_block(&mut self, durations: &[u32], curves: Vec<GainCurve>) {
        for (duration, curve) in durations.iter().zip(curves) {
            self.segments.push(GainSegment {
                start: self.next_start,
                duration: *duration,
                curve,
            });
            self.next_start += u64::from(*duration);
        }
    }
}

/// 既知のパラメーター定義（`parameter_id` → 定義と種類）。
#[derive(Clone, Debug, Default)]
pub struct ParamRegistry {
    pub definitions: HashMap<u32, (ParamDefinition, ParamKind)>,
}

impl ParamRegistry {
    pub fn insert(&mut self, def: &ParamDefinition, kind: ParamKind) {
        self.definitions
            .entry(def.parameter_id)
            .or_insert_with(|| (def.clone(), kind));
    }
}

/// Parameter Block を読み、ミックスゲインなら `timelines` へ追加する。
/// 戻り値は対象の `parameter_id`。対応しない種類は内容を読み飛ばす。
pub fn apply_parameter_block(
    payload: &[u8],
    registry: &ParamRegistry,
    timelines: &mut HashMap<u32, GainTimeline>,
) -> Result<u32, IamfError> {
    let mut r = BitReader::new(payload, "Parameter Block");
    let parameter_id = r.read_leb128()?;
    let Some((definition, kind)) = registry.definitions.get(&parameter_id) else {
        // 定義のないブロックは仕様上無視する
        return Ok(parameter_id);
    };
    if *kind != ParamKind::MixGain {
        return Ok(parameter_id);
    }

    let (durations, read_durations_inline) = match &definition.schedule {
        Some(schedule) => (schedule.durations(), false),
        None => {
            let duration = r.read_leb128()?;
            let constant = r.read_leb128()?;
            if constant == 0 {
                let num = r.read_leb128()?;
                if num == 0 || num > duration {
                    return Err(IamfError::Invalid("num_subblocks が不正です".into()));
                }
                (vec![0; num as usize], true)
            } else {
                let schedule = Schedule {
                    duration,
                    constant_subblock_duration: constant,
                    subblock_durations: vec![],
                };
                (schedule.durations(), false)
            }
        }
    };

    let mut actual = durations.clone();
    let mut curves = Vec::with_capacity(durations.len());
    for slot in &mut actual {
        if read_durations_inline {
            *slot = r.read_leb128()?;
        }
        let animation = r.read_leb128()?;
        let curve = match animation {
            0 => GainCurve::Step {
                start_db: q7_8(r.read_i16()?),
            },
            1 => GainCurve::Linear {
                start_db: q7_8(r.read_i16()?),
                end_db: q7_8(r.read_i16()?),
            },
            2 => GainCurve::Bezier {
                start_db: q7_8(r.read_i16()?),
                end_db: q7_8(r.read_i16()?),
                control_db: q7_8(r.read_i16()?),
                control_time: f32::from(r.read_u8()?) / 256.0,
            },
            other => {
                return Err(IamfError::Unsupported(format!(
                    "ミックスゲインのアニメーション種別 {other}（InterLinear / InterBezier）"
                )));
            }
        };
        curves.push(curve);
    }
    timelines
        .entry(parameter_id)
        .or_insert_with(|| GainTimeline::new(definition.parameter_rate))
        .push_block(&actual, curves);
    Ok(parameter_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_and_bezier_curves() {
        let linear = GainCurve::Linear {
            start_db: 0.0,
            end_db: -12.0,
        };
        assert_eq!(linear.at(0, 4), 0.0);
        assert_eq!(linear.at(2, 4), -6.0);
        // 制御点が中央（0.5）のベジェは直線と同じ時間進行になる
        let bezier = GainCurve::Bezier {
            start_db: 0.0,
            end_db: -12.0,
            control_db: -6.0,
            control_time: 0.5,
        };
        assert!((bezier.at(1, 4) - linear.at(1, 4)).abs() < 1e-4);
    }

    #[test]
    fn timeline_uses_default_outside_blocks() {
        let mut t = GainTimeline::new(48_000);
        t.push_block(&[100], vec![GainCurve::Step { start_db: -6.0 }]);
        assert_eq!(t.db_at(0, 48_000, -3.0), -6.0);
        assert_eq!(t.db_at(99, 48_000, -3.0), -6.0);
        assert_eq!(t.db_at(100, 48_000, -3.0), -3.0);
        // パラメーターのレートがサンプルレートと異なる場合は時間を換算する
        let mut t = GainTimeline::new(1_000);
        t.push_block(&[10], vec![GainCurve::Step { start_db: -6.0 }]);
        assert_eq!(t.db_at(479, 48_000, 0.0), -6.0);
        assert_eq!(t.db_at(480, 48_000, 0.0), 0.0);
    }
}
