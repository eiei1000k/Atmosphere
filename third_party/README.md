# 外部の成果物

| 名前 | 用途 | 入手方法 | 版 / commit | ライセンス |
|---|---|---|---|---|
| [aom-roar](https://github.com/AOMediaCodec/roar)（ROAR） | IAMF の描画（`crates/iamf-backend`） | crates.io の依存として取得 | 1.1.0 | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [libiamf](https://github.com/AOMediaCodec/libiamf) | `crates/iamf-sys` からの任意リンク（共有ライブラリ。リポジトリには含めない） | `IAMF_LIB_DIR` か `IAMF_SOURCE_DIR` | `67eaf127c78e4ca02f84c187a1511e731a459ad4` で確認（Opus 1.4・fdk-aac 2.0.3・FLAC 1.4.2・oar を同梱） | BSD 3-Clause Clear + AOM Patent License 1.0（fdk-aac は独自ライセンス） |
| [libiamf](https://github.com/AOMediaCodec/libiamf) 準拠試験ベクター | IAMF デコードの照合（`tests/fixtures/iamf/`） | `tools/audio-validator/fetch-conformance.sh`（SHA-256 を検証） | `67eaf127c78e4ca02f84c187a1511e731a459ad4` | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [iamf-tools](https://github.com/AOMediaCodec/iamf-tools) | IAMF 構文の参照（コードは取り込んでいない） | — | v4.0.0 以降 | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | WAV / FLAC の読込（`crates/music-decode`） | crates.io | 0.5 | MPL-2.0 |
| [hound](https://github.com/ruuda/hound) | WAV の書き出し | crates.io | 3.5 | Apache-2.0 |

AOM の成果物を配布物に含める場合は、各リポジトリの `LICENSE` と `PATENTS` を同梱する。
Cargo の依存（crates.io）のライセンス一覧は、配布前に `cargo about` などで生成して確認する。
