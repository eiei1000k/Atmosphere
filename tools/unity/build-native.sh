#!/usr/bin/env bash
# 再生コアのネイティブライブラリ（crates/music-ffi、cdylib）をビルドし、
# Unity パッケージの Runtime/Plugins/ へコピーする。
#
#   tools/unity/build-native.sh [--debug] [--universal]
#
#   --debug      デバッグビルド（既定は Release）
#   --universal  Mac のみ。Apple シリコン（arm64）と Intel（x86_64）を 1 ファイルにまとめる
#
# コピーしたあとは Unity エディターを再起動すること。
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
plugins_dir="$repo_root/integrations/unity/Packages/com.eiei1000k.atmosphere/Runtime/Plugins"

profile="release"
universal=0
for arg in "$@"; do
  case "$arg" in
    --debug) profile="debug" ;;
    --universal) universal=1 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) echo "不明な引数: $arg" >&2; exit 2 ;;
  esac
done

cargo_flags=(-p music-ffi --locked)
if [[ "$profile" == "release" ]]; then
  cargo_flags+=(--release)
fi

cd "$repo_root"

case "$(uname -s)" in
  Darwin)
    lib="libatmosphere.dylib"
    dest_dir="$plugins_dir/macOS"
    if [[ "$universal" == 1 ]]; then
      targets=(aarch64-apple-darwin x86_64-apple-darwin)
      rustup target add "${targets[@]}"
      inputs=()
      for t in "${targets[@]}"; do
        cargo build "${cargo_flags[@]}" --target "$t"
        inputs+=("target/$t/$profile/$lib")
      done
      mkdir -p "$dest_dir"
      lipo -create "${inputs[@]}" -output "$dest_dir/$lib"
    else
      cargo build "${cargo_flags[@]}"
      mkdir -p "$dest_dir"
      cp "target/$profile/$lib" "$dest_dir/$lib"
    fi
    # Apple シリコンでは署名の無いライブラリを読み込めないため、ローカル用の署名を付け直す
    codesign --force --sign - "$dest_dir/$lib"
    ;;
  *)
    echo "今は Mac のみ対応（Windows は後で追加）: $(uname -s)" >&2
    exit 1
    ;;
esac

echo "コピーしました: ${dest_dir#"$repo_root"/}/$lib"
echo "Unity エディターを開いている場合は再起動してください。"
