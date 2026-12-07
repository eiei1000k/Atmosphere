//! libiamf（iamf-sys）経由の IAMF 復号と描画。
//!
//! 素材は `tools/audio-validator/fetch-conformance.sh` で `tests/fixtures/iamf/conformance/` へ取得する。
//! libiamf なしでビルドしたとき、または素材が無いときは何もしない。

use std::path::{Path, PathBuf};

use atmosphere_offline::iamf::{DecodeOptions, OutputLayout, probe_iamf, render_iamf};
use iamf_sys::{CodecId, ElementKind, ffi};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/iamf/conformance")
        .join(name)
}

const FIXTURES: [&str; 3] = ["test_000002.iamf", "test_000046.iamf", "test_000061.iamf"];

/// libiamf が無い、または試験素材が取得されていなければ飛ばす。
fn skip() -> bool {
    if !iamf_sys::is_available() {
        eprintln!("libiamf なしでビルドされているため IAMF の試験を飛ばします");
        return true;
    }
    for name in FIXTURES {
        match std::fs::read(fixture(name)) {
            Ok(_) => {}
            Err(_) => {
                eprintln!(
                    "IAMF 試験素材 {name} が無いため飛ばします（tools/audio-validator/fetch-conformance.sh で取得）"
                );
                return true;
            }
        }
    }
    false
}

fn render(name: &str, layout: OutputLayout) -> iamf_sys::Decoded {
    render_iamf(
        &fixture(name),
        &DecodeOptions {
            layout,
            ..DecodeOptions::default()
        },
    )
    .unwrap()
}

fn rms(samples: &[f32]) -> f64 {
    (samples
        .iter()
        .map(|&s| f64::from(s) * f64::from(s))
        .sum::<f64>()
        / samples.len().max(1) as f64)
        .sqrt()
}

#[test]
fn probe_reads_elements_and_mixes() {
    if skip() {
        return;
    }
    let cases: [(&str, CodecId, ElementKind, u32); 3] = [
        (
            "test_000002.iamf",
            CodecId::Pcm,
            ElementKind::Channel(ffi::IA_CHANNEL_LAYOUT_STEREO),
            2,
        ),
        ("test_000046.iamf", CodecId::Opus, ElementKind::Scene, 16),
        (
            "test_000061.iamf",
            CodecId::Opus,
            ElementKind::Channel(ffi::IA_CHANNEL_LAYOUT_510),
            6,
        ),
    ];
    for (name, codec, kind, channels) in cases {
        let info = probe_iamf(&fixture(name)).unwrap();
        assert_eq!(info.elements.len(), 1, "{name}");
        let e = &info.elements[0];
        assert_eq!(
            (e.id, e.codec, e.kind, e.channels),
            (300, codec, kind, channels),
            "{name}"
        );
        assert_eq!(info.mix_presentations.len(), 1, "{name}");
        assert_eq!(info.mix_presentations[0].id, 42, "{name}");
        assert_eq!(info.mix_presentations[0].element_ids, vec![300], "{name}");
    }
}

#[test]
fn renders_stereo_binaural_and_7_1_4() {
    if skip() {
        return;
    }
    for name in FIXTURES {
        for (layout, channels) in [
            (OutputLayout::STEREO, 2),
            (OutputLayout::Binaural, 2),
            (OutputLayout::SURROUND_7_1_4, 12),
        ] {
            let audio = render(name, layout);
            assert_eq!(audio.channels, channels, "{name} {}", layout.name());
            assert_eq!(audio.sample_rate, 48_000);
            // 0.5 秒（入力 16 kHz の 000002 も 48 kHz へ変換される）
            assert_eq!(audio.frames(), 24_000, "{name} {}", layout.name());
            assert_eq!(audio.mix_presentation_id, Some(42));
            assert!(audio.samples.iter().all(|s| s.is_finite()));
            assert!(
                rms(&audio.samples) > 1e-4,
                "{name} {} が無音です",
                layout.name()
            );
            // 既定のリミッター（-1 dBFS）を超えない
            let peak = audio.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(peak <= 0.892, "{name} {} ピーク {peak}", layout.name());
        }
    }
}

#[test]
fn ambisonics_is_binauralized_but_channel_beds_follow_headphones_mode() {
    if skip() {
        return;
    }
    // 3 次アンビソニックス: バイノーラルはステレオと別物になる
    let stereo = render("test_000046.iamf", OutputLayout::STEREO);
    let binaural = render("test_000046.iamf", OutputLayout::Binaural);
    let diff: Vec<f32> = stereo
        .samples
        .iter()
        .zip(&binaural.samples)
        .map(|(a, b)| a - b)
        .collect();
    assert!(
        rms(&diff) > 0.01,
        "アンビソニックスがバイノーラル描画されていません"
    );

    // チャンネルベースで headphones_rendering_mode = 0 のミックスは、仕様どおりステレオと同一
    let stereo = render("test_000061.iamf", OutputLayout::STEREO);
    let binaural = render("test_000061.iamf", OutputLayout::Binaural);
    assert_eq!(stereo.samples, binaural.samples);
}

#[test]
fn rendering_is_deterministic_and_rate_is_configurable() {
    if skip() {
        return;
    }
    let a = render("test_000046.iamf", OutputLayout::Binaural);
    let b = render("test_000046.iamf", OutputLayout::Binaural);
    assert_eq!(a.samples, b.samples);

    let options = DecodeOptions {
        sample_rate: 44_100,
        ..DecodeOptions::default()
    };
    let audio = render_iamf(&fixture("test_000002.iamf"), &options).unwrap();
    assert_eq!(audio.sample_rate, 44_100);
    assert_eq!(audio.frames(), 22_050);
}

#[test]
fn missing_file_is_reported() {
    let err = render_iamf(Path::new("no-such.iamf"), &DecodeOptions::default()).unwrap_err();
    assert!(err.to_string().contains("no-such.iamf"));
}
