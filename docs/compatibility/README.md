# 検証済みの組み合わせ

実際に試験が合格した組み合わせだけを記録する。

| 日付 | OS / CPU | ツールチェーン | 範囲 | 結果 |
|---|---|---|---|---|
| 2026-11-17 | Linux x86_64（開発用クラウド環境） | Rust 1.97.0 | `cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`（44 件）、シナリオ 8 件 | 合格 |

## 未検証

- macOS / Apple Silicon（Mac 本機での `cargo test`）
- Windows 11 x64（GALLERIA）
- 実音源（Logic Pro で書き出した 48 kHz・24 bit WAV）の読込と描画
- IAMF（libiamf / iamf-tools）
- Unity 6.3 LTS
