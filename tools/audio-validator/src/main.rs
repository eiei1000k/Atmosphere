//! `audio-validator` コマンド。

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use audio_validator::conformance;
use audio_validator::{Audio, compare, read_wav, write_wav};
use iamf_backend::descriptors::{ElementKind, profile_name};
use iamf_backend::{DecodeOptions, IamfStream, OutputTarget, check_support, decode};

const USAGE: &str = "\
Atmosphere 音声検証ツール

使い方:
  audio-validator info <file.iamf>
      記述子・サブストリーム・トリミング・対応状況を表示する
  audio-validator decode <file.iamf> --out <out.wav> [--layout stereo|5.1|7.1.4|binaural|…]
                         [--mix <id>] [--limiter] [--force-binaural]
      デコードして描画し、32 bit 浮動小数の WAV を書き出す（処理速度も表示）
  audio-validator compare <actual.wav> <expected.wav>
      長さ・チャンネル数・最大差・SNR を表示する
  audio-validator conformance [--manifest <conformance.json>] [--vectors <dir>]
                              [--json <report.json>] [--markdown <report.md>]
      公式準拠試験ベクターと照合する

出力レイアウト: stereo 5.1 5.1.2 5.1.4 7.1 7.1.2 7.1.4 3.1.2 9.1.6 mono binaural ほか
終了コード: 0 = 成功, 1 = 照合不一致・未対応, 2 = 使い方・入出力の誤り
";

fn take_value(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    match args.iter().position(|a| a == flag) {
        Some(i) => {
            if i + 1 >= args.len() {
                return Err(format!("{flag} に値がありません"));
            }
            let value = args.remove(i + 1);
            args.remove(i);
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    match args.iter().position(|a| a == flag) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }
    let command = args.remove(0);
    let result = match command.as_str() {
        "info" => info(&mut args),
        "decode" => decode_command(&mut args),
        "compare" => compare_command(&mut args),
        "conformance" => conformance_command(&mut args),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(true)
        }
        other => Err(format!("不明なコマンド '{other}'\n\n{USAGE}")),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

fn read_file(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn info(args: &mut [String]) -> Result<bool, String> {
    let [path] = args else {
        return Err("IAMF ファイルを 1 つ指定してください".into());
    };
    let bytes = read_file(path)?;
    let stream = IamfStream::parse(&bytes).map_err(|e| e.to_string())?;
    let h = stream.sequence_header;
    println!(
        "IA Sequence Header: primary = {}（{}）, additional = {}（{}）",
        h.primary_profile,
        profile_name(h.primary_profile),
        h.additional_profile,
        profile_name(h.additional_profile)
    );
    for c in &stream.codec_configs {
        println!(
            "Codec Config {}: {}、{} サンプル/フレーム、{}、roll {}",
            c.id,
            c.codec.name(),
            c.num_samples_per_frame,
            c.codec
                .sample_rate()
                .map_or("サンプルレート不明".into(), |r| format!("{r} Hz")),
            c.audio_roll_distance
        );
    }
    for e in &stream.audio_elements {
        let kind = match e.kind {
            ElementKind::ChannelBased => "チャンネルベース".to_string(),
            ElementKind::SceneBased => "シーンベース".to_string(),
            ElementKind::ObjectBased => "オブジェクトベース".to_string(),
            ElementKind::Reserved(k) => format!("予約 {k}"),
        };
        let layers: Vec<String> = e
            .layers
            .iter()
            .map(|l| {
                format!(
                    "{}（サブストリーム {}、結合 {}）",
                    l.layout.name(),
                    l.substream_count,
                    l.coupled_substream_count
                )
            })
            .collect();
        println!(
            "Audio Element {}: {kind}、Codec Config {}、サブストリーム {:?}、層 [{}]{}",
            e.id,
            e.codec_config_id,
            e.substream_ids,
            layers.join(", "),
            if e.param_types.is_empty() {
                String::new()
            } else {
                format!("、パラメーター種別 {:?}", e.param_types)
            }
        );
    }
    for m in &stream.mix_presentations {
        println!(
            "Mix Presentation {}{}",
            m.id,
            m.annotations
                .first()
                .map_or(String::new(), |a| format!("「{a}」"))
        );
        for (i, sub) in m.sub_mixes.iter().enumerate() {
            let elements: Vec<String> = sub
                .elements
                .iter()
                .map(|e| {
                    format!(
                        "要素 {}（ゲイン {:+.2} dB、ヘッドホン描画 {}）",
                        e.element_id, e.mix_gain.default_db, e.headphones_rendering_mode
                    )
                })
                .collect();
            let layouts: Vec<String> = sub
                .layouts
                .iter()
                .map(|l| {
                    format!(
                        "{}（{:.2} LUFS、ピーク {:.2} dB）",
                        l.target.map_or("予約", |t| t.name()),
                        l.loudness.integrated_lufs,
                        l.loudness.digital_peak_db
                    )
                })
                .collect();
            println!(
                "  サブミックス {i}: {}、出力ゲイン {:+.2} dB、レイアウト [{}]",
                elements.join(", "),
                sub.output_mix_gain.default_db,
                layouts.join(", ")
            );
        }
        match check_support(&stream, m) {
            Ok(()) => println!("  対応状況: デコード可能"),
            Err(reason) => println!("  対応状況: {reason}"),
        }
    }
    let rate = stream
        .codec_configs
        .first()
        .and_then(|c| c.codec.sample_rate().map(|r| (r, c.num_samples_per_frame)));
    for s in stream.substreams().map_err(|e| e.to_string())? {
        let length = rate.map_or(String::new(), |(r, frame)| {
            let samples = s.frames as u64 * u64::from(frame) - s.trim_at_start - s.trim_at_end;
            format!(
                "、{samples} サンプル（{:.3} 秒）",
                samples as f64 / f64::from(r)
            )
        });
        println!(
            "サブストリーム {}: {} フレーム、{} バイト、トリミング 先頭 {} / 末尾 {}{length}",
            s.id, s.frames, s.bytes, s.trim_at_start, s.trim_at_end
        );
    }
    let counts: Vec<String> = stream
        .obu_counts
        .iter()
        .map(|(k, v)| format!("{k} ×{v}"))
        .collect();
    println!("OBU: {}", counts.join(", "));
    for note in &stream.notes {
        println!("注記: {note}");
    }
    Ok(true)
}

fn decode_command(args: &mut Vec<String>) -> Result<bool, String> {
    let out = take_value(args, "--out")?.ok_or("--out <out.wav> が必要です")?;
    let layout = take_value(args, "--layout")?.unwrap_or_else(|| "stereo".into());
    let mix = take_value(args, "--mix")?
        .map(|m| {
            m.parse::<u32>()
                .map_err(|_| format!("--mix '{m}' は数値ではありません"))
        })
        .transpose()?;
    let limiter = take_flag(args, "--limiter");
    let force_binaural = take_flag(args, "--force-binaural");
    let [path] = args.as_slice() else {
        return Err("IAMF ファイルを 1 つ指定してください".into());
    };
    let target = OutputTarget::from_name(&layout)
        .ok_or_else(|| format!("レイアウト '{layout}' は不明です"))?;
    let bytes = read_file(path)?;
    let started = Instant::now();
    let stream = IamfStream::parse(&bytes).map_err(|e| e.to_string())?;
    let rendered = match decode(
        &stream,
        &DecodeOptions {
            mix_presentation_id: mix,
            target,
            limiter,
            force_binaural,
        },
    ) {
        Ok(r) => r,
        Err(e) => {
            println!("{e}");
            return Ok(false);
        }
    };
    let elapsed = started.elapsed().as_secs_f64();
    let audio = Audio {
        sample_rate: rendered.sample_rate,
        channels: rendered.channels,
        samples: rendered.samples.clone(),
        integer_bits: None,
    };
    write_wav(&PathBuf::from(&out), &audio)?;
    let peak = audio.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    println!(
        "ミックス {} → {}（{} ch、{} Hz）",
        rendered.mix_presentation_id,
        target.name(),
        rendered.channels,
        rendered.sample_rate
    );
    println!(
        "長さ: {} サンプル（{:.3} 秒）= {} フレーム × {} − 先頭 {} − 末尾 {}",
        audio.frames(),
        audio.seconds(),
        rendered.temporal_units,
        rendered.frame_size,
        rendered.trimmed_at_start,
        rendered.trimmed_at_end
    );
    println!(
        "処理: {:.1} ms（実時間の {:.0} 倍）、ピーク {:.2} dBFS{}",
        elapsed * 1000.0,
        audio.seconds() / elapsed.max(1e-9),
        20.0 * peak.max(1e-9).log10(),
        if peak > 1.0 {
            "（クリップあり）"
        } else {
            ""
        }
    );
    for note in &rendered.notes {
        println!("注記: {note}");
    }
    println!("WAV: {out}");
    Ok(true)
}

fn compare_command(args: &mut [String]) -> Result<bool, String> {
    let [actual, expected] = args else {
        return Err("比較する WAV を 2 つ指定してください".into());
    };
    let a = read_wav(&PathBuf::from(&actual))?;
    let e = read_wav(&PathBuf::from(&expected))?;
    let c = compare(&a, &e);
    println!(
        "長さ: {} / 正解 {}、チャンネル: {} / 正解 {}",
        c.frames_actual, c.frames_expected, c.channels_actual, c.channels_expected
    );
    println!(
        "最大差: {:.6}（16 bit で {:.2} LSB）、差分 RMS: {}、SNR: {}",
        c.max_abs_diff,
        c.max_diff_lsb16,
        c.diff_rms_dbfs
            .map_or("完全一致".into(), |d| format!("{d:.1} dBFS")),
        c.snr_db.map_or("—".into(), |s| format!("{s:.1} dB"))
    );
    if c.clipped_samples > 0 {
        println!(
            "注記: 正解（{} bit）で表現できない {} サンプルは、正解と同じ範囲に頭打ちにして比べました",
            e.integer_bits.unwrap_or(0),
            c.clipped_samples
        );
    }
    Ok(c.frames_actual == c.frames_expected
        && c.channels_actual == c.channels_expected
        && c.max_diff_lsb16 <= 1.0)
}

fn conformance_command(args: &mut Vec<String>) -> Result<bool, String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest_path = take_value(args, "--manifest")?.map_or_else(
        || root.join("tests/fixtures/iamf/conformance.json"),
        PathBuf::from,
    );
    let vectors = take_value(args, "--vectors")?.map_or_else(
        || root.join("tests/fixtures/iamf/conformance"),
        PathBuf::from,
    );
    let json = take_value(args, "--json")?;
    let markdown = take_value(args, "--markdown")?;
    if !args.is_empty() {
        return Err(format!("不明な引数 {args:?}"));
    }
    let manifest = conformance::read_manifest(&manifest_path)?;
    let results = conformance::run(&manifest, &vectors);
    let mut passed = 0;
    for r in &results {
        let label = match r.status.as_str() {
            "passed" => {
                passed += 1;
                "合格  "
            }
            "failed" => "不合格",
            _ => "未実施",
        };
        let detail = r.comparison.as_ref().map_or(String::new(), |c| {
            format!(
                "最大差 {:.2} LSB、SNR {}、{:.3} 秒、実時間の {:.0} 倍{}",
                c.max_diff_lsb16,
                c.snr_db.map_or("完全一致".into(), |s| format!("{s:.1} dB")),
                r.audio_seconds,
                r.realtime_factor,
                if c.clipped_samples > 0 {
                    format!("、頭打ち {} サンプル", c.clipped_samples)
                } else {
                    String::new()
                }
            )
        });
        println!("{label} {} → {:<8} {detail}", r.vector, r.target);
        if let Some(reason) = &r.reason {
            println!("       {reason}");
        }
    }
    println!("\n{passed} / {} 件合格", results.len());
    let environment = format!(
        "{} / {}（{} ビルド）",
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    if let Some(path) = json {
        let text = serde_json::to_string_pretty(&serde_json::json!({
            "source": manifest.source,
            "commit": manifest.commit,
            "environment": environment,
            "results": results,
        }))
        .map_err(|e| e.to_string())?;
        std::fs::write(&path, text + "\n").map_err(|e| format!("{path}: {e}"))?;
        println!("JSON: {path}");
    }
    if let Some(path) = markdown {
        std::fs::write(
            &path,
            conformance::markdown(&manifest, &results, &environment),
        )
        .map_err(|e| format!("{path}: {e}"))?;
        println!("Markdown: {path}");
    }
    Ok(passed == results.len())
}
