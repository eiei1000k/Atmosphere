//! Atmosphere 再生ランタイム。
//!
//! [`Runtime`] は 1 つの [`Engine`]（いつ変えるか）と 1 つの [`Mixer`]（何を鳴らすか）を所有し、
//! ホストが要求したフレーム数の PCM を埋める。制御 API（パラメーター・Trigger）と
//! 音声生成は必ず同じ `Runtime` インスタンスに対して行うこと。
//!
//! ブロックの途中に遷移境界が来た場合は、その位置で描画を分割する。

pub mod placeholder;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use music_core::{Engine, EngineEvent, GraphDef, GraphError, TimedEvent};
use music_dsp::{Mixer, Pan, SourceBuffer, VoiceHandle, VoiceStart, stereo_pan};
use music_models::{FramePos, LayerId, ParameterId, SpatialPosition, StemId, StingerId, TriggerId};
use music_project::{Diagnostic, LoadError};

pub use music_core;
pub use music_dsp;
pub use music_models;
pub use music_project;

#[derive(Debug)]
pub enum RuntimeError {
    Graph(GraphError),
    SourceCount { expected: usize, actual: usize },
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Graph(e) => e.fmt(f),
            Self::SourceCount { expected, actual } => {
                write!(
                    f,
                    "素材の数が一致しません（必要 {expected}、指定 {actual}）"
                )
            }
        }
    }
}

impl std::error::Error for RuntimeError {}

/// 再生インスタンス。
#[derive(Debug)]
pub struct Runtime {
    graph: Arc<GraphDef>,
    engine: Engine,
    mixer: Mixer,
    sources: Vec<SourceBuffer>,
    events: Vec<TimedEvent>,
    layer_voices: Vec<Option<VoiceHandle>>,
    /// 試聴中に変えられる空間配置（初期値はグラフの定義）。
    layer_positions: Vec<Option<SpatialPosition>>,
    stinger_positions: Vec<Option<SpatialPosition>>,
    /// 位置を変えたときのランプ長。
    pan_ramp: u32,
}

/// 位置の変更を滑らかにつなぐ時間。
const PAN_RAMP_MS: f64 = 20.0;

fn pan_of(position: Option<SpatialPosition>) -> Option<Pan> {
    position.map(|p| stereo_pan(p.azimuth, p.elevation, p.distance))
}

impl Runtime {
    /// `sources` は [`StemId`] 順。見つからない素材は [`SourceBuffer::silent`] を渡す。
    pub fn new(
        graph: Arc<GraphDef>,
        sources: Vec<SourceBuffer>,
        log_capacity: usize,
    ) -> Result<Self, RuntimeError> {
        if sources.len() != graph.stems.len() {
            return Err(RuntimeError::SourceCount {
                expected: graph.stems.len(),
                actual: sources.len(),
            });
        }
        let engine = Engine::new(Arc::clone(&graph), log_capacity).map_err(RuntimeError::Graph)?;
        // 遷移中は旧区間のフェードアウトと新区間が重なるため、レイヤー数の 2 倍 + Stinger 分
        let voices = graph.layers.len() * 2 + graph.stingers.len() * 2 + 8;
        let events = Vec::with_capacity(engine.event_capacity_hint());
        Ok(Self {
            layer_voices: vec![None; graph.layers.len()],
            layer_positions: graph.layers.iter().map(|l| l.position).collect(),
            stinger_positions: graph.stingers.iter().map(|s| s.position).collect(),
            pan_ramp: graph.grid.millis_to_frames(PAN_RAMP_MS),
            mixer: Mixer::with_capacity(voices),
            graph,
            engine,
            sources,
            events,
        })
    }

    pub fn graph(&self) -> &Arc<GraphDef> {
        &self.graph
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    pub fn position(&self) -> FramePos {
        self.engine.position()
    }

    pub fn set_parameter(&mut self, parameter: ParameterId, value: f64) {
        self.engine.set_parameter(parameter, value);
    }

    pub fn trigger(&mut self, trigger: TriggerId) {
        self.engine.trigger(trigger);
    }

    pub fn layer_position(&self, layer: LayerId) -> Option<SpatialPosition> {
        self.layer_positions.get(layer.index()).copied().flatten()
    }

    pub fn stinger_position(&self, stinger: StingerId) -> Option<SpatialPosition> {
        self.stinger_positions
            .get(stinger.index())
            .copied()
            .flatten()
    }

    /// レイヤーの空間配置を変える。鳴っている最中なら短いランプで移す。`None` で配置を外す。
    pub fn set_layer_position(&mut self, layer: LayerId, position: Option<SpatialPosition>) {
        let Some(slot) = self.layer_positions.get_mut(layer.index()) else {
            return;
        };
        *slot = position;
        if let Some(handle) = self.layer_voices[layer.index()] {
            self.mixer.set_pan(handle, pan_of(position), self.pan_ramp);
        }
    }

    /// Stinger の空間配置を変える（次に鳴らすときから反映）。
    pub fn set_stinger_position(&mut self, stinger: StingerId, position: Option<SpatialPosition>) {
        if let Some(slot) = self.stinger_positions.get_mut(stinger.index()) {
            *slot = position;
        }
    }

    /// `out`（ステレオ・インターリーブ）を次のフレームで埋める。
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let start = self.engine.position();
        self.events.clear();
        self.engine.process(frames as u32, &mut self.events);

        let mut cursor = 0;
        for index in 0..self.events.len() {
            let timed = self.events[index];
            let offset = (timed.frame - start) as usize;
            if offset > cursor {
                self.mixer
                    .render_add(&self.sources, &mut out[cursor * 2..offset * 2]);
                cursor = offset;
            }
            self.apply(timed.event);
        }
        if cursor < frames {
            self.mixer.render_add(&self.sources, &mut out[cursor * 2..]);
        }
    }

    fn apply(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::SegmentStart {
                fade_out_previous, ..
            } => {
                for slot in &mut self.layer_voices {
                    if let Some(handle) = slot.take() {
                        self.mixer.release(handle, fade_out_previous);
                    }
                }
            }
            EngineEvent::LayerOn {
                layer,
                content,
                fade,
            } => {
                if let Some(handle) = self.layer_voices[layer.index()].take() {
                    self.mixer.release(handle, fade);
                }
                let def = &self.graph.layers[layer.index()];
                let segment = &self.graph.segments[def.segment.index()];
                self.layer_voices[layer.index()] = self.mixer.start(VoiceStart {
                    source: def.stem.index(),
                    position: content,
                    end: segment.length,
                    looping: segment.loop_range,
                    gain: def.gain,
                    fade_in: fade,
                    pan: pan_of(self.layer_positions[layer.index()]),
                });
            }
            EngineEvent::LayerOff { layer, fade } => {
                if let Some(handle) = self.layer_voices[layer.index()].take() {
                    self.mixer.release(handle, fade);
                }
            }
            EngineEvent::Stinger { stinger } => {
                let def = &self.graph.stingers[stinger.index()];
                let source = def.stem.index();
                self.mixer.start(VoiceStart {
                    source,
                    position: 0,
                    end: self.sources[source].frames(),
                    looping: None,
                    gain: def.gain,
                    fade_in: 0,
                    pan: pan_of(self.stinger_positions[stinger.index()]),
                });
            }
            EngineEvent::StateChanged { .. } => {}
        }
    }
}

/// 素材が見つからないときの扱い。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderPolicy {
    /// 仮音源を使わない（見つからない素材は無音）。
    Never,
    /// 見つからない素材だけ仮音源にする。
    Missing,
    /// すべて仮音源にする。
    Always,
}

/// 素材の読込結果。
#[derive(Clone, Debug, PartialEq)]
pub enum StemStatus {
    Loaded { path: PathBuf, frames: u64 },
    Placeholder { path: PathBuf },
    Silent { path: PathBuf, reason: String },
}

/// 読込済みのプロジェクト。
#[derive(Debug)]
pub struct LoadedProject {
    pub graph: Arc<GraphDef>,
    pub sources: Vec<SourceBuffer>,
    pub stems: Vec<StemStatus>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug)]
pub enum ProjectLoadError {
    Project(LoadError),
    Stem { path: PathBuf, message: String },
}

impl std::fmt::Display for ProjectLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project(e) => e.fmt(f),
            Self::Stem { path, message } => write!(f, "{}: {message}", path.display()),
        }
    }
}

impl std::error::Error for ProjectLoadError {}

/// `.improj` と素材を読み込む。素材のサンプルレートはプロジェクトと一致している必要がある
/// （サンプルレート変換は未実装）。
pub fn load_project(
    path: &Path,
    policy: PlaceholderPolicy,
) -> Result<LoadedProject, ProjectLoadError> {
    let compiled = music_project::load_project(path).map_err(ProjectLoadError::Project)?;
    let graph = Arc::new(compiled.graph);
    let mut sources = Vec::with_capacity(compiled.stem_paths.len());
    let mut stems = Vec::with_capacity(compiled.stem_paths.len());
    for (index, stem_path) in compiled.stem_paths.iter().enumerate() {
        let stem = StemId::from_index(index);
        let path = stem_path.clone();
        if policy == PlaceholderPolicy::Always {
            sources.push(placeholder::generate(&graph, stem));
            stems.push(StemStatus::Placeholder { path });
            continue;
        }
        if !stem_path.is_file() {
            if policy == PlaceholderPolicy::Missing {
                sources.push(placeholder::generate(&graph, stem));
                stems.push(StemStatus::Placeholder { path });
            } else {
                sources.push(SourceBuffer::silent());
                stems.push(StemStatus::Silent {
                    path,
                    reason: "ファイルがありません".into(),
                });
            }
            continue;
        }
        let decoded = music_decode::decode_file(stem_path).map_err(|e| ProjectLoadError::Stem {
            path: path.clone(),
            message: e.to_string(),
        })?;
        if decoded.sample_rate != graph.sample_rate() {
            return Err(ProjectLoadError::Stem {
                path,
                message: format!(
                    "サンプルレート {} Hz がプロジェクト（{} Hz）と異なります",
                    decoded.sample_rate,
                    graph.sample_rate()
                ),
            });
        }
        let stereo = decoded.into_stereo().map_err(|e| ProjectLoadError::Stem {
            path: path.clone(),
            message: e.to_string(),
        })?;
        let source = SourceBuffer::from_interleaved_stereo(stereo);
        stems.push(StemStatus::Loaded {
            path,
            frames: source.frames(),
        });
        sources.push(source);
    }
    Ok(LoadedProject {
        graph,
        sources,
        stems,
        diagnostics: compiled.diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r#"{
      "format": "atmosphere.project", "version": 1, "name": "impulse",
      "tempo": { "bpm": 120 },
      "stems": [ { "id": "a", "path": "a.wav" }, { "id": "b", "path": "b.wav" }, { "id": "extra", "path": "x.wav" } ],
      "triggers": [ { "id": "go" }, { "id": "more" } ],
      "segments": [
        { "id": "seg_a", "lengthBars": 4, "loopBars": [1, 4] },
        { "id": "seg_b", "lengthBars": 4, "loopBars": [1, 4] }
      ],
      "layers": [
        { "id": "a", "segment": "seg_a", "stem": "a" },
        { "id": "b", "segment": "seg_b", "stem": "b" },
        { "id": "extra", "segment": "seg_a", "stem": "extra" }
      ],
      "states": [
        { "id": "first", "segment": "seg_a", "layers": ["a"] },
        { "id": "first_more", "segment": "seg_a", "layers": ["a", "extra"] },
        { "id": "second", "segment": "seg_b", "layers": ["b"] }
      ],
      "initialState": "first",
      "transitions": [
        { "from": "first", "to": "second", "when": { "trigger": "go" }, "sync": "nextBar" },
        { "from": "first", "to": "first_more", "when": { "trigger": "more" }, "sync": "nextBar" }
      ]
    }"#;

    fn graph() -> Arc<GraphDef> {
        let file = music_project::parse_project(PROJECT).unwrap();
        Arc::new(music_project::compile(&file, Path::new(".")).unwrap().graph)
    }

    /// 4 小節（384,000 フレーム）の素材で、指定位置だけ 1.0 のインパルス。
    fn impulses(at: &[usize]) -> SourceBuffer {
        let mut samples = vec![0.0; 384_000 * 2];
        for &i in at {
            samples[i * 2] = 1.0;
            samples[i * 2 + 1] = 1.0;
        }
        SourceBuffer::from_interleaved_stereo(samples)
    }

    fn nonzero_frames(out: &[f32]) -> Vec<usize> {
        out.chunks(2)
            .enumerate()
            .filter(|(_, f)| f[0] != 0.0)
            .map(|(i, _)| i)
            .collect()
    }

    fn render(runtime: &mut Runtime, trigger: TriggerId, total: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; total * 2];
        let mut buffer = vec![0.0; block * 2];
        // 1 フレーム目を描画してから Trigger を送る（曲頭直後の要求）
        runtime.render(&mut out[..2]);
        runtime.trigger(trigger);
        let mut written = 1;
        while written < total {
            let n = block.min(total - written);
            runtime.render(&mut buffer[..n * 2]);
            out[written * 2..(written + n) * 2].copy_from_slice(&buffer[..n * 2]);
            written += n;
        }
        out
    }

    /// 受け入れ条件①を音声で確認: 新しい区間の先頭サンプルが 96,000 フレーム目に出る。
    #[test]
    fn next_bar_transition_lands_on_sample_96000() {
        let g = graph();
        let go = g.find_trigger("go").unwrap();
        for block in [256, 1_000, 4_096] {
            let sources = vec![impulses(&[0]), impulses(&[0]), SourceBuffer::silent()];
            let mut runtime = Runtime::new(Arc::clone(&g), sources, 1_024).unwrap();
            let out = render(&mut runtime, go, 200_000, block);
            assert_eq!(nonzero_frames(&out), vec![0, 96_000], "block {block}");
        }
    }

    /// 縦の切り替え（同じ区間）では追加レイヤーが共有の再生位置から鳴る。
    #[test]
    fn added_layer_joins_at_the_shared_playhead() {
        let g = graph();
        let more = g.find_trigger("more").unwrap();
        let sources = vec![
            SourceBuffer::silent(),
            SourceBuffer::silent(),
            impulses(&[50_000, 96_000, 200_000]),
        ];
        let mut runtime = Runtime::new(Arc::clone(&g), sources, 1_024).unwrap();
        let out = render(&mut runtime, more, 300_000, 512);
        // 素材位置 50,000 は追加前なので鳴らない
        assert_eq!(nonzero_frames(&out), vec![96_000, 200_000]);
    }

    #[test]
    fn placeholders_cover_every_layer() {
        let g = graph();
        for i in 0..g.stems.len() {
            let source = placeholder::generate(&g, StemId::from_index(i));
            assert_eq!(source.frames(), 384_000);
        }
    }

    /// 配置したレイヤーは左右ゲインで振られ、試聴中の位置変更が次のブロックから効く。
    #[test]
    fn layer_position_pans_and_updates_live() {
        let g = graph();
        let a = g.find_layer("a").unwrap();
        let constant = SourceBuffer::from_interleaved_stereo(vec![0.5; 384_000 * 2]);
        let sources = vec![constant, SourceBuffer::silent(), SourceBuffer::silent()];
        let mut runtime = Runtime::new(Arc::clone(&g), sources, 1_024).unwrap();
        let mut out = vec![0.0; 512];
        runtime.render(&mut out);
        assert_eq!(&out[..2], &[0.5, 0.5], "配置なしはそのまま");

        // 配置した瞬間に真左へ（素材の扱いが変わるためランプしない）
        let side = 0.5 * std::f32::consts::SQRT_2;
        runtime.set_layer_position(a, Some(SpatialPosition::clamped(90.0, 0.0, 1.0)));
        assert_eq!(runtime.layer_position(a).unwrap().azimuth, 90.0);
        let mut out = vec![0.0; 4];
        runtime.render(&mut out);
        assert!(
            (out[0] - side).abs() < 1e-4 && out[1].abs() < 1e-4,
            "{out:?}"
        );

        // 真右へ動かすと 20 ms（960 フレーム）かけて移る
        runtime.set_layer_position(a, Some(SpatialPosition::clamped(-90.0, 0.0, 1.0)));
        let mut out = vec![0.0; 2_000 * 2];
        runtime.render(&mut out);
        assert!(out[480 * 2] > 0.1 && out[480 * 2 + 1] > 0.1, "ランプの途中");
        let last = &out[out.len() - 2..];
        assert!(
            last[0].abs() < 1e-4 && (last[1] - side).abs() < 1e-4,
            "{last:?}"
        );

        runtime.set_layer_position(a, None);
        let mut out = vec![0.0; 2];
        runtime.render(&mut out);
        assert_eq!(out, vec![0.5, 0.5]);
    }
}
