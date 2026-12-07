# IAMF 対応（段階③）

## 決定: デコードは Rust で自前実装、描画は ROAR

| 役割 | 採用 | 理由 |
|---|---|---|
| ビットストリーム解析・LPCM デコード | 自前実装（`crates/iamf-backend`） | 対象（LPCM・チャンネルベース）の範囲では数百行で済む。C ツールチェーン不要で、Unity 向けプラグインを Rust の 1 ライブラリにできる。音声スレッドでの確保を自分で管理できる |
| 描画（ステレオ・各スピーカー配置・バイノーラル） | [ROAR](https://github.com/AOMediaCodec/roar)（crates.io `aom-roar` 1.1.0） | AOM の Open Audio Renderer の公式 Rust 版。iamf-tools v4.0.0 の既定レンダラーで、バイノーラルはこれが唯一の経路。描画中にヒープ確保をしないことを上流が試験している |
| 正解との照合 | libiamf の公式準拠試験ベクター | `.iamf` と各レイアウトの正解 WAV が揃っている。実装と独立した基準になる |
| 構文の参照 | iamf-tools（`iamf/obu/`） | 参照エンコーダー兼デコーダー。構文の読み方を確認した |

引き継ぎ時点では libiamf（C）を再生候補としていたが、2026 年 10 月に ROAR が公開され、
バイノーラル描画を Rust だけで行えるようになったため方針を変えた。libiamf は照合役にとどめる。
Opus / FLAC / AAC・Ambisonics・スケーラブル構成などの `iamf-backend` が未対応の素材は、
`crates/iamf-sys`（libiamf への接続）でオフライン描画できる（下記「libiamf 経由の描画」）。

## 対応範囲

| 項目 | 状態 |
|---|---|
| OBU（ヘッダー、トリミング、拡張ヘッダー、冗長コピー） | 対応 |
| IA Sequence Header / Codec Config / Audio Element / Mix Presentation / Parameter Block / Audio Frame | 対応 |
| プロファイル | Simple・Base・Base-Advanced（チャンネルベースの範囲）で照合済み |
| コーデック | LPCM 16 / 24 / 32 bit（LE / BE）。Opus・FLAC・AAC は解析のみ |
| オーディオ要素 | チャンネルベースの単一層（Mono・Stereo・5.1・5.1.2・5.1.4・7.1・7.1.2・7.1.4・3.1.2・Binaural） |
| ミックス | 複数サブミックス・複数要素、要素 / 出力ミックスゲイン（既定値・Step・Linear・Bezier） |
| 出力 | ITU-R BS.2051 の各サウンドシステム、バイノーラル（要素の `headphones_rendering_mode` に従う） |
| 未対応 | スケーラブル（複数層）・デミックス・Recon Gain、シーンベース（Ambisonics）、オブジェクトベース、InterLinear / InterBezier、ラウドネス正規化、記述子の途中更新 |

## 処理の流れ

```
.iamf ─ OBU 分割 ─ 記述子 ─ ミックス選択（処理できる最初のもの、または指定）
         │
         ├ Parameter Block ─ パラメーター ID ごとの時間変化（連続、先頭から）
         └ Audio Frame ─ サブストリームごと ─ 時間単位ごとに:
              LPCM 復号 → ビットストリーム順を描画器順へ並べ替え（L R … C LFE → L R C LFE …）
              → 要素ミックスゲイン → ROAR（サブミックスごと）→ 出力ミックスゲイン → 加算
              → トリミング（先頭 / 末尾）→ インターリーブ出力
```

- パラメーターの時刻はトリミング前のサンプル位置で数える。
- 同じ `parameter_id` を要素ゲインと出力ゲインで共有している場合も、ブロックが無い区間の既定値は用途ごとに使い分ける。
- リミッターは既定で無効。出力がフルスケールを超えることがある（例: 7.1.4 → ステレオで +0.77 dBFS。
  ストリームのラウドネス情報にも同じピークが記録されている）。再生側（Runtime）でリミッターを掛ける。

## 照合結果

公式ベクター 8 種・10 照合がすべて合格（[docs/compatibility/iamf-conformance.md](../compatibility/iamf-conformance.md)）。

- 変換を伴わない経路（ステレオ → ステレオ、5.1 → 5.1、7.1.4 → 7.1.4）はビット完全一致
- ゲイン・ダウンミックス・バイノーラルは 16 bit で 1 LSB 程度の丸め差
- 正解が 16 bit でフルスケールを超えて頭打ちになっている箇所は、同じ範囲に揃えて比べる

```sh
tools/audio-validator/fetch-conformance.sh          # ベクターの取得（初回のみ）
cargo run --release -p audio-validator -- conformance
cargo run --release -p audio-validator -- info tests/fixtures/iamf/conformance/test_001102.iamf
cargo run --release -p audio-validator -- decode tests/fixtures/iamf/conformance/test_001102.iamf \
  --layout binaural --out out/binaural.wav
```

## 次の段階

1. **ストリーミング化**: 時間単位ごとに描画する API にし、Runtime の音声コールバックから呼べるようにする（確保なし・ブロック長の違いを吸収）。1 ブロックあたりの処理時間（p99・最大）を測る
2. **シーク・ループ**: 時間単位の境界でのシーク、ループ範囲の再生、ループ継ぎ目の確認
3. **2 ストリームの遷移**: 区間の切り替えに合わせて IAMF 素材同士をフェードする
4. **Runtime への統合**: `.improj` で IAMF 素材をレイヤー / 区間として扱う
5. **Eclipsa Audio**: ブランド使用条件を、ここに記した機能の対応表とは別に確認する

## libiamf 経由の描画（`iamf-sys`）

`crates/iamf-sys` は libiamf の手書き FFI（`src/ffi.rs`）と、unsafe を閉じ込めた包み（`src/decoder.rs`。`decode` / `probe` / `Decoder`）。
`atmosphere-offline` の `iamf-info` / `iamf-render` から使う。用途は、`iamf-backend` の対応範囲外の素材の試聴と、
`iamf-backend` の結果を libiamf と突き合わせること。再生経路（Runtime・Unity）は引き続き `iamf-backend` を想定する。

- ワークスペースの `unsafe_code = "forbid"` は `iamf-sys` だけ継承しない。
- FFI は手書き（開発機に libclang を要求しないため）。構造体の配置は `ffi::tests` で C 側（Linux x86_64・gcc）の値と照合している。
- libiamf は共有ライブラリとしてリンクする。共有ライブラリは Opus・fdk-aac・FLAC・バイノーラル描画器（oar / OBR、Abseil）を
  静的に取り込んでいて、依存はこれ 1 つで済む（静的リンクは 60 本近いライブラリを並べる必要があるため見送った）。
- 見つからなければ `iamf_linked` を立てずにビルドし、`iamf_sys::is_available()` が `false`、各関数が `Error::Unavailable` を返す。

| 環境変数 | 意味 |
|---|---|
| `IAMF_LIB_DIR` | ビルド済みの共有ライブラリのあるディレクトリ。`OUT_DIR` へ写してからリンクする |
| `IAMF_SOURCE_DIR` | libiamf のソース（リポジトリ直下か `code/`）。`cmake` クレートで共有ライブラリを作る。`code/dep_codecs/lib` にビルド済みコーデックがあれば再ビルドしない |
| `IAMF_CMAKE_ARGS` | `IAMF_SOURCE_DIR` のときに追加する `-DKEY=VALUE`（空白区切り） |
| `IAMF_REQUIRED=1` | 見つからなければビルドを失敗させる |

`atmosphere-offline` は実行ファイルへ rpath を埋め込み、Windows では `iamf.dll` を実行ファイルの隣へ写す。配布物には共有ライブラリを同梱すること。

出力は libiamf から 32 bit 整数で受け取って ±1.0 の浮動小数に直す。既定は `iamfdec` と同じ（48 kHz、ピークリミッター -1 dBFS、
ラウドネス正規化なし。`--no-limiter` で `iamf-backend` と同じリミッターなしにできる）。
`--layout` は `stereo`・`binaural`・`mono`・`5.1`・`5.1.2`・`5.1.4`・`7.1`・`7.1.2`・`7.1.4`・`3.1.2`・`9.1.6`・`7.1.5.4`・`22.2`・`ss-a`〜`ss-j`。

確認したこと（2026-12-07、Linux x86_64）:

- `iamf-render` の出力は、同じ libiamf の `iamfdec -d 32` とビット一致した
  （試験ベクター 000002・000046・000061・000089・000220・000900 × stereo・binaural・7.1.4）。
- チャンネルベース要素は、ミックスの `headphones_rendering_mode` が 0 だとバイノーラルを指定してもステレオダウンミックスと同一になる
  （oar の `audio_element_renderer.c` で明示的に切り替えている）。アンビソニックス・オブジェクトはこの切り替えの対象外でバイノーラル描画される
  （000046・000900 で確認）。制作アプリの書き出しでは、ヘッドホンで立体的に聞かせたいステムに 1 を設定する必要がある。
- libiamf と、ベクター付属の正解 WAV（iamf-tools）はビット一致しない（7.1.4 Opus の 000220 で SNR 約 15 dB、相関 0.91〜0.995、レベル差 1% 未満）。
  Opus デコーダーと描画器の違いとみているが未確認。
- バイノーラル描画器（OBR）は初回に Abseil のログを標準エラーへ出す。

## 出典とライセンス

- ROAR: BSD 3-Clause Clear + Alliance for Open Media Patent License 1.0
- libiamf 準拠試験ベクター: 同上（取得のみ。リポジトリには含めない）
- 詳細は [third_party/README.md](../../third_party/README.md)
