//! AOMedia [libiamf](https://github.com/AOMediaCodec/libiamf) の FFI。
//!
//! IAMF（Immersive Audio Model and Formats。Eclipsa Audio の中身）のビットストリームを
//! 復号し、スピーカー配置（ステレオ・5.1・7.1.4 など）かバイノーラルへ描画する。
//!
//! - [`ffi`] … C API をそのまま写した宣言
//! - [`Decoder`] / [`decode`] … unsafe を外へ出さない最小限の包み
//!
//! libiamf の見つけ方は `build.rs` を参照。見つからない状態でもビルドは通り、
//! [`is_available`] が `false`、各関数が [`Error::Unavailable`] を返す。

mod decoder;
pub mod ffi;

pub use decoder::{
    AudioElementInfo, CodecId, DecodeOptions, Decoded, Decoder, ElementKind, Error,
    MixPresentationInfo, OutputLayout, StreamInfo, decode, is_available, probe,
};
