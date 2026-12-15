//! libiamf が共有ライブラリとしてリンクされたとき、`target/*/atmosphere-offline` を
//! `cargo run` を通さずに直接起動しても見つかるよう、実行ファイルへ検索パスを埋め込む。
//! Windows は実行ファイルと同じ場所の iamf.dll を探すため、そこへ写す。

fn main() {
    println!("cargo:rerun-if-env-changed=DEP_IAMF_LIB_DIR");
    let Some(dir) = std::env::var_os("DEP_IAMF_LIB_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match os.as_str() {
        "linux" | "macos" | "freebsd" => {
            println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{}", dir.display());
            println!("cargo:rustc-link-arg-tests=-Wl,-rpath,{}", dir.display());
        }
        "windows" => {
            // OUT_DIR = target/<profile>/build/atmosphere-offline-*/out
            if let Some(profile_dir) = std::env::var_os("OUT_DIR")
                .map(std::path::PathBuf::from)
                .and_then(|p| p.ancestors().nth(3).map(std::path::Path::to_path_buf))
            {
                let _ = std::fs::copy(dir.join("iamf.dll"), profile_dir.join("iamf.dll"));
            }
        }
        _ => {}
    }
}
