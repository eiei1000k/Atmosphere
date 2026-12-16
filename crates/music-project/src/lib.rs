//! Atmosphere 編集形式（`.improj`）の読込・検証・コンパイル。
//!
//! - [`format`] — JSON の構造（版 1）
//! - [`compile`] — 参照・範囲・型の検証と、再生用 `GraphDef` への変換
//!
//! 状態・遷移の定義元は `.improj` のみとする。`.imgraph` を使う場合は
//! ノード配置など編集画面の表示情報だけを保存し、二重定義を避ける。

pub mod compile;
pub mod format;

use std::path::{Path, PathBuf};

pub use compile::{CompiledProject, Diagnostic, Severity, compile};
pub use format::{PROJECT_FORMAT, PROJECT_VERSION, ProjectFile};

/// プロジェクトの読込に失敗した理由。
#[derive(Debug)]
pub enum LoadError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Parse {
        path: PathBuf,
        line: usize,
        column: usize,
        message: String,
    },
    Invalid {
        path: PathBuf,
        diagnostics: Vec<Diagnostic>,
    },
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "{} を読み込めません: {source}", path.display())
            }
            Self::Parse {
                path,
                line,
                column,
                message,
            } => write!(
                f,
                "{}:{line}:{column} の JSON が不正です: {message}",
                path.display()
            ),
            Self::Invalid { path, diagnostics } => {
                write!(f, "{} に問題があります", path.display())?;
                for d in diagnostics {
                    write!(f, "\n  {d}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// JSON 文字列を編集形式として解釈する（検証は [`compile`] で行う）。
pub fn parse_project(json: &str) -> Result<ProjectFile, serde_json::Error> {
    serde_json::from_str(json)
}

/// `.improj` を読み込み、検証してコンパイルする。
pub fn load_project(path: &Path) -> Result<CompiledProject, LoadError> {
    let text = std::fs::read_to_string(path).map_err(|source| LoadError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let file = parse_project(&text).map_err(|e| LoadError::Parse {
        path: path.to_path_buf(),
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    compile(&file, base).map_err(|diagnostics| LoadError::Invalid {
        path: path.to_path_buf(),
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_models::SyncPoint;

    const MINIMAL: &str = r#"{
      "format": "atmosphere.project",
      "version": 1,
      "name": "Minimal",
      "tempo": { "bpm": 120 },
      "stems": [
        { "id": "a", "path": "a.wav" },
        { "id": "b", "path": "b.wav" },
        { "id": "hit", "path": "hit.wav" }
      ],
      "parameters": [ { "id": "hp", "type": "integer", "min": 0, "max": 100, "default": 100 } ],
      "triggers": [ { "id": "go" } ],
      "segments": [
        { "id": "loop", "lengthBars": 8, "loopBars": [1, 8], "markers": [ { "id": "drop", "bar": 5 } ] },
        { "id": "tail", "lengthBars": 2 }
      ],
      "layers": [
        { "id": "a", "segment": "loop", "stem": "a" },
        { "id": "b", "segment": "loop", "stem": "b", "gainDb": -6 }
      ],
      "states": [
        { "id": "main", "segment": "loop", "layers": ["a"] },
        { "id": "end", "segment": "tail", "minDwellBars": 1 }
      ],
      "initialState": "main",
      "transitions": [
        { "from": "main", "to": "end", "when": { "trigger": "go" }, "sync": "marker:drop", "stinger": "hit", "fadeOutMs": 500 }
      ],
      "layerRules": [
        { "layer": "b", "when": { "parameter": "hp", "atMost": 48 }, "hysteresis": 2, "sync": "nextPhrase:2" }
      ],
      "stingers": [ { "id": "hit", "stem": "hit" } ]
    }"#;

    #[test]
    fn compiles_minimal_project() {
        let file = parse_project(MINIMAL).unwrap();
        let p = compile(&file, Path::new("/nonexistent")).unwrap();
        let g = &p.graph;
        assert_eq!(g.grid.bar_offset(1), 96_000);
        assert_eq!(g.segments[0].loop_range, Some((0, 768_000)));
        assert_eq!(g.segments[1].loop_range, None);
        assert_eq!(g.markers[0].offset, 384_000);
        assert_eq!(g.states[1].min_dwell, 96_000);
        assert_eq!(g.transitions[0].name, "main-to-end");
        assert_eq!(
            g.transitions[0].sync,
            SyncPoint::Marker(music_models::MarkerId(0))
        );
        assert_eq!(g.transitions[0].fade_out, 24_000);
        assert_eq!(g.layer_rules[0].sync, SyncPoint::NextPhrase { bars: 2 });
        assert!((g.layers[1].gain - 0.501).abs() < 0.001);
        assert_eq!(p.stem_paths[0], Path::new("/nonexistent/a.wav"));
        // 素材が存在しないことは警告にとどめる
        assert!(
            p.diagnostics
                .iter()
                .all(|d| d.severity == Severity::Warning)
        );
        assert!(p.diagnostics.iter().any(|d| d.path == "stems[0].path"));
    }

    #[test]
    fn reports_all_problems_with_paths() {
        let broken = MINIMAL
            .replace(r#""to": "end""#, r#""to": "missing""#)
            .replace(
                r#""layers": ["a"]"#,
                r#""layers": ["a", "a"], "segment": "tail""#,
            )
            .replace(r#""sync": "nextPhrase:2""#, r#""sync": "eventually""#);
        let file = parse_project(&broken);
        // "segment" が二重になる置換は JSON として不正
        assert!(file.is_err());

        let broken = MINIMAL
            .replace(r#""to": "end""#, r#""to": "missing""#)
            .replace(r#""sync": "nextPhrase:2""#, r#""sync": "eventually""#)
            .replace(r#""loopBars": [1, 8]"#, r#""loopBars": [3, 9]"#);
        let file = parse_project(&broken).unwrap();
        let errors = compile(&file, Path::new(".")).unwrap_err();
        let paths: Vec<_> = errors
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.path.as_str())
            .collect();
        assert!(paths.contains(&"transitions[0].to"), "{paths:?}");
        assert!(paths.contains(&"layerRules[0].sync"), "{paths:?}");
        assert!(paths.contains(&"segments[0].loopBars"), "{paths:?}");
    }

    #[test]
    fn rejects_layer_from_another_segment_and_newer_version() {
        let broken = MINIMAL
            .replace(r#""version": 1"#, r#""version": 2"#)
            .replace(
                r#"{ "id": "end", "segment": "tail", "minDwellBars": 1 }"#,
                r#"{ "id": "end", "segment": "tail", "layers": ["a"] }"#,
            );
        let file = parse_project(&broken).unwrap();
        let errors = compile(&file, Path::new(".")).unwrap_err();
        assert!(errors.iter().any(|d| d.path == "version"));
        assert!(errors.iter().any(|d| d.path == "states[1].layers[0]"));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let typo = MINIMAL.replace(r#""lengthBars": 2"#, r#""lengthBar": 2"#);
        assert!(parse_project(&typo).is_err());
    }

    #[test]
    fn reads_and_validates_positions() {
        let placed = MINIMAL
            .replace(
                r#"{ "id": "a", "segment": "loop", "stem": "a" }"#,
                r#"{ "id": "a", "segment": "loop", "stem": "a", "position": { "azimuth": 30, "elevation": 15, "distance": 2.5 } }"#,
            )
            .replace(
                r#"{ "id": "hit", "stem": "hit" }"#,
                r#"{ "id": "hit", "stem": "hit", "position": { "azimuth": -110 } }"#,
            );
        let file = parse_project(&placed).unwrap();
        let g = compile(&file, Path::new(".")).unwrap().graph;
        let a = g.layers[0].position.unwrap();
        assert_eq!((a.azimuth, a.elevation, a.distance), (30.0, 15.0, 2.5));
        assert_eq!(g.layers[1].position, None);
        let hit = g.stingers[0].position.unwrap();
        assert_eq!(
            (hit.azimuth, hit.elevation, hit.distance),
            (-110.0, 0.0, 1.0)
        );

        let broken = MINIMAL.replace(
            r#"{ "id": "a", "segment": "loop", "stem": "a" }"#,
            r#"{ "id": "a", "segment": "loop", "stem": "a", "position": { "azimuth": 200, "elevation": -95, "distance": 0 } }"#,
        );
        let file = parse_project(&broken).unwrap();
        let errors = compile(&file, Path::new(".")).unwrap_err();
        for path in [
            "layers[0].position.azimuth",
            "layers[0].position.elevation",
            "layers[0].position.distance",
        ] {
            assert!(errors.iter().any(|d| d.path == path), "{path}");
        }
    }
}
