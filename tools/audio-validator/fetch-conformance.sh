#!/usr/bin/env bash
# libiamf の公式準拠試験ベクターを、固定コミットから tests/fixtures/iamf/conformance/ へ取得する。
# 対象と SHA-256 は tests/fixtures/iamf/conformance.json に記載している（取得したファイルは Git の管理対象外）。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
manifest="$root/tests/fixtures/iamf/conformance.json"
dest="$root/tests/fixtures/iamf/conformance"
commit="$(sed -n -E 's/.*"commit": *"([0-9a-f]+)".*/\1/p' "$manifest" | head -n 1)"
base="https://raw.githubusercontent.com/AOMediaCodec/libiamf/$commit/tests"

if command -v sha256sum >/dev/null 2>&1; then
  sha() { sha256sum "$1" | cut -d ' ' -f 1; }
else
  sha() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
fi

mkdir -p "$dest"
# "file" / "reference" と、その直後の "sha256" を組にして読む
sed -n -E 's/.*"(file|reference)": *"([^"]*)".*/\2/p; s/.*"sha256": *"([0-9a-f]*)".*/\1/p' "$manifest" |
  paste - - |
  while read -r name expected; do
    path="$dest/$name"
    if [ -f "$path" ] && [ "$(sha "$path")" = "$expected" ]; then
      echo "取得済み  $name"
      continue
    fi
    echo "取得中    $name"
    curl -fsSL --retry 3 -o "$path.part" "$base/$name"
    actual="$(sha "$path.part")"
    if [ "$actual" != "$expected" ]; then
      rm -f "$path.part"
      echo "SHA-256 が一致しません: $name（期待 $expected、実際 $actual）" >&2
      exit 1
    fi
    mv "$path.part" "$path"
  done
echo "完了: $dest"
