//! libiamf の探索とリンク。
//!
//! 次の順に探す。どれも見つからなければ libiamf なしでビルドし、
//! 実行時に `Error::Unavailable` を返す（ワークスペース全体のビルドと CI を止めないため）。
//!
//! 1. `IAMF_LIB_DIR`    … ビルド済み共有ライブラリ（libiamf.so / libiamf.dylib / iamf.dll + iamf.lib）のあるディレクトリ
//! 2. `IAMF_SOURCE_DIR` … libiamf のソース（`code/` か、その親のリポジトリ直下）。CMake で共有ライブラリを作る
//!
//! `IAMF_REQUIRED=1` のときは見つからなければビルドを失敗させる。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    for var in [
        "IAMF_LIB_DIR",
        "IAMF_SOURCE_DIR",
        "IAMF_REQUIRED",
        "IAMF_CMAKE_ARGS",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    println!("cargo:rustc-check-cfg=cfg(iamf_linked)");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let found = if let Some(dir) = env::var_os("IAMF_LIB_DIR") {
        let dir = PathBuf::from(dir);
        println!("cargo:rerun-if-changed={}", dir.display());
        Some(dir)
    } else {
        env::var_os("IAMF_SOURCE_DIR").map(|src| build_from_source(Path::new(&src)))
    };

    let Some(lib_dir) = found else {
        if env::var_os("IAMF_REQUIRED").is_some_and(|v| v != "0") {
            panic!(
                "IAMF_REQUIRED が指定されていますが、IAMF_LIB_DIR も IAMF_SOURCE_DIR もありません"
            );
        }
        println!(
            "cargo:warning=libiamf が見つからないため、IAMF の描画は無効です（IAMF_LIB_DIR か IAMF_SOURCE_DIR を指定してください）"
        );
        return;
    };

    // 共有ライブラリを OUT_DIR へ写しておく。Cargo は target 内の検索パスを
    // `cargo run` / `cargo test` の動的ライブラリ検索パスへ加えるため、実行時に見つかる。
    let staged = out_dir.join("iamf-lib");
    fs::create_dir_all(&staged).expect("iamf-lib を作れません");
    let mut copied = 0;
    for entry in fs::read_dir(&lib_dir)
        .unwrap_or_else(|e| panic!("{} を読めません: {e}", lib_dir.display()))
        .flatten()
    {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_lib = name.starts_with("libiamf.so")
            || (name.starts_with("libiamf") && name.ends_with(".dylib"))
            || name.eq_ignore_ascii_case("iamf.dll")
            || name.eq_ignore_ascii_case("iamf.lib");
        if is_lib && path.is_file() {
            fs::copy(&path, staged.join(&name))
                .unwrap_or_else(|e| panic!("{} を写せません: {e}", path.display()));
            copied += 1;
        }
    }
    if copied == 0 {
        panic!(
            "{} に libiamf の共有ライブラリがありません",
            lib_dir.display()
        );
    }

    println!("cargo:rustc-link-search=native={}", staged.display());
    println!("cargo:rustc-link-lib=dylib=iamf");
    println!("cargo:rustc-cfg=iamf_linked");
    // 依存クレートが場所を知れるように（DEP_IAMF_LIB_DIR）
    println!("cargo:lib_dir={}", staged.display());
}

/// libiamf を CMake で共有ライブラリとしてビルドし、ライブラリのディレクトリを返す。
/// 依存コーデック（Opus / fdk-aac / FLAC）は libiamf の CMake が取得する。
fn build_from_source(src: &Path) -> PathBuf {
    let code = if src.join("code/CMakeLists.txt").is_file() {
        src.join("code")
    } else {
        src.to_path_buf()
    };
    assert!(
        code.join("CMakeLists.txt").is_file(),
        "IAMF_SOURCE_DIR={} に libiamf の CMakeLists.txt がありません",
        src.display()
    );
    assert!(
        code.join("dep_external/src/oar/CMakeLists.txt").is_file(),
        "libiamf のサブモジュール（oar）がありません: git submodule update --init --recursive"
    );
    println!(
        "cargo:rerun-if-changed={}",
        code.join("CMakeLists.txt").display()
    );

    let mut cfg = cmake::Config::new(&code);
    cfg.profile("Release")
        .define("IAMF_BUILD_SHARED_LIB", "ON")
        .define("IAMF_ENABLE_BINAURALIZER", "ON")
        .define("IAMF_TEST_TOOL", "OFF");
    // ビルド済みのコーデックが code/dep_codecs/lib にあれば再ビルドしない
    if code.join("dep_codecs/lib").read_dir().is_ok_and(|mut d| {
        d.any(|e| {
            e.is_ok_and(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.contains("opus") && (n.ends_with(".a") || n.ends_with(".lib"))
            })
        })
    }) {
        cfg.define("ENABLE_BUILD_CODECS", "OFF");
    }
    if let Ok(extra) = env::var("IAMF_CMAKE_ARGS") {
        for arg in extra.split_whitespace() {
            if let Some((k, v)) = arg.trim_start_matches("-D").split_once('=') {
                cfg.define(k, v);
            }
        }
    }
    let prefix = cfg.build();
    // Windows の DLL は bin/ に入る
    let lib = prefix.join("lib");
    let bin = prefix.join("bin");
    if bin.join("iamf.dll").is_file() {
        let _ = fs::copy(bin.join("iamf.dll"), lib.join("iamf.dll"));
    }
    lib
}
