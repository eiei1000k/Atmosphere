//! 試聴セッション（安全な Rust 側の実装）。
//!
//! 1 つのセッションは 1 つの [`Runtime`] を所有する。制御（パラメーター・Trigger）と
//! 描画は必ず同じインスタンスに対して行う。出力機器で鳴らしている間は音声スレッドと
//! 共有するため `Mutex` で守る（④でロックフリーのコマンドキューへ置き換える予定）。

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use atmosphere_offline::report::{LogRecord, position, to_record};
use music_runtime::music_core::LogEntry;
use music_runtime::music_models::{FramePos, SpatialPosition};
use music_runtime::music_project::{Diagnostic, LoadError, Severity};
use music_runtime::{PlaceholderPolicy, ProjectLoadError, Runtime, StemStatus};
use serde::Serialize;

use crate::output::Output;

/// 遷移ログの容量。UI は数十ミリ秒ごとに取り出すため、通常は満杯にならない。
const LOG_CAPACITY: usize = 1 << 14;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticRecord {
    pub severity: &'static str,
    pub path: String,
    pub message: String,
}

impl From<&Diagnostic> for DiagnosticRecord {
    fn from(d: &Diagnostic) -> Self {
        Self {
            severity: match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            },
            path: d.path.clone(),
            message: d.message.clone(),
        }
    }
}

/// `.improj` の検証結果。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    /// エラーが無く、再生できる。
    pub ok: bool,
    /// 読込・JSON 解釈の失敗（位置つきの検証結果は `diagnostics`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub diagnostics: Vec<DiagnosticRecord>,
}

/// `.improj` を読み込んで検証する（素材は読まない）。
pub fn check(path: &Path) -> CheckReport {
    match music_runtime::music_project::load_project(path) {
        Ok(compiled) => CheckReport {
            ok: true,
            error: None,
            diagnostics: compiled.diagnostics.iter().map(Into::into).collect(),
        },
        Err(LoadError::Invalid { diagnostics, .. }) => CheckReport {
            ok: false,
            error: None,
            diagnostics: diagnostics.iter().map(Into::into).collect(),
        },
        Err(e) => CheckReport {
            ok: false,
            error: Some(e.to_string()),
            diagnostics: Vec::new(),
        },
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemRecord {
    pub id: String,
    pub path: String,
    /// `loaded` / `placeholder` / `silent`
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 開いたセッションの静的な情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub name: String,
    pub sample_rate: u32,
    pub bpm: f64,
    pub frames_per_bar: f64,
    pub stems: Vec<StemRecord>,
    pub diagnostics: Vec<DiagnosticRecord>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRecord {
    pub transition: String,
    pub to: String,
    pub at: FramePos,
    pub position: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterValue {
    pub id: String,
    pub value: f64,
}

/// 現在の再生状況と、前回の取得以降に増えた遷移ログ。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollReport {
    pub playing: bool,
    pub frame: FramePos,
    pub seconds: f64,
    /// 曲頭からの「小節:拍」（1 始まり）。
    pub position: String,
    pub state: String,
    pub segment: String,
    /// 区間の先頭からの小節位置（0 始まりの小数）。ループ後は 0 に戻る。
    pub segment_bar: f64,
    pub segment_bars: f64,
    pub pending: Option<PendingRecord>,
    pub active_layers: Vec<String>,
    pub parameters: Vec<ParameterValue>,
    pub log: Vec<LogRecord>,
    pub dropped_log: u64,
    /// 出力機器で発生したエラー（再生は止まっている可能性がある）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Load(String),
    UnknownParameter(String),
    UnknownTrigger(String),
    UnknownLayer(String),
    UnknownStinger(String),
    Busy,
    Output(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(m) | Self::Output(m) => f.write_str(m),
            Self::UnknownParameter(id) => write!(f, "パラメーター `{id}` はありません"),
            Self::UnknownTrigger(id) => write!(f, "Trigger `{id}` はありません"),
            Self::UnknownLayer(id) => write!(f, "レイヤー `{id}` はありません"),
            Self::UnknownStinger(id) => write!(f, "Stinger `{id}` はありません"),
            Self::Busy => f.write_str("出力機器で再生中は直接描画できません"),
        }
    }
}

/// 試聴セッション。
#[derive(Debug)]
pub struct Session {
    runtime: Arc<Mutex<Runtime>>,
    info: SessionInfo,
    output: Option<Output>,
    drained: Vec<LogEntry>,
}

impl Session {
    pub fn open(path: &Path, policy: PlaceholderPolicy) -> Result<Self, SessionError> {
        let loaded = music_runtime::load_project(path, policy).map_err(|e| match e {
            ProjectLoadError::Project(LoadError::Invalid { diagnostics, .. }) => {
                let lines: Vec<String> = diagnostics.iter().map(|d| d.to_string()).collect();
                SessionError::Load(format!(
                    "プロジェクトに問題があります\n{}",
                    lines.join("\n")
                ))
            }
            other => SessionError::Load(other.to_string()),
        })?;
        let graph = Arc::clone(&loaded.graph);
        let stems = loaded
            .stems
            .iter()
            .enumerate()
            .map(|(i, status)| {
                let id = graph.stems[i].clone();
                match status {
                    StemStatus::Loaded { path, frames } => StemRecord {
                        id,
                        path: path.display().to_string(),
                        status: "loaded",
                        frames: Some(*frames),
                        reason: None,
                    },
                    StemStatus::Placeholder { path } => StemRecord {
                        id,
                        path: path.display().to_string(),
                        status: "placeholder",
                        frames: None,
                        reason: None,
                    },
                    StemStatus::Silent { path, reason } => StemRecord {
                        id,
                        path: path.display().to_string(),
                        status: "silent",
                        frames: None,
                        reason: Some(reason.clone()),
                    },
                }
            })
            .collect();
        let info = SessionInfo {
            name: graph.name.clone(),
            sample_rate: graph.sample_rate(),
            bpm: graph.grid.tempo().bpm(),
            frames_per_bar: graph.grid.frames_per_bar(),
            stems,
            diagnostics: loaded.diagnostics.iter().map(Into::into).collect(),
        };
        let runtime = Runtime::new(graph, loaded.sources, LOG_CAPACITY)
            .map_err(|e| SessionError::Load(e.to_string()))?;
        Ok(Self {
            runtime: Arc::new(Mutex::new(runtime)),
            info,
            output: None,
            drained: Vec::with_capacity(LOG_CAPACITY),
        })
    }

    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    fn lock(&self) -> MutexGuard<'_, Runtime> {
        // 音声スレッドがパニックしても、制御側は状態を読めるようにする
        self.runtime.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_parameter(&self, id: &str, value: f64) -> Result<(), SessionError> {
        let mut runtime = self.lock();
        let parameter = runtime
            .graph()
            .find_parameter(id)
            .ok_or_else(|| SessionError::UnknownParameter(id.into()))?;
        runtime.set_parameter(parameter, value);
        Ok(())
    }

    /// レイヤーの空間配置を変える（範囲外の値は丸める）。`None` で配置を外す。
    pub fn set_layer_position(
        &self,
        id: &str,
        position: Option<SpatialPosition>,
    ) -> Result<(), SessionError> {
        let mut runtime = self.lock();
        let layer = runtime
            .graph()
            .find_layer(id)
            .ok_or_else(|| SessionError::UnknownLayer(id.into()))?;
        runtime.set_layer_position(layer, position);
        Ok(())
    }

    /// Stinger の空間配置を変える（次に鳴らすときから）。
    pub fn set_stinger_position(
        &self,
        id: &str,
        position: Option<SpatialPosition>,
    ) -> Result<(), SessionError> {
        let mut runtime = self.lock();
        let stinger = runtime
            .graph()
            .find_stinger(id)
            .ok_or_else(|| SessionError::UnknownStinger(id.into()))?;
        runtime.set_stinger_position(stinger, position);
        Ok(())
    }

    pub fn trigger(&self, id: &str) -> Result<(), SessionError> {
        let mut runtime = self.lock();
        let trigger = runtime
            .graph()
            .find_trigger(id)
            .ok_or_else(|| SessionError::UnknownTrigger(id.into()))?;
        runtime.trigger(trigger);
        Ok(())
    }

    /// ステレオ・インターリーブで `out` を埋める（出力機器を使わない描画・試験用）。
    pub fn render(&self, out: &mut [f32]) -> Result<(), SessionError> {
        if self.is_playing() {
            return Err(SessionError::Busy);
        }
        self.lock().render(out);
        Ok(())
    }

    pub fn is_playing(&self) -> bool {
        self.output.is_some()
    }

    /// 既定の出力機器で鳴らし始める（一時停止していた位置から続ける）。
    pub fn play(&mut self) -> Result<(), SessionError> {
        if self.output.is_none() {
            let output = Output::start(Arc::clone(&self.runtime), self.info.sample_rate)
                .map_err(SessionError::Output)?;
            self.output = Some(output);
        }
        Ok(())
    }

    /// 出力を止める（再生位置は保持する）。
    pub fn stop(&mut self) {
        self.output = None;
    }

    pub fn poll(&mut self) -> PollReport {
        let output_error = self.output.as_ref().and_then(Output::take_error);
        let playing = self.is_playing();
        let runtime = Arc::clone(&self.runtime);
        let mut runtime = runtime.lock().unwrap_or_else(|e| e.into_inner());
        self.drained.clear();
        let dropped_log = runtime.engine().log().dropped();
        runtime.engine_mut().log_mut().drain_into(&mut self.drained);

        let graph = Arc::clone(runtime.graph());
        let engine = runtime.engine();
        let frame = engine.position();
        let segment = &graph.segments[engine.segment().index()];
        let content = engine.content_position(frame).min(segment.length);
        let frames_per_bar = graph.grid.frames_per_bar();
        let pending = engine.pending_transition().map(|(t, at)| {
            let def = &graph.transitions[t.index()];
            PendingRecord {
                transition: def.name.clone(),
                to: graph.states[def.to.index()].name.clone(),
                at,
                position: position(&graph.grid, at),
            }
        });
        let active_layers = graph
            .layers
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                engine.is_layer_on(music_runtime::music_models::LayerId::from_index(*i))
            })
            .map(|(_, l)| l.name.clone())
            .collect();
        let parameters = graph
            .parameters
            .iter()
            .enumerate()
            .map(|(i, p)| ParameterValue {
                id: p.name.clone(),
                value: engine.parameter(music_runtime::music_models::ParameterId::from_index(i)),
            })
            .collect();
        PollReport {
            playing,
            frame,
            seconds: graph.grid.frames_to_seconds(frame),
            position: position(&graph.grid, frame),
            state: graph.states[engine.state().index()].name.clone(),
            segment: segment.name.clone(),
            segment_bar: content as f64 / frames_per_bar,
            segment_bars: segment.length as f64 / frames_per_bar,
            pending,
            active_layers,
            parameters,
            log: self.drained.iter().map(|e| to_record(&graph, e)).collect(),
            dropped_log,
            output_error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn boss() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples/authoring/BossBattle/BossBattle.improj")
    }

    #[test]
    fn check_reports_sample_as_ok() {
        let report = check(&boss());
        assert!(report.ok, "{report:?}");
        assert!(report.error.is_none());
    }

    #[test]
    fn check_reports_missing_file() {
        let report = check(Path::new("does/not/exist.improj"));
        assert!(!report.ok);
        assert!(report.error.is_some());
    }

    #[test]
    fn trigger_then_render_changes_state_on_next_bar() {
        let mut session = Session::open(&boss(), PlaceholderPolicy::Always).unwrap();
        assert_eq!(session.info().sample_rate, 48_000);
        assert!(
            session
                .info()
                .stems
                .iter()
                .all(|s| s.status == "placeholder")
        );

        let mut block = vec![0.0f32; 512 * 2];
        session.render(&mut block).unwrap();
        session.trigger("boss_defeated").unwrap();
        let first = session.poll();
        assert_eq!(first.state, "battle");
        let pending = first.pending.expect("遷移が予約される");
        assert_eq!(pending.to, "victory");
        assert_eq!(pending.at, 96_000);

        for _ in 0..200 {
            session.render(&mut block).unwrap();
        }
        let after = session.poll();
        assert_eq!(after.state, "victory");
        assert!(after.pending.is_none());
        assert!(
            after
                .log
                .iter()
                .any(|r| r.event == "stateChanged" && r.frame == 96_000)
        );
    }

    #[test]
    fn unknown_ids_are_errors() {
        let session = Session::open(&boss(), PlaceholderPolicy::Always).unwrap();
        assert_eq!(
            session.trigger("nope"),
            Err(SessionError::UnknownTrigger("nope".into()))
        );
        assert_eq!(
            session.set_parameter("nope", 1.0),
            Err(SessionError::UnknownParameter("nope".into()))
        );
        session.set_parameter("boss_hp", 40.0).unwrap();
    }
}
