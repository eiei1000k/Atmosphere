# 外部の成果物

| 名前 | 用途 | 入手方法 | 版 / commit | ライセンス |
|---|---|---|---|---|
| [aom-roar](https://github.com/AOMediaCodec/roar)（ROAR） | IAMF の描画（`crates/iamf-backend`） | crates.io の依存として取得 | 1.1.0 | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [libiamf](https://github.com/AOMediaCodec/libiamf) | `crates/iamf-sys` からの任意リンク（共有ライブラリ。リポジトリには含めない） | `IAMF_LIB_DIR` か `IAMF_SOURCE_DIR` | `67eaf127c78e4ca02f84c187a1511e731a459ad4` で確認（Opus 1.4・fdk-aac 2.0.3・FLAC 1.4.2・oar を同梱） | BSD 3-Clause Clear + AOM Patent License 1.0（fdk-aac は独自ライセンス） |
| [libiamf](https://github.com/AOMediaCodec/libiamf) 準拠試験ベクター | IAMF デコードの照合（`tests/fixtures/iamf/`） | `tools/audio-validator/fetch-conformance.sh`（SHA-256 を検証） | `67eaf127c78e4ca02f84c187a1511e731a459ad4` | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [iamf-tools](https://github.com/AOMediaCodec/iamf-tools) | IAMF 構文の参照（コードは取り込んでいない） | — | v4.0.0 以降 | BSD 3-Clause Clear + AOM Patent License 1.0 |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | WAV / FLAC の読込（`crates/music-decode`） | crates.io | 0.5 | MPL-2.0 |
| [hound](https://github.com/ruuda/hound) | WAV の書き出し | crates.io | 3.5 | Apache-2.0 |
| [cpal](https://github.com/RustAudio/cpal) | 試聴出力（`crates/music-ffi`） | crates.io | 0.18 | Apache-2.0 |

AOM の成果物を配布物に含める場合は、各リポジトリの `LICENSE` と `PATENTS` を同梱する。
Cargo の依存（crates.io）のライセンス一覧は、配布前に `cargo about` などで生成して確認する。

## 配布物に入るもの

Atmosphere 自体は `MIT OR Apache-2.0`（ルートの `LICENCE` を参照）。

Unity 用ライブラリ（`music-ffi`）に入る外部クレートは、2026-12-21 時点の `Cargo.lock` で 101 個。
ほとんどが MIT / Apache-2.0 / Zlib / BSD / Unlicense / Unicode-3.0 で、MPL-2.0 は Symphonia 一式（7 クレート）だけ。
`aom-roar` は `iamf-backend` と `tools/audio-validator` だけで使い、Unity 用ライブラリには入らない。

ライブラリ（dylib など）を配るときは次を添える。

- 各部品の著作権表示とライセンス文（`cargo about generate` などで一覧を作る）
- Symphonia（MPL-2.0）は改変せずに使っている。ソースの入手先（https://github.com/pdeljanov/Symphonia）と MPL-2.0 の文面を示す
- libiamf を同梱する場合は、AOM の `LICENSE`・`PATENTS` に加えて fdk-aac の独自ライセンスを確認する
