//! 公式準拠試験ベクターとの照合。
//!
//! ベクターは `tools/audio-validator/fetch-conformance.sh` で取得する。
//! 未取得なら内容を表示して終える（CI では取得してから実行する）。

use std::path::Path;

use audio_validator::conformance::{read_manifest, run};

#[test]
fn official_conformance_vectors_match_the_reference_output() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest = read_manifest(&root.join("tests/fixtures/iamf/conformance.json")).unwrap();
    let results = run(&manifest, &root.join("tests/fixtures/iamf/conformance"));
    assert!(!results.is_empty());

    let skipped = results.iter().filter(|r| r.status == "skipped").count();
    if skipped == results.len() {
        eprintln!(
            "準拠試験ベクターが未取得のため照合を省略しました（tools/audio-validator/fetch-conformance.sh）"
        );
        return;
    }
    let failures: Vec<String> = results
        .iter()
        .filter(|r| r.status != "passed")
        .map(|r| {
            format!(
                "{} → {}: {}",
                r.vector,
                r.target,
                r.reason.clone().unwrap_or_default()
            )
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
