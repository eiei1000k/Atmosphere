# 変更履歴

形式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に準じる。
バンク形式・編集形式・C ABI・製品の版はそれぞれ別に管理する。

## [未リリース]

### 追加（空間配置）

- `.improj` v1: `layers[].position` / `stingers[].position`（方位角・仰角・距離。向きは ITU-R BS.2051 / ADM と同じ）。省略可で、既存のプロジェクトはそのまま読める
- `music-dsp` / `music-runtime`: 配置した音源のステレオ試聴用定位（等パワーパン・後方減衰・距離減衰）と、試聴中の位置変更（20 ms のランプ）
- C ABI: `atm_session_set_layer_position` / `atm_session_set_stinger_position`（追加のみのため ABI 版は 1 のまま）
- 制作アプリ: 「空間配置」画面。上から見た図で音源をドラッグして配置し、仰角・距離を調整して `.improj` へ保存する

### 追加（段階③ IAMF 成立性）

- `iamf-backend`: IAMF の OBU・記述子・パラメーターブロックの解析、LPCM の復号、
  ミックスゲイン（Step / Linear / Bezier）とトリミング、ROAR（`aom-roar` 1.1.0）による
  ステレオ・各スピーカー配置・バイノーラル描画、試験用の最小書き出し
- `audio-validator`: `info` / `decode` / `compare` / `conformance`
- libiamf の公式準拠試験ベクター 8 種・10 照合（取得スクリプトと SHA-256 付きの一覧）。すべて合格
- 文書: `docs/architecture/iamf.md`、`docs/compatibility/iamf-conformance.md`、`third_party/README.md`
- `iamf-sys`: AOMedia libiamf の FFI と安全な包み（`decode` / `probe` / `Decoder`）。
  `IAMF_LIB_DIR`（ビルド済み）か `IAMF_SOURCE_DIR`（CMake でビルド）でリンクし、無ければ無効のままビルドできる
- `atmosphere-offline`: `iamf-info` / `iamf-render`（stereo・binaural・5.1〜9.1.6・7.1.4 ほか、`--mix`・`--rate`・リミッター・ラウドネス指定）
- 照合一覧に `extraFiles`（照合はせず他の試験で使う素材: 3 次アンビソニックス Opus・スケーラブル 5.1 Opus）

### 追加（段階①②）

- Cargo Workspace（Rust 1.97.0 固定、Edition 2024）
- `music-models`: 誤差の蓄積しない音楽グリッド（有理数演算・絶対拍番号基準）、同期点
- `music-core`: 状態遷移・レイヤー規則・Stinger のスケジューラー
  - 同期点: 即時 / 次拍 / 次小節 / 次フレーズ / Marker
  - 優先度（同順位は先着）、取り消し、最低滞在時間、ヒステリシス
  - 遷移ログ（固定容量）
- `music-project`: 編集形式 `.improj` v1 の読込・検証（全問題を位置つきで報告）・コンパイル
- `music-decode`: WAV / FLAC の読込
- `music-dsp`: 固定スロットのミキサー（線形フェード、ループ）
- `music-runtime`: ブロック途中の境界で描画を分割する Runtime、仮音源
- `atmosphere-offline`: `validate` / `simulate` / `render` / `test`
- 試験: 受け入れ条件①（96,000 フレーム）、小数 BPM での連続遷移、ボス戦の優先度ほか
- サンプル `samples/authoring/BossBattle`
- JSON Schema（プロジェクト・シナリオ）、CI（Rust）
