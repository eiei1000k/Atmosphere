# Atmosphere（Unity パッケージ）

`com.eiei1000k.atmosphere` — Atmosphere の再生コア（Rust）を Unity から使うためのパッケージ。
制作アプリと同じ `.improj` を、同じ再生コアで鳴らす。

> 準備中（v0.2）。今はパッケージの枠と、ネイティブライブラリを置く手順だけがある。
> 進め方は仕様書の第 7 章「Unity 連携」を参照。

## 対象

- Unity 6.3 LTS（まず Mac で検証）
- 出力のサンプルレートは 48 kHz にそろえる（Project Settings > Audio > System Sample Rate）。
  再生コアにサンプルレート変換が入るまでの制限

## 入れ方（開発中）

1. リポジトリの最上位で `tools/unity/build-native.sh` を実行し、`Runtime/Plugins/macOS/libatmosphere.dylib` を作る
2. Unity の Package Manager で「Install package from disk...」を選び、このフォルダーの `package.json` を指定する

## 構成

```
package.json
Runtime/
  Atmosphere.Runtime.asmdef   アセンブリ（unsafe 可、名前空間 Atmosphere.Unity）
  MusicInstance.cs            .improj を開き、OnAudioFilterRead で描画する（未実装）
  MusicParameterBinder.cs     ゲームの値をパラメーターへ送る（未実装）
  MusicTriggerEmitter.cs      ゲームの出来事を Trigger として送る（未実装）
  MusicDirector.cs            再生状況と遷移ログをゲーム側へ知らせる（未実装）
  Plugins/macOS/              libatmosphere.dylib（ビルドして置く）
```
