# ネイティブライブラリの置き場所

Rust の再生コア（`crates/music-ffi`、cdylib）をビルドしたものをここへ置く。
ビルド済みのライブラリはリポジトリに入れない（`.gitignore` で除外）。

| 機器 | 置く場所 | ファイル |
|---|---|---|
| Mac（Apple シリコン・Intel） | `macOS/` | `libatmosphere.dylib` |
| Windows（x64） | `Windows/x86_64/`（未対応） | `atmosphere.dll` |

Mac では、リポジトリの最上位で次を実行するとビルドしてここへコピーする。

```sh
tools/unity/build-native.sh            # この Mac の CPU 用（Release）
tools/unity/build-native.sh --universal  # Apple シリコンと Intel の両方を 1 ファイルに
```

ライブラリを作り直したら Unity エディターを再起動する（読み込み済みのネイティブライブラリは差し替わらない）。

初めて読み込んだとき、Unity が `libatmosphere.dylib.meta` を作る。Inspector で
「Editor」と「Standalone（macOS）」が有効になっていることを確かめ、`.meta` はリポジトリに入れる
（Git の URL から入れたとき、`.meta` が無いパッケージは読み込めないため）。
