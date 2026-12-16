//! 編集形式を検証し、再生用の [`GraphDef`] へ変換する。
//!
//! 最初のエラーで止めず、見つかった問題をすべて [`Diagnostic`] として返す。
//! パスは `transitions[2].when.parameter` のように JSON 上の位置を示す。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use music_core::{
    Condition, GraphDef, LayerDef, LayerRuleDef, MarkerDef, ParameterDef, ParameterKind,
    SegmentDef, StateDef, StingerDef, StingerRuleDef, TransitionDef, TriggerDef,
};
use music_models::{
    FramePos, LayerId, MarkerId, MusicalGrid, ParameterId, SegmentId, SpatialPosition, StateId,
    StemId, StingerId, SyncPoint, Tempo, TimeSignature, TriggerId, db_to_gain,
};

use crate::format::{
    ConditionSpec, PROJECT_FORMAT, PROJECT_VERSION, ParameterType, PositionSpec, ProjectFile,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// JSON 上の位置（例: `transitions[2].to`）。
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = match self.severity {
            Severity::Error => "エラー",
            Severity::Warning => "警告",
        };
        write!(f, "{label} {}: {}", self.path, self.message)
    }
}

/// 検証・変換済みのプロジェクト。
#[derive(Clone, Debug)]
pub struct CompiledProject {
    pub graph: GraphDef,
    /// [`StemId`] 順の素材ファイルの絶対パス。
    pub stem_paths: Vec<PathBuf>,
    /// 警告（エラーがある場合はコンパイルに失敗する）。
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Default)]
struct Ctx {
    diagnostics: Vec<Diagnostic>,
}

impl Ctx {
    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            severity: Severity::Error,
            path: path.into(),
            message: message.into(),
        });
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            path: path.into(),
            message: message.into(),
        });
    }

    fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// ID の書式と重複を確認し、ID → 添字の表を作る。
fn index_ids<'a>(
    ctx: &mut Ctx,
    section: &str,
    ids: impl Iterator<Item = &'a str>,
) -> HashMap<&'a str, usize> {
    let mut map = HashMap::new();
    for (i, id) in ids.enumerate() {
        let path = format!("{section}[{i}].id");
        if !valid_id(id) {
            ctx.error(
                &path,
                format!("ID '{id}' に使えない文字があります（英数字と _ - . のみ）"),
            );
        }
        if map.insert(id, i).is_some() {
            ctx.error(&path, format!("ID '{id}' が重複しています"));
        }
    }
    map
}

fn lookup(
    ctx: &mut Ctx,
    map: &HashMap<&str, usize>,
    kind: &str,
    path: String,
    id: &str,
) -> Option<usize> {
    let found = map.get(id).copied();
    if found.is_none() {
        ctx.error(path, format!("{kind} '{id}' が見つかりません"));
    }
    found
}

fn parse_sync(
    ctx: &mut Ctx,
    path: String,
    text: &str,
    markers: &HashMap<&str, usize>,
) -> Option<SyncPoint> {
    let sync = match text {
        "immediate" => Some(SyncPoint::Immediate),
        "nextBeat" => Some(SyncPoint::NextBeat),
        "nextBar" => Some(SyncPoint::NextBar),
        _ => {
            if let Some(bars) = text.strip_prefix("nextPhrase:") {
                match bars.parse::<u32>() {
                    Ok(bars) if bars >= 1 => Some(SyncPoint::NextPhrase { bars }),
                    _ => None,
                }
            } else if let Some(marker) = text.strip_prefix("marker:") {
                return lookup(ctx, markers, "Marker", path, marker)
                    .map(|i| SyncPoint::Marker(MarkerId::from_index(i)));
            } else {
                None
            }
        }
    };
    if sync.is_none() {
        ctx.error(
            path,
            format!(
                "同期点 '{text}' は不正です（immediate / nextBeat / nextBar / nextPhrase:<小節数> / marker:<id>）"
            ),
        );
    }
    sync
}

struct Tables<'a> {
    triggers: HashMap<&'a str, usize>,
    parameters: HashMap<&'a str, usize>,
}

fn parse_condition(
    ctx: &mut Ctx,
    path: &str,
    spec: &ConditionSpec,
    tables: &Tables<'_>,
    allow_trigger: bool,
) -> Option<Condition> {
    match (
        spec.trigger.as_deref(),
        spec.parameter.as_deref(),
        spec.at_least,
        spec.at_most,
    ) {
        (Some(trigger), None, None, None) => {
            if !allow_trigger {
                ctx.error(
                    format!("{path}.trigger"),
                    "ここではパラメーター条件のみ使えます",
                );
                return None;
            }
            lookup(
                ctx,
                &tables.triggers,
                "Trigger",
                format!("{path}.trigger"),
                trigger,
            )
            .map(|i| Condition::Trigger(TriggerId::from_index(i)))
        }
        (None, Some(parameter), Some(value), None) => lookup(
            ctx,
            &tables.parameters,
            "パラメーター",
            format!("{path}.parameter"),
            parameter,
        )
        .map(|i| Condition::AtLeast {
            parameter: ParameterId::from_index(i),
            value,
        }),
        (None, Some(parameter), None, Some(value)) => lookup(
            ctx,
            &tables.parameters,
            "パラメーター",
            format!("{path}.parameter"),
            parameter,
        )
        .map(|i| Condition::AtMost {
            parameter: ParameterId::from_index(i),
            value,
        }),
        _ => {
            ctx.error(
                path,
                "条件は {\"trigger\": …} か {\"parameter\": …, \"atLeast\" または \"atMost\": …} のどちらか 1 つで書いてください",
            );
            None
        }
    }
}

fn non_negative(ctx: &mut Ctx, path: String, value: f64) -> f64 {
    if !value.is_finite() || value < 0.0 {
        ctx.error(path, "0 以上の値が必要です");
        0.0
    } else {
        value
    }
}

/// 空間上の位置を検証する。範囲外の値はエラーにし、位置なしとして扱う。
fn position(ctx: &mut Ctx, path: String, spec: Option<&PositionSpec>) -> Option<SpatialPosition> {
    let spec = spec?;
    let (az_min, az_max) = SpatialPosition::AZIMUTH_RANGE;
    let (el_min, el_max) = SpatialPosition::ELEVATION_RANGE;
    let mut ok = true;
    if !spec.azimuth.is_finite() || !(f64::from(az_min)..=f64::from(az_max)).contains(&spec.azimuth)
    {
        ctx.error(
            format!("{path}.azimuth"),
            "方位角は -180〜180 度で指定してください",
        );
        ok = false;
    }
    if !spec.elevation.is_finite()
        || !(f64::from(el_min)..=f64::from(el_max)).contains(&spec.elevation)
    {
        ctx.error(
            format!("{path}.elevation"),
            "仰角は -90〜90 度で指定してください",
        );
        ok = false;
    }
    if !spec.distance.is_finite()
        || spec.distance <= 0.0
        || spec.distance > f64::from(SpatialPosition::MAX_DISTANCE)
    {
        ctx.error(
            format!("{path}.distance"),
            format!(
                "距離は 0 より大きく {} m 以下で指定してください",
                SpatialPosition::MAX_DISTANCE
            ),
        );
        ok = false;
    }
    ok.then_some(SpatialPosition {
        azimuth: spec.azimuth as f32,
        elevation: spec.elevation as f32,
        distance: spec.distance as f32,
    })
}

/// 小節数（小数可）をフレーム数へ。整数小節は誤差なく求める。
fn bars_to_frames(grid: &MusicalGrid, bars: f64) -> FramePos {
    if bars.fract() == 0.0 {
        grid.bar_offset(bars as u64)
    } else {
        (bars * grid.frames_per_bar()).round() as FramePos
    }
}

/// `file` を検証し、`base_dir`（プロジェクトファイルのあるディレクトリ）を基準に素材パスを解決する。
pub fn compile(file: &ProjectFile, base_dir: &Path) -> Result<CompiledProject, Vec<Diagnostic>> {
    let mut ctx = Ctx::default();

    if file.format != PROJECT_FORMAT {
        ctx.error(
            "format",
            format!("'{PROJECT_FORMAT}' ではありません（'{}'）", file.format),
        );
    }
    if file.version > PROJECT_VERSION {
        ctx.error(
            "version",
            format!(
                "版 {} はこのツール（対応版 {PROJECT_VERSION}）より新しいため開けません",
                file.version
            ),
        );
    } else if file.version == 0 {
        ctx.error("version", "版は 1 以上です");
    }
    if file.sample_rate == 0 {
        ctx.error("sampleRate", "サンプルレートが 0 です");
    } else if file.sample_rate != music_models::REFERENCE_SAMPLE_RATE {
        ctx.warn(
            "sampleRate",
            format!("{} Hz は未検証です（48000 Hz を推奨）", file.sample_rate),
        );
    }
    let tempo = Tempo::from_bpm(file.tempo.bpm);
    if tempo.is_none() {
        ctx.error(
            "tempo.bpm",
            format!(
                "BPM は {}〜{} で指定してください",
                Tempo::MIN_BPM,
                Tempo::MAX_BPM
            ),
        );
    }
    let [numerator, denominator] = file.tempo.time_signature;
    let signature = TimeSignature::new(numerator, denominator);
    if signature.is_none() {
        ctx.error(
            "tempo.timeSignature",
            "拍子は分子 1〜32、分母 1/2/4/8/16/32 で指定してください",
        );
    }
    let (Some(tempo), Some(signature)) = (tempo, signature) else {
        return Err(ctx.diagnostics);
    };
    let grid = MusicalGrid::new(file.sample_rate.max(1), tempo, signature);

    let stems = index_ids(&mut ctx, "stems", file.stems.iter().map(|s| s.id.as_str()));
    let parameters = index_ids(
        &mut ctx,
        "parameters",
        file.parameters.iter().map(|p| p.id.as_str()),
    );
    let triggers = index_ids(
        &mut ctx,
        "triggers",
        file.triggers.iter().map(|t| t.id.as_str()),
    );
    let segments = index_ids(
        &mut ctx,
        "segments",
        file.segments.iter().map(|s| s.id.as_str()),
    );
    let layers = index_ids(
        &mut ctx,
        "layers",
        file.layers.iter().map(|l| l.id.as_str()),
    );
    let states = index_ids(
        &mut ctx,
        "states",
        file.states.iter().map(|s| s.id.as_str()),
    );
    let stingers = index_ids(
        &mut ctx,
        "stingers",
        file.stingers.iter().map(|s| s.id.as_str()),
    );
    let tables = Tables {
        triggers,
        parameters,
    };

    // 素材
    let mut stem_paths = Vec::with_capacity(file.stems.len());
    for (i, stem) in file.stems.iter().enumerate() {
        let path = format!("stems[{i}].path");
        let relative = Path::new(&stem.path);
        if relative.is_absolute() {
            ctx.warn(
                &path,
                "絶対パスは別の環境で開けません。プロジェクトからの相対パスを推奨します",
            );
        }
        let extension = relative
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(extension.as_deref(), Some("wav" | "wave" | "flac")) {
            ctx.warn(&path, "現在の対応形式は WAV / FLAC です");
        }
        let resolved = base_dir.join(relative);
        if !resolved.is_file() {
            ctx.warn(
                &path,
                format!("素材 '{}' がありません（仮音源で試聴できます）", stem.path),
            );
        }
        stem_paths.push(resolved);
    }

    // パラメーター・Trigger
    let mut parameter_defs = Vec::with_capacity(file.parameters.len());
    for (i, p) in file.parameters.iter().enumerate() {
        let (kind, min, max) = match p.kind {
            ParameterType::Boolean => (ParameterKind::Boolean, 0.0, 1.0),
            ParameterType::Float => (
                ParameterKind::Float,
                p.min.unwrap_or(0.0),
                p.max.unwrap_or(1.0),
            ),
            ParameterType::Integer => (
                ParameterKind::Integer,
                p.min.unwrap_or(0.0),
                p.max.unwrap_or(100.0),
            ),
        };
        let default = p.default.unwrap_or(min);
        if !(min.is_finite() && max.is_finite() && min < max) {
            ctx.error(
                format!("parameters[{i}]"),
                "min < max となるように指定してください",
            );
        } else if !(min..=max).contains(&default) {
            ctx.error(format!("parameters[{i}].default"), "既定値が範囲外です");
        }
        parameter_defs.push(ParameterDef {
            name: p.id.clone(),
            kind,
            min,
            max,
            default,
        });
    }
    let trigger_defs: Vec<_> = file
        .triggers
        .iter()
        .map(|t| TriggerDef { name: t.id.clone() })
        .collect();

    // 区間・Marker
    let mut segment_defs = Vec::with_capacity(file.segments.len());
    let mut marker_defs = Vec::new();
    for (i, s) in file.segments.iter().enumerate() {
        if s.length_bars == 0 {
            ctx.error(format!("segments[{i}].lengthBars"), "1 小節以上が必要です");
        }
        let length = grid.bar_offset(u64::from(s.length_bars.max(1)));
        let loop_range = match s.loop_bars {
            Some([first, last]) if first >= 1 && first <= last && last <= s.length_bars => Some((
                grid.bar_offset(u64::from(first - 1)),
                grid.bar_offset(u64::from(last)),
            )),
            Some(_) => {
                ctx.error(
                    format!("segments[{i}].loopBars"),
                    format!(
                        "ループ範囲は [開始小節, 終了小節]（1〜{}、両端を含む）で指定してください",
                        s.length_bars
                    ),
                );
                None
            }
            None => None,
        };
        for (j, m) in s.markers.iter().enumerate() {
            let path = format!("segments[{i}].markers[{j}]");
            let beats_per_bar = f64::from(signature.numerator());
            let in_range = m.bar >= 1
                && m.bar <= s.length_bars
                && m.beat >= 1.0
                && m.beat < beats_per_bar + 1.0;
            match grid
                .offset_of_bar_beat(u64::from(m.bar), m.beat)
                .filter(|_| in_range)
            {
                Some(offset) => marker_defs.push(MarkerDef {
                    name: m.id.clone(),
                    segment: SegmentId::from_index(i),
                    offset,
                }),
                None => ctx.error(path, "Marker の位置が区間の範囲外です"),
            }
        }
        segment_defs.push(SegmentDef {
            name: s.id.clone(),
            length,
            loop_range,
        });
    }
    let markers = index_ids(
        &mut ctx,
        "markers",
        marker_defs.iter().map(|m| m.name.as_str()),
    );

    // レイヤー
    let mut layer_defs = Vec::with_capacity(file.layers.len());
    let mut used_stems = vec![false; file.stems.len()];
    for (i, l) in file.layers.iter().enumerate() {
        let segment = lookup(
            &mut ctx,
            &segments,
            "区間",
            format!("layers[{i}].segment"),
            &l.segment,
        );
        let stem = lookup(
            &mut ctx,
            &stems,
            "素材",
            format!("layers[{i}].stem"),
            &l.stem,
        );
        if let Some(stem) = stem {
            used_stems[stem] = true;
        }
        layer_defs.push(LayerDef {
            name: l.id.clone(),
            segment: SegmentId::from_index(segment.unwrap_or(0)),
            stem: StemId::from_index(stem.unwrap_or(0)),
            gain: db_to_gain(l.gain_db),
            position: position(
                &mut ctx,
                format!("layers[{i}].position"),
                l.position.as_ref(),
            ),
        });
    }

    // 状態
    let mut state_defs = Vec::with_capacity(file.states.len());
    for (i, s) in file.states.iter().enumerate() {
        let segment = lookup(
            &mut ctx,
            &segments,
            "区間",
            format!("states[{i}].segment"),
            &s.segment,
        );
        let mut state_layers = Vec::with_capacity(s.layers.len());
        for (j, id) in s.layers.iter().enumerate() {
            let path = format!("states[{i}].layers[{j}]");
            if let Some(l) = lookup(&mut ctx, &layers, "レイヤー", path.clone(), id) {
                if segment.is_some_and(|seg| layer_defs[l].segment.index() != seg) {
                    ctx.error(
                        path,
                        format!(
                            "レイヤー '{id}' は状態の区間 '{}' に属していません",
                            s.segment
                        ),
                    );
                }
                state_layers.push(LayerId::from_index(l));
            }
        }
        let dwell = non_negative(
            &mut ctx,
            format!("states[{i}].minDwellBars"),
            s.min_dwell_bars,
        );
        state_defs.push(StateDef {
            name: s.id.clone(),
            segment: SegmentId::from_index(segment.unwrap_or(0)),
            layers: state_layers,
            min_dwell: bars_to_frames(&grid, dwell),
        });
    }
    if file.states.is_empty() {
        ctx.error("states", "状態が 1 つ以上必要です");
    }
    let initial_state = lookup(
        &mut ctx,
        &states,
        "状態",
        "initialState".into(),
        &file.initial_state,
    )
    .unwrap_or(0);

    // Stinger
    let mut stinger_defs = Vec::with_capacity(file.stingers.len());
    for (i, s) in file.stingers.iter().enumerate() {
        let stem = lookup(
            &mut ctx,
            &stems,
            "素材",
            format!("stingers[{i}].stem"),
            &s.stem,
        );
        if let Some(stem) = stem {
            used_stems[stem] = true;
        }
        stinger_defs.push(StingerDef {
            name: s.id.clone(),
            stem: StemId::from_index(stem.unwrap_or(0)),
            gain: db_to_gain(s.gain_db),
            position: position(
                &mut ctx,
                format!("stingers[{i}].position"),
                s.position.as_ref(),
            ),
        });
    }

    // 遷移
    let mut transition_defs = Vec::with_capacity(file.transitions.len());
    let mut reachable = vec![false; file.states.len()];
    if let Some(initial) = reachable.get_mut(initial_state) {
        *initial = true;
    }
    for (i, t) in file.transitions.iter().enumerate() {
        let base = format!("transitions[{i}]");
        let from = match t.from.as_deref() {
            None | Some("*") => None,
            Some(id) => lookup(&mut ctx, &states, "状態", format!("{base}.from"), id),
        };
        let to = lookup(&mut ctx, &states, "状態", format!("{base}.to"), &t.to);
        if let Some(to) = to {
            reachable[to] = true;
            if from == Some(to) {
                ctx.error(&base, "遷移元と遷移先が同じです");
            }
        }
        let condition = parse_condition(&mut ctx, &format!("{base}.when"), &t.when, &tables, true);
        if matches!(condition, Some(Condition::Trigger(_))) && t.hysteresis != 0.0 {
            ctx.warn(
                format!("{base}.hysteresis"),
                "Trigger 条件ではヒステリシスを使いません",
            );
        }
        let sync = parse_sync(&mut ctx, format!("{base}.sync"), &t.sync, &markers);
        let stinger = t.stinger.as_deref().and_then(|id| {
            lookup(
                &mut ctx,
                &stingers,
                "Stinger",
                format!("{base}.stinger"),
                id,
            )
        });
        let hysteresis = non_negative(&mut ctx, format!("{base}.hysteresis"), t.hysteresis);
        let fade_out = non_negative(&mut ctx, format!("{base}.fadeOutMs"), t.fade_out_ms);
        let fade_in = non_negative(&mut ctx, format!("{base}.fadeInMs"), t.fade_in_ms);
        let name = t.id.clone().unwrap_or_else(|| {
            format!(
                "{}-to-{}",
                t.from.as_deref().unwrap_or("any").replace('*', "any"),
                t.to
            )
        });
        transition_defs.push(TransitionDef {
            name,
            from: from.map(StateId::from_index),
            to: StateId::from_index(to.unwrap_or(0)),
            condition: condition.unwrap_or(Condition::Trigger(TriggerId(0))),
            hysteresis,
            sync: sync.unwrap_or(SyncPoint::NextBar),
            priority: t.priority,
            fade_out: grid.millis_to_frames(fade_out),
            fade_in: grid.millis_to_frames(fade_in),
            stinger: stinger.map(StingerId::from_index),
        });
    }
    index_ids(
        &mut ctx,
        "transitions",
        transition_defs.iter().map(|t| t.name.as_str()),
    );

    // レイヤー規則
    let mut layer_rule_defs = Vec::with_capacity(file.layer_rules.len());
    for (i, r) in file.layer_rules.iter().enumerate() {
        let base = format!("layerRules[{i}]");
        let layer = lookup(
            &mut ctx,
            &layers,
            "レイヤー",
            format!("{base}.layer"),
            &r.layer,
        );
        let mut rule_states = Vec::with_capacity(r.states.len());
        for (j, id) in r.states.iter().enumerate() {
            let path = format!("{base}.states[{j}]");
            if let Some(s) = lookup(&mut ctx, &states, "状態", path.clone(), id) {
                if let Some(l) = layer
                    && state_defs[s].segment != layer_defs[l].segment
                {
                    ctx.error(
                        path,
                        format!(
                            "状態 '{id}' はレイヤー '{}' の区間を使っていません",
                            r.layer
                        ),
                    );
                }
                rule_states.push(StateId::from_index(s));
            }
        }
        let condition = parse_condition(&mut ctx, &format!("{base}.when"), &r.when, &tables, false);
        let sync = parse_sync(&mut ctx, format!("{base}.sync"), &r.sync, &markers);
        let hysteresis = non_negative(&mut ctx, format!("{base}.hysteresis"), r.hysteresis);
        let fade_in = non_negative(&mut ctx, format!("{base}.fadeInMs"), r.fade_in_ms);
        let fade_out = non_negative(&mut ctx, format!("{base}.fadeOutMs"), r.fade_out_ms);
        layer_rule_defs.push(LayerRuleDef {
            layer: LayerId::from_index(layer.unwrap_or(0)),
            states: rule_states,
            condition: condition.unwrap_or(Condition::AtLeast {
                parameter: ParameterId(0),
                value: 0.0,
            }),
            hysteresis,
            sync: sync.unwrap_or(SyncPoint::NextBar),
            fade_in: grid.millis_to_frames(fade_in),
            fade_out: grid.millis_to_frames(fade_out),
        });
    }

    // Stinger 規則
    let mut stinger_rule_defs = Vec::with_capacity(file.stinger_rules.len());
    for (i, r) in file.stinger_rules.iter().enumerate() {
        let base = format!("stingerRules[{i}]");
        let trigger = lookup(
            &mut ctx,
            &tables.triggers,
            "Trigger",
            format!("{base}.trigger"),
            &r.trigger,
        );
        let stinger = lookup(
            &mut ctx,
            &stingers,
            "Stinger",
            format!("{base}.stinger"),
            &r.stinger,
        );
        let mut rule_states = Vec::new();
        for (j, id) in r.states.iter().enumerate() {
            if let Some(s) = lookup(&mut ctx, &states, "状態", format!("{base}.states[{j}]"), id)
            {
                rule_states.push(StateId::from_index(s));
            }
        }
        let sync = parse_sync(&mut ctx, format!("{base}.sync"), &r.sync, &markers);
        stinger_rule_defs.push(StingerRuleDef {
            trigger: TriggerId::from_index(trigger.unwrap_or(0)),
            stinger: StingerId::from_index(stinger.unwrap_or(0)),
            states: rule_states,
            sync: sync.unwrap_or(SyncPoint::NextBar),
        });
    }

    // 使われていない定義
    for (i, used) in used_stems.iter().enumerate() {
        if !used {
            ctx.warn(
                format!("stems[{i}]"),
                format!("素材 '{}' はどこからも使われていません", file.stems[i].id),
            );
        }
    }
    for (i, r) in reachable.iter().enumerate() {
        if !r {
            ctx.warn(
                format!("states[{i}]"),
                format!("状態 '{}' へ入る遷移がありません", file.states[i].id),
            );
        }
    }

    if ctx.has_errors() {
        return Err(ctx.diagnostics);
    }

    let graph = GraphDef {
        name: file.name.clone(),
        grid,
        stems: file.stems.iter().map(|s| s.id.clone()).collect(),
        parameters: parameter_defs,
        triggers: trigger_defs,
        segments: segment_defs,
        markers: marker_defs,
        layers: layer_defs,
        states: state_defs,
        transitions: transition_defs,
        layer_rules: layer_rule_defs,
        stingers: stinger_defs,
        stinger_rules: stinger_rule_defs,
        initial_state: StateId::from_index(initial_state),
    };
    if let Err(e) = graph.validate() {
        ctx.error("(graph)", e.to_string());
        return Err(ctx.diagnostics);
    }
    Ok(CompiledProject {
        graph,
        stem_paths,
        diagnostics: ctx.diagnostics,
    })
}
