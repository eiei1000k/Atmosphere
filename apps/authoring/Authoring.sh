#!/bin/sh
# 制作アプリを起動する。Rust の再生コア（crates/music-ffi）もビルド時に cargo でビルドされる。
#   apps/authoring/Authoring.sh                       # 空の画面から
#   apps/authoring/Authoring.sh path/to/Project.improj  # プロジェクトを開いて起動
# リリース版: CONFIGURATION=Release apps/authoring/Authoring.sh
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
project=""
if [ $# -gt 0 ]; then
  project="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
fi
exec dotnet run --project "$here/src/Authoring.App/Authoring.App.csproj" \
  -c "${CONFIGURATION:-Debug}" -- ${project:+"$project"}
