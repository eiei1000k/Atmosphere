# 変更履歴

形式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に準じる。
バンク形式・編集形式・C ABI・製品の版はそれぞれ別に管理する。

## [未リリース]

### 追加（段階③ IAMF 成立性）

- `iamf-backend`: IAMF の OBU・記述子・パラメーターブロックの解析、LPCM の復号、
  ミックスゲイン（Step / Linear / Bezier）とトリミング、ROAR（`aom-roar` 1.1.0）による
  ステレオ・各スピーカー配置・バイノーラル描画、試験用の最小書き出し
- `audio-validator`: `info` / `decode` / `compare` / `conformance`
- libiamf の公式準拠試験ベクター 8 種・10 照合（取得スクリプトと SHA-256 付きの一覧）。すべて合格
- 文書: `docs/architecture/iamf.md`、`docs/compatibility/iamf-conformance.md`、`third_party/README.md`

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
