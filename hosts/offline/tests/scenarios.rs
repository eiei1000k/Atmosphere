//! リポジトリ内のシナリオをすべて実行し、期待どおりの遷移ログになることを確認する。

use std::path::{Path, PathBuf};

use atmosphere_offline::{collect_scenarios, run_scenario};
use music_runtime::PlaceholderPolicy;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn all_scenarios() -> Vec<PathBuf> {
    let root = repo_root();
    let mut dirs = vec![root.join("tests/scenarios")];
    for entry in std::fs::read_dir(root.join("samples/authoring")).unwrap() {
        let scenarios = entry.unwrap().path().join("Scenarios");
        if scenarios.is_dir() {
            dirs.push(scenarios);
        }
    }
    collect_scenarios(&dirs).unwrap()
}

#[test]
fn every_repository_scenario_passes() {
    let scenarios = all_scenarios();
    assert!(
        scenarios.len() >= 5,
        "シナリオが見つかりません: {scenarios:?}"
    );
    let mut failures = Vec::new();
    for path in &scenarios {
        match run_scenario(path, None) {
            Ok(outcome) if outcome.passed() => {}
            Ok(outcome) => failures.push(format!("{}: {:#?}", path.display(), outcome.failures)),
            Err(e) => failures.push(format!("{}: {e}", path.display())),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 音声を描画しても、判断（遷移ログ）は描画なしの実行と完全に一致する。
#[test]
fn rendering_does_not_change_the_transition_log() {
    for path in all_scenarios() {
        let simulated = run_scenario(&path, None).unwrap();
        let rendered = run_scenario(&path, Some(PlaceholderPolicy::Always)).unwrap();
        assert_eq!(simulated.records, rendered.records, "{}", path.display());
        let audio = rendered.audio.unwrap();
        assert_eq!(audio.len() as u64, rendered.frames * 2);
        assert!(
            atmosphere_offline::peak(&audio) <= 1.0,
            "{}",
            path.display()
        );
    }
}
