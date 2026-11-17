//! 試聴・回帰試験用のイベント列（シナリオ）。
//!
//! ```json
//! {
//!   "format": "atmosphere.scenario", "version": 1,
//!   "name": "探索から戦闘へ",
//!   "project": "../SubsurfaceDrift.improj",
//!   "until": { "bar": 6 },
//!   "events": [ { "at": { "bar": 2, "beat": 3 }, "trigger": "enemy_detected" } ],
//!   "expect": [ { "event": "stateChanged", "name": "combat", "at": { "bar": 3 } } ]
//! }
//! ```
//!
//! 時刻は `frame`・`seconds`・`bar`（+ `beat`）のいずれか 1 つで書く。小節・拍は 1 始まりで、
//! プロジェクトのテンポによる曲頭からの位置。`offsetFrames` で前後にずらせる。
//! `expect` は記載順に遷移ログの中から見つかる必要がある（間に他の記録があってもよい）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use music_runtime::music_core::{Engine, GraphDef, LogEntry, TimedEvent};
use music_runtime::music_models::{FramePos, MusicalGrid, ParameterId, TriggerId};
use music_runtime::music_project::Diagnostic;
use music_runtime::{PlaceholderPolicy, Runtime, StemStatus};
use serde::Deserialize;

use crate::report::{LogRecord, to_record};

pub const SCENARIO_FORMAT: &str = "atmosphere.scenario";
pub const SCENARIO_VERSION: u32 = 1;
const DEFAULT_BLOCK: u32 = 256;
const LOG_CAPACITY: usize = 1 << 14;

fn default_block() -> u32 {
    DEFAULT_BLOCK
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScenarioFile {
    /// エディター補完用の JSON Schema の場所（任意）。
    #[serde(rename = "$schema", default)]
    pub schema: Option<String>,
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub note: Option<String>,
    /// シナリオファイルからの相対パス。
    pub project: String,
    /// 描画のブロック長（フレーム）。結果はブロック長に依存しない。
    #[serde(default = "default_block")]
    pub block_size: u32,
    /// この位置の直前まで描画する。
    pub until: TimeSpec,
    #[serde(default)]
    pub events: Vec<EventSpec>,
    #[serde(default)]
    pub expect: Vec<ExpectSpec>,
    #[serde(default)]
    pub expect_absent: Vec<ExpectSpec>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimeSpec {
    #[serde(default)]
    pub frame: Option<u64>,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub bar: Option<u64>,
    #[serde(default)]
    pub beat: Option<f64>,
    #[serde(default)]
    pub offset_frames: i64,
}

impl TimeSpec {
    /// フレーム位置へ変換する。
    pub fn resolve(&self, grid: &MusicalGrid) -> Result<FramePos, String> {
        let base = match (self.frame, self.seconds, self.bar) {
            (Some(frame), None, None) if self.beat.is_none() => frame as i128,
            (None, Some(seconds), None) if self.beat.is_none() => {
                if !seconds.is_finite() || seconds < 0.0 {
                    return Err("seconds は 0 以上で指定してください".into());
                }
                (seconds * f64::from(grid.sample_rate())).round() as i128
            }
            (None, None, Some(bar)) => {
                let beat = self.beat.unwrap_or(1.0);
                grid.offset_of_bar_beat(bar, beat)
                    .ok_or("bar / beat は 1 以上で指定してください")? as i128
            }
            _ => {
                return Err(
                    "時刻は frame・seconds・bar（+ beat）のいずれか 1 つで指定してください".into(),
                );
            }
        };
        let frame = base + i128::from(self.offset_frames);
        u64::try_from(frame).map_err(|_| "時刻が曲頭より前になります".into())
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EventSpec {
    pub at: TimeSpec,
    #[serde(default)]
    pub trigger: Option<String>,
    #[serde(default)]
    pub parameter: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpectSpec {
    /// 遷移ログのイベント名（`stateChanged` / `layerOn` / `layerCancelled` など）。
    pub event: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub at: Option<TimeSpec>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug)]
enum Input {
    Trigger(TriggerId),
    Parameter(ParameterId, f64),
}

#[derive(Debug)]
pub enum ScenarioError {
    Io(PathBuf, std::io::Error),
    Parse(PathBuf, String),
    Invalid(PathBuf, String),
    Project(String),
}

impl std::fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(p, e) => write!(f, "{} を読み込めません: {e}", p.display()),
            Self::Parse(p, e) => write!(f, "{} の JSON が不正です: {e}", p.display()),
            Self::Invalid(p, e) => write!(f, "{}: {e}", p.display()),
            Self::Project(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ScenarioError {}

/// シナリオの実行結果。
#[derive(Debug)]
pub struct ScenarioOutcome {
    pub name: String,
    pub project_path: PathBuf,
    pub graph: Arc<GraphDef>,
    pub frames: FramePos,
    pub records: Vec<LogRecord>,
    /// 期待と一致しなかった内容。空なら合格。
    pub failures: Vec<String>,
    /// `render` した場合のステレオ・インターリーブ PCM。
    pub audio: Option<Vec<f32>>,
    pub stems: Vec<StemStatus>,
    pub diagnostics: Vec<Diagnostic>,
    pub dropped_log_entries: u64,
}

impl ScenarioOutcome {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

enum Driver {
    Simulate {
        engine: Box<Engine>,
        events: Vec<TimedEvent>,
    },
    Render {
        runtime: Box<Runtime>,
        audio: Vec<f32>,
    },
}

impl Driver {
    fn apply(&mut self, input: Input) {
        let engine = match self {
            Self::Simulate { engine, .. } => engine,
            Self::Render { runtime, .. } => runtime.engine_mut(),
        };
        match input {
            Input::Trigger(t) => engine.trigger(t),
            Input::Parameter(p, v) => engine.set_parameter(p, v),
        }
    }

    fn advance(&mut self, frames: u32, log: &mut Vec<LogEntry>) {
        match self {
            Self::Simulate { engine, events } => {
                events.clear();
                engine.process(frames, events);
                engine.log_mut().drain_into(log);
            }
            Self::Render { runtime, audio } => {
                let start = audio.len();
                audio.resize(start + frames as usize * 2, 0.0);
                runtime.render(&mut audio[start..]);
                runtime.engine_mut().log_mut().drain_into(log);
            }
        }
    }

    fn dropped(&self) -> u64 {
        match self {
            Self::Simulate { engine, .. } => engine.log().dropped(),
            Self::Render { runtime, .. } => runtime.engine().log().dropped(),
        }
    }
}

/// シナリオファイルを読み込む。
pub fn read_scenario(path: &Path) -> Result<ScenarioFile, ScenarioError> {
    let text = std::fs::read_to_string(path).map_err(|e| ScenarioError::Io(path.into(), e))?;
    let file: ScenarioFile = serde_json::from_str(&text)
        .map_err(|e| ScenarioError::Parse(path.into(), e.to_string()))?;
    if file.format != SCENARIO_FORMAT {
        return Err(ScenarioError::Invalid(
            path.into(),
            format!("format が '{SCENARIO_FORMAT}' ではありません"),
        ));
    }
    if file.version != SCENARIO_VERSION {
        return Err(ScenarioError::Invalid(
            path.into(),
            format!("版 {} には対応していません", file.version),
        ));
    }
    if file.block_size == 0 {
        return Err(ScenarioError::Invalid(
            path.into(),
            "blockSize は 1 以上です".into(),
        ));
    }
    Ok(file)
}

/// シナリオを実行する。`audio` が `None` なら音声を作らずにログだけを作る（素材不要）。
pub fn run_scenario(
    path: &Path,
    audio: Option<PlaceholderPolicy>,
) -> Result<ScenarioOutcome, ScenarioError> {
    let file = read_scenario(path)?;
    let invalid = |message: String| ScenarioError::Invalid(path.into(), message);
    let project_path = normalize(
        &path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&file.project),
    );

    let (graph, mut driver, stems, diagnostics) = match audio {
        None => {
            let compiled = music_runtime::music_project::load_project(&project_path)
                .map_err(|e| ScenarioError::Project(e.to_string()))?;
            let graph = Arc::new(compiled.graph);
            let engine = Engine::new(Arc::clone(&graph), LOG_CAPACITY)
                .map_err(|e| ScenarioError::Project(e.to_string()))?;
            let events = Vec::with_capacity(engine.event_capacity_hint());
            (
                graph,
                Driver::Simulate {
                    engine: Box::new(engine),
                    events,
                },
                Vec::new(),
                compiled.diagnostics,
            )
        }
        Some(policy) => {
            let loaded = music_runtime::load_project(&project_path, policy)
                .map_err(|e| ScenarioError::Project(e.to_string()))?;
            let runtime = Runtime::new(Arc::clone(&loaded.graph), loaded.sources, LOG_CAPACITY)
                .map_err(|e| ScenarioError::Project(e.to_string()))?;
            (
                loaded.graph,
                Driver::Render {
                    runtime: Box::new(runtime),
                    audio: Vec::new(),
                },
                loaded.stems,
                loaded.diagnostics,
            )
        }
    };
    let grid = graph.grid;
    let until = file
        .until
        .resolve(&grid)
        .map_err(|e| invalid(format!("until: {e}")))?;

    // 入力を解決し、時刻順に並べる（同時刻はファイルの記載順）
    let mut inputs = Vec::with_capacity(file.events.len());
    for (i, event) in file.events.iter().enumerate() {
        let at = event
            .at
            .resolve(&grid)
            .map_err(|e| invalid(format!("events[{i}].at: {e}")))?;
        if at >= until {
            return Err(invalid(format!("events[{i}] は until 以降です")));
        }
        let input = match (&event.trigger, &event.parameter, event.value) {
            (Some(name), None, None) => {
                Input::Trigger(graph.find_trigger(name).ok_or_else(|| {
                    invalid(format!("events[{i}]: Trigger '{name}' がありません"))
                })?)
            }
            (None, Some(name), Some(value)) => Input::Parameter(
                graph.find_parameter(name).ok_or_else(|| {
                    invalid(format!("events[{i}]: パラメーター '{name}' がありません"))
                })?,
                value,
            ),
            _ => {
                return Err(invalid(format!(
                    "events[{i}] は trigger か parameter + value のどちらかで指定してください"
                )));
            }
        };
        inputs.push((at, input));
    }
    inputs.sort_by_key(|(at, _)| *at);

    let mut log = Vec::new();
    let mut position: FramePos = 0;
    let mut next_input = 0;
    while position < until {
        while next_input < inputs.len() && inputs[next_input].0 == position {
            driver.apply(inputs[next_input].1);
            next_input += 1;
        }
        let next = inputs
            .get(next_input)
            .map_or(until, |(at, _)| (*at).min(until));
        let frames = u64::from(file.block_size).min(next - position);
        driver.advance(frames as u32, &mut log);
        position += frames;
    }

    let records: Vec<LogRecord> = log.iter().map(|e| to_record(&graph, e)).collect();
    let failures = check_expectations(&file, &grid, &records).map_err(invalid)?;
    let dropped_log_entries = driver.dropped();
    let audio = match driver {
        Driver::Render { audio, .. } => Some(audio),
        Driver::Simulate { .. } => None,
    };
    Ok(ScenarioOutcome {
        name: file.name,
        project_path,
        graph,
        frames: until,
        records,
        failures,
        audio,
        stems,
        diagnostics,
        dropped_log_entries,
    })
}

/// `a/b/../c` を `a/c` のように字句上で整理する（表示を読みやすくするため。リンクは解決しない）。
fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let ends_with_normal =
                    matches!(out.components().next_back(), Some(Component::Normal(_)));
                if ends_with_normal {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn describe(
    grid: &MusicalGrid,
    event: &str,
    name: Option<&str>,
    frame: Option<FramePos>,
) -> String {
    let mut text = event.to_string();
    if let Some(name) = name {
        text.push(' ');
        text.push_str(name);
    }
    if let Some(frame) = frame {
        text.push_str(&format!(
            " @ {frame}（{}）",
            crate::report::position(grid, frame)
        ));
    }
    text
}

fn check_expectations(
    file: &ScenarioFile,
    grid: &MusicalGrid,
    records: &[LogRecord],
) -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    let mut cursor = 0;
    for (i, expect) in file.expect.iter().enumerate() {
        let frame = expect
            .at
            .as_ref()
            .map(|t| t.resolve(grid))
            .transpose()
            .map_err(|e| format!("expect[{i}].at: {e}"))?;
        let matches = |r: &LogRecord| {
            r.event == expect.event
                && expect
                    .name
                    .as_deref()
                    .is_none_or(|n| r.name.as_deref() == Some(n))
                && frame.is_none_or(|f| r.frame == f)
        };
        match records[cursor..].iter().position(matches) {
            Some(found) => cursor += found + 1,
            None => {
                let wanted = describe(grid, &expect.event, expect.name.as_deref(), frame);
                let actual: Vec<String> = records
                    .iter()
                    .filter(|r| {
                        r.event == expect.event
                            && expect
                                .name
                                .as_deref()
                                .is_none_or(|n| r.name.as_deref() == Some(n))
                    })
                    .map(|r| describe(grid, &r.event, r.name.as_deref(), Some(r.frame)))
                    .collect();
                let actual = if actual.is_empty() {
                    "該当する記録なし".to_string()
                } else if records[..cursor].iter().any(matches) {
                    format!(
                        "{}（記録はあるが、直前の期待より前に起きています）",
                        actual.join(" / ")
                    )
                } else {
                    actual.join(" / ")
                };
                failures.push(format!("expect[{i}] 期待: {wanted} — 実際: {actual}"));
            }
        }
    }
    for (i, absent) in file.expect_absent.iter().enumerate() {
        let frame = absent
            .at
            .as_ref()
            .map(|t| t.resolve(grid))
            .transpose()
            .map_err(|e| format!("expectAbsent[{i}].at: {e}"))?;
        if let Some(r) = records.iter().find(|r| {
            r.event == absent.event
                && absent
                    .name
                    .as_deref()
                    .is_none_or(|n| r.name.as_deref() == Some(n))
                && frame.is_none_or(|f| r.frame == f)
        }) {
            failures.push(format!(
                "expectAbsent[{i}] 起きてはいけない記録: {}",
                describe(grid, &r.event, r.name.as_deref(), Some(r.frame))
            ));
        }
    }
    Ok(failures)
}
