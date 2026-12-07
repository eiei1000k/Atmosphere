# 検証済みの組み合わせ

実際に確認できた組み合わせを記録する（ビルドのみの確認はその旨を書く）。

| 日付 | OS / CPU | ツールチェーン | 範囲 | 結果 |
|---|---|---|---|---|
| 2026-11-17 | Linux x86_64（開発用クラウド環境） | Rust 1.97.0 | `cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`（44 件）、シナリオ 8 件 | 合格 |
| 2026-11-17 | macOS / Apple Silicon（Mac 本機） | Rust 1.97.0 | `cargo test --workspace` のビルド | ビルド成功（試験結果は未記録） |
| 2026-12-01 | Linux x86_64（開発用クラウド環境） | Rust 1.97.0 | `cargo test --workspace`（64 件）、IAMF 公式準拠試験ベクター 10 照合（[結果](iamf-conformance.md)） | 合格 |
| 2026-12-07 | Linux x86_64（開発用クラウド環境） | Rust 1.97.0、CMake 3.28、GCC、libiamf `67eaf12`（oar `a7a5cc8`、Opus 1.4、fdk-aac 2.0.3、FLAC 1.4.2） | libiamf 有り・無しの両方で fmt / clippy / `cargo test --workspace`。`IAMF_LIB_DIR` と `IAMF_SOURCE_DIR` の両方でリンク。`iamf-render` の出力が libiamf 付属の `iamfdec`（32 bit 出力）とビット一致（試験ベクター 6 本 × stereo・binaural・7.1.4） | 合格 |

## 未検証

- macOS / Apple Silicon での試験結果の記録
- Windows 11 x64（GALLERIA）
- 実音源（Logic Pro で書き出した 48 kHz・24 bit WAV）の読込と描画
- IAMF: Opus / FLAC / AAC、スケーラブル構成、Ambisonics、オブジェクトベース
- IAMF: macOS・Windows での libiamf のビルドとリンク、iamf-tools（エンコーダー）での書き出し
- Unity 6.3 LTS
