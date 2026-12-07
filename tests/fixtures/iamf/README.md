# IAMF 試験素材

[AOMediaCodec/libiamf](https://github.com/AOMediaCodec/libiamf) の `tests/`（コミット
`67eaf127c78e4ca02f84c187a1511e731a459ad4`）から、小さく性質の違う 3 本をそのまま写したもの。
ライセンスは同梱の [LICENSE.libiamf](LICENSE.libiamf)（BSD 3-Clause Clear、Alliance for Open Media）。

| ファイル | 内容 | 長さ |
|---|---|---|
| `test_000002.iamf` | ステレオ・LPCM 16 kHz（何もしない Parameter Block 付き） | 0.5 秒 |
| `test_000046.iamf` | 3 次アンビソニックス（16 ch）・Opus | 0.5 秒 |
| `test_000061.iamf` | 2 層のスケーラブル 5.1・Opus（Demixing Parameter Block 付き） | 0.5 秒 |

いずれもミックスの `headphones_rendering_mode` は 0（ステレオ扱い）。
そのため libiamf の仕様どおり、チャンネルベース（000002・000061）はバイノーラル指定でもステレオと同じ出力になり、
アンビソニックス（000046）だけがバイノーラル描画される。

> 素材本体（`.iamf`）は Git LFS 管理。まだ LFS に上がっていない場合は、上記コミットの libiamf `tests/` から
> 3 本をここへ写して `git add`（LFS 経由）すること。素材が無いあいだは IAMF の試験は飛ばされる。
