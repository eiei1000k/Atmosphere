# IAMF の描画

IAMF（Immersive Audio Model and Formats。Eclipsa Audio の中身）の `.iamf` を、
AOMedia の参照実装 [libiamf](https://github.com/AOMediaCodec/libiamf) で復号・描画する。

## 構成

```
crates/iamf-sys/    libiamf の FFI（src/ffi.rs）と安全な包み（src/decoder.rs）
hosts/offline/      iamf-info / iamf-render（src/iamf.rs）
tests/fixtures/iamf/  libiamf の試験ベクター 3 本
```

- unsafe は `iamf-sys` の中だけに置く（ワークスペースの `unsafe_code = "forbid"` は `iamf-sys` だけ継承しない）。
- FFI は手書き。bindgen を使わないのは、開発機（Mac・Windows）に libclang を要求しないため。
  構造体の配置は `ffi::tests` で C 側の値と照合している。
- libiamf は共有ライブラリとしてリンクする。libiamf の共有ライブラリは Opus・fdk-aac・FLAC・
  バイノーラル描画器（oar / OBR、Abseil を含む）を静的に取り込んでいて、依存はこれ 1 つで済む。
  静的リンクは 60 本近いライブラリを並べる必要があるため見送った。
- libiamf が見つからなければ `iamf_linked` を立てずにビルドし、`iamf_sys::is_available()` が `false`、
  各関数が `Error::Unavailable` を返す。CI と libiamf の無い開発機を止めないため。

## libiamf の見つけ方（`crates/iamf-sys/build.rs`）

| 環境変数 | 意味 |
|---|---|
| `IAMF_LIB_DIR` | ビルド済みの共有ライブラリのあるディレクトリ。`OUT_DIR` へ写してからリンクする |
| `IAMF_SOURCE_DIR` | libiamf のソース（リポジトリ直下か `code/`）。`cmake` クレートで共有ライブラリを作る。`code/dep_codecs/lib` にビルド済みコーデックがあれば再ビルドしない |
| `IAMF_CMAKE_ARGS` | `IAMF_SOURCE_DIR` のときに追加する `-DKEY=VALUE`（空白区切り） |
| `IAMF_REQUIRED=1` | 見つからなければビルドを失敗させる |

`atmosphere-offline` は実行ファイルへ検索パス（rpath）を埋め込み、Windows では `iamf.dll` を実行ファイルの隣へ写すため、
`target/*/atmosphere-offline` を直接起動しても libiamf が見つかる。配布物を作るときは共有ライブラリを同梱すること。

## 出力

- 出力は 32 bit 整数で受け取り、浮動小数（±1.0）へ変換してから WAV（32 bit float）に書く。
- 既定は libiamf の `iamfdec` と同じ（48 kHz、ピークリミッター -1 dBFS、ラウドネス正規化なし）。
- `--layout` は `stereo`・`binaural`・`mono`・`5.1`・`5.1.2`・`5.1.4`・`7.1`・`7.1.2`・`7.1.4`・`3.1.2`・`9.1.6`・`7.1.5.4`・`22.2`・`ss-a`〜`ss-j`。

## 検証で分かったこと

- `iamf-render` の出力は、同じ libiamf の `iamfdec -d 32` とビット一致した
  （試験ベクター 000002・000046・000061・000089・000220・000900 × stereo・binaural・7.1.4）。
- **バイノーラルになるかどうかは素材側のメタデータで決まる。** ミックスプレゼンテーションの
  `headphones_rendering_mode` が 0（ステレオ）のチャンネルベース要素は、バイノーラルを指定しても
  ステレオへのダウンミックスと同じ出力になる（oar の `audio_element_renderer.c` で明示的にステレオへ切り替えている）。
  この切り替えはチャンネルベースだけが対象で、アンビソニックス・オブジェクトはバイノーラル描画される
  （実データではアンビソニックス 000046 とオブジェクト 000900 で確認）。
  → 制作アプリから IAMF を書き出すときは、ヘッドホンで立体的に聞かせたいチャンネルベースのステムに
  `headphones_rendering_mode = 1`（world-locked バイノーラル）を設定する必要がある。
- libiamf の試験ベクターに付いている iamf-tools の描画結果とは、レベルはほぼ一致する（RMS 差 1% 未満）が
  ビット一致はしない（7.1.4 Opus で SNR 約 15 dB、相関 0.91〜0.995）。Opus デコーダーの版と描画器の違いによるものとみているが未確認。
- バイノーラル描画器（OBR）は初回に Abseil のログを標準エラーへ出す。

## 未対応・次の段階

- Runtime への統合（`iamf-backend`）。ブロック単位で復号して music-dsp のミキサーへ渡す。
- 頭部追従（`IAMF_decoder_enable_head_tracking` / `set_head_rotation`）は FFI だけ用意し、包みには未実装。
- MP4（`.mp4` に格納された IAMF）の読込。
- macOS・Windows でのビルド確認。
