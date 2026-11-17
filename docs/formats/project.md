# 編集形式（.improj v1）とシナリオ形式

どちらも UTF-8 の JSON。JSON Schema は `schemas/` にある。JSON にはコメントがないため、
主要な要素は `note` に説明を書ける。未知のキーはエラーになる（綴りの誤りを見逃さないため）。

## 楽曲プロジェクトのフォルダー

```
BossBattle/
├── BossBattle.improj         状態・遷移・素材参照の唯一の定義元
├── Graphs/Boss.imgraph       状態グラフ画面のノード配置のみ（任意）
├── Audio/Stems/*.wav         同じ開始位置・長さ・48 kHz で書き出したステム
├── Audio/Stingers/*.wav
├── Audio/Immersive/*.iamf    空間素材（IAMF 対応後）
├── Scenarios/*.json          試聴・回帰試験用のイベント列
├── Cache/                    再生成できる解析結果（Git 対象外）
└── Builds/<target>/          bank-compiler の出力（未実装）
```

## .improj

| キー | 内容 |
|---|---|
| `format`, `version` | `"atmosphere.project"`, `1` |
| `name`, `note`, `key` | 表示用 |
| `sampleRate` | 既定 48000 |
| `tempo` | `{ "bpm": 96, "timeSignature": [4, 4] }`。BPM は四分音符基準 |
| `stems[]` | `{ "id", "path" }`。パスはプロジェクトファイルからの相対パス |
| `parameters[]` | `{ "id", "type": "float" \| "integer" \| "boolean", "min", "max", "default" }` |
| `triggers[]` | `{ "id" }` |
| `segments[]` | `{ "id", "lengthBars", "loopBars": [開始, 終了], "markers": [{ "id", "bar", "beat" }] }` |
| `layers[]` | `{ "id", "segment", "stem", "gainDb" }` |
| `states[]` | `{ "id", "segment", "layers": [...], "minDwellBars" }` |
| `initialState` | 開始状態の ID |
| `transitions[]` | `{ "id", "from", "to", "when", "sync", "priority", "hysteresis", "fadeOutMs", "fadeInMs", "stinger" }` |
| `layerRules[]` | `{ "layer", "states", "when", "hysteresis", "sync", "fadeInMs", "fadeOutMs" }` |
| `stingers[]` | `{ "id", "stem", "gainDb" }` |
| `stingerRules[]` | `{ "trigger", "stinger", "states", "sync" }` |

- 小節番号は DAW と同じ **1 始まり**。`"loopBars": [1, 32]` は 1〜32 小節目（両端を含む）。
- `from` を省略するか `"*"` にすると、すべての状態から遷移できる。
- `when` は `{ "trigger": "id" }`、`{ "parameter": "id", "atLeast": 0.5 }`、
  `{ "parameter": "id", "atMost": 48 }` のいずれか。レイヤー規則はパラメーター条件のみ。
- `sync` は `immediate` / `nextBeat` / `nextBar`（既定）/ `nextPhrase:<小節数>` / `marker:<id>`。
- 状態の `layers` と、レイヤー規則の対象状態は、そのレイヤーと同じ区間を使う必要がある。
- 検証はすべての問題を `transitions[2].to` のような位置つきで報告する。素材ファイルが
  無いことは警告にとどめ、仮音源で試聴できる。

## シナリオ

| キー | 内容 |
|---|---|
| `format`, `version` | `"atmosphere.scenario"`, `1` |
| `project` | シナリオファイルからの相対パス |
| `until` | この位置の直前まで実行する |
| `blockSize` | 描画のブロック長（既定 256）。結果はブロック長に依存しない |
| `events[]` | `{ "at": 時刻, "trigger": "id" }` または `{ "at": 時刻, "parameter": "id", "value": 0.8 }` |
| `expect[]` | `{ "event", "name", "at" }`。記載順に遷移ログの中から見つかる必要がある |
| `expectAbsent[]` | 起きてはいけない記録 |

時刻は `{ "frame": 96000 }`、`{ "seconds": 2.5 }`、`{ "bar": 3, "beat": 2.5 }` のいずれか
（`offsetFrames` で前後にずらせる）。小節・拍はプロジェクトのテンポで数えた曲頭からの位置。

### 遷移ログのイベント名

`parameterChanged`, `triggerReceived`, `transitionScheduled`, `transitionReplaced`,
`transitionIgnored`, `transitionCancelled`, `transitionDeferred`, `segmentStarted`,
`stateChanged`, `layerScheduled`, `layerOn`, `layerOff`, `layerCancelled`,
`stingerScheduled`, `stingerStarted`, `stingerDropped`

同じフレームでは「旧区間のレイヤー停止 → 区間開始 → 状態変化 → 新しいレイヤー → Stinger」の順に記録される。

### 理由（`reason`）

| 値 | 意味 |
|---|---|
| `lowerPriority` | 予約済みの遷移の優先度以下 |
| `alreadyInState` | すでにその状態 |
| `conditionReleased` | パラメーター条件が外れた |
| `supersededByTransition` | 遷移が先に予約され、旧状態向けの変化が不要になった |
| `reverted` | 実行前に元の状態へ戻った |
| `loopDetected` | 同一フレームで遷移が循環した |
| `minDwell` | 最低滞在時間を満たしていない |
| `markerUnreachable:<id>` | Marker に到達しないため次の小節へ代替 |
