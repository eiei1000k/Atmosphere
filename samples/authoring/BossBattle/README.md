# BossBattle（サンプル）

Atmosphere の動作を確認するためのサンプルプロジェクト。120 BPM・4/4、8 小節ループ。

- `boss_hp`（0〜100）が 48 以下になると、次の小節頭から Tension を追加する（50 を超えると外す）
- `boss_defeated` で次の小節頭に Victory へ遷移し、Stinger を鳴らす。優先度 100 のため、
  同じ小節線に予約されていた Tension の追加は取り消される

音声素材は同梱していない。素材が無いステムは仮音源（拍ごとのガイド音）で試聴できる。

```sh
cargo run -p atmosphere-offline -- simulate samples/authoring/BossBattle/Scenarios/Phase2ToVictory.json
cargo run --release -p atmosphere-offline -- render samples/authoring/BossBattle/Scenarios/Phase2ToVictory.json --out out/boss.wav
```

作曲者が実際に制作するプロジェクトは Melodeate リポジトリの `BossBattle/` にある。
