# Atmosphere

Unity 向けの IAMF（Eclipsa Audio）対応インタラクティブミュージック制作ツール。
制作アプリ・Rust 製再生コア・バンクコンパイラー・Unity SDK を 1 つのリポジトリで管理し、
制作アプリと Unity が **同じバンクを同じ再生コアで** 処理する。

楽曲プロジェクト（素材・ステム・制御データ）は別リポジトリ [Melodeate](../Melodeate) で管理する。

## 現在の到達点

| 段階 | 内容 | 状態 |
|---|---|---|
| ① 音楽同期 | `music-core`・`hosts/offline`・`tests/scenarios` | 完了。48kHz・120 BPM・4/4 で曲頭直後の NextBar 要求が 96,000 フレーム目で発火 |
| ② ステム再生 | `music-dsp`・`music-decode`・`music-runtime` | オフライン描画と、制作アプリからのデスクトップ試聴（CPAL、48 kHz 機器のみ） |
| ③ IAMF 成立性 | `iamf-backend`・`iamf-sys`・`tools/audio-validator` | LPCM・チャンネルベースのデコードと、ステレオ / 各スピーカー配置 / バイノーラル描画。公式準拠試験ベクター 10 照合に合格。`iamf-sys`（libiamf 経由）で Opus / FLAC / AAC・Ambisonics・スケーラブル構成もオフライン描画可。ストリーミング・シーク・ループは未着手 |
| ④ Unity 成立性 | `music-ffi`・`bindings`・`integrations/unity` | C ABI と C# バインディングの最初の版（制作アプリが使用）。Unity 側は未着手 |
| ⑤ 制作・書き出し | `music-project`（済）・`music-bank`・`bank-compiler`・`apps/authoring` | `.improj` v1 の読込・検証。制作アプリは開く・確認・試聴まで（編集は未着手） |
| ⑥ 公開品質 | `music-stream`・`packaging`・CI | CI（Rust）のみ |

## 必要なもの

- [rustup](https://rustup.rs/)（`rust-toolchain.toml` の版が自動で入る）
- macOS は Xcode Command Line Tools、Windows は MSVC Build Tools
- 制作アプリ: [.NET 10 SDK](https://dotnet.microsoft.com/download)（Linux は ALSA の開発パッケージ `libasound2-dev` も必要）

## 初回ビルドと確認

```sh
cargo test --workspace --locked
```

日常の確認コマンド:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## オフライン実行器

出力機器を使わずに、同じ Runtime をシナリオどおりに動かして遷移ログと WAV を作る。

```sh
# 編集形式の検証
cargo run -p atmosphere-offline -- validate ../Melodeate/SubsurfaceDrift/SubsurfaceDrift.improj

# 音声なしでシナリオを実行し、遷移ログと期待結果を照合
cargo run -p atmosphere-offline -- simulate tests/scenarios/01-next-bar-120bpm.json

# 描画して WAV と遷移ログを書き出す（素材が無いステムは仮音源＝拍ごとのガイド音）
cargo run --release -p atmosphere-offline -- render \
  samples/authoring/BossBattle/Scenarios/Phase2ToVictory.json \
  --out out/boss.wav --log out/boss.json

# シナリオをまとめて試験
cargo run -p atmosphere-offline -- test tests/scenarios ../Melodeate/BossBattle/Scenarios
```

## 制作アプリ

Avalonia（macOS・Windows・Linux）製。`.improj` を開き、状態グラフ・遷移・区間・素材を確認しながら、
パラメーターと Trigger を送って試聴する。遷移の判断と音声はすべて Rust の再生コア（`crates/music-ffi`
の C ABI 経由）が行うため、オフライン実行器や Unity と同じ結果になる。

```sh
apps/authoring/Authoring.sh samples/authoring/BossBattle/BossBattle.improj
```

- ビルド時に `cargo build -p music-ffi` が走り、`libatmosphere.dylib` / `atmosphere.dll` / `libatmosphere.so` が出力フォルダーへ置かれる
- 「1 小節進める」は音を出さずに処理する（出力機器が無くても遷移を確かめられる）
- 試聴はプロジェクトと同じサンプルレート（既定 48 kHz）の出力機器のみ（サンプルレート変換は未実装）
- 画面の確認: `dotnet run --project apps/authoring/tests/Authoring.Snapshot -- <.improj> out/snapshots`

## IAMF（Eclipsa Audio）の確認

```sh
# 公式準拠試験ベクターを取得して照合（初回のみ取得が必要）
tools/audio-validator/fetch-conformance.sh
cargo run --release -p audio-validator -- conformance

# IAMF ファイルの中身を見る / ヘッドホン向けに書き出す
cargo run --release -p audio-validator -- info <file.iamf>
cargo run --release -p audio-validator -- decode <file.iamf> --layout binaural --out out/binaural.wav
```

### libiamf 経由の描画（Opus / FLAC / AAC・Ambisonics など、`iamf-sys`）

[libiamf](https://github.com/AOMediaCodec/libiamf) を共有ライブラリとしてリンクすると、`iamf-backend` が未対応の素材も
オフライン実行器で描画できる。libiamf が無くてもビルドと試験は通る（この機能だけ無効になり、該当する試験は飛ばされる）。

```sh
# A. ソースからビルドしてリンクする（CMake 3.28 以上。初回はコーデックを取得して数分かかる）
git clone https://github.com/AOMediaCodec/libiamf ../libiamf
git -C ../libiamf submodule update --init --recursive
export IAMF_SOURCE_DIR=$PWD/../libiamf
# B. ビルド済みを使う（libiamf.so / libiamf.dylib / iamf.dll + iamf.lib のあるディレクトリ）
export IAMF_LIB_DIR=/path/to/libiamf/lib

tools/audio-validator/fetch-conformance.sh   # 試験素材の取得（初回のみ）
cargo run --release -p atmosphere-offline -- iamf-info tests/fixtures/iamf/conformance/test_000046.iamf
# 配置を複数指定すると out/hoa.stereo.wav、out/hoa.binaural.wav のように分けて書き出す
cargo run --release -p atmosphere-offline -- iamf-render tests/fixtures/iamf/conformance/test_000046.iamf \
  --out out/hoa.wav --layout stereo,binaural,7.1.4
```

詳細は [IAMF 対応](docs/architecture/iamf.md)。

## 構成

```
crates/
  music-models/    ID、フレーム位置、テンポ・拍子・音楽グリッド、同期点
  music-core/      音楽時計、状態遷移、同期スケジューラー、遷移ログ
  music-project/   .improj の読込・検証・コンパイル
  music-decode/    WAV / FLAC の読込（Symphonia）
  music-dsp/       ミキサー（ゲイン、フェード、ループ）
  music-runtime/   コア・DSP・素材の組み立て、仮音源
  iamf-backend/    IAMF の解析・LPCM デコード・ROAR による描画
  iamf-sys/        libiamf（IAMF 復号・描画）の FFI と最小限の安全な包み
  music-ffi/       再生コアの C ABI（libatmosphere）と試聴出力（CPAL）
apps/authoring/    制作アプリ（C#・Avalonia）
bindings/          C ヘッダーと C# バインディング
hosts/offline/     オフライン実行器（atmosphere-offline）
tools/audio-validator/  IAMF の解析・デコード、WAV 比較、公式準拠試験ベクターとの照合
tests/
  fixtures/        試験用プロジェクト、IAMF 準拠試験ベクターの一覧
  scenarios/       入力イベントと期待する遷移
samples/authoring/BossBattle/   開いて編集できるサンプルプロジェクト
schemas/           .improj とシナリオの JSON Schema
docs/              設計・形式・対応表
```

空のディレクトリ（`integrations/unity` など）は後続段階で実装する。

## 文書

- [再生ランタイム設計](docs/architecture/runtime.md)
- [IAMF 対応](docs/architecture/iamf.md)・[照合結果](docs/compatibility/iamf-conformance.md)
- [外部の成果物とライセンス](third_party/README.md)
- [編集形式とシナリオ形式](docs/formats/project.md)
- [検証済みの組み合わせ](docs/compatibility/README.md)

## ライセンス

[MIT](LICENCE-MIT) と [Apache-2.0](LICENCE-APACHE) のデュアルライセンス（`MIT OR Apache-2.0`）。使う側がどちらかを選べる。
依存する外部の部品にはそれぞれのライセンスがある（Symphonia は MPL-2.0 など）。[外部の成果物とライセンス](third_party/README.md) を参照。
