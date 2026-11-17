//! `atmosphere-offline` コマンド。

use std::path::PathBuf;
use std::process::ExitCode;

use atmosphere_offline::{
    collect_scenarios, format_line, peak, run_scenario, write_log, write_wav,
};
use music_runtime::music_project::{Severity, load_project};
use music_runtime::{PlaceholderPolicy, StemStatus};

const USAGE: &str = "\
Atmosphere オフライン実行器

使い方:
  atmosphere-offline validate <project.improj>...
      編集形式を検証し、エラーと警告を表示する
  atmosphere-offline simulate <scenario.json> [--log <out.json>] [--quiet]
      音声を作らずにシナリオを実行し、遷移ログと期待結果の照合を表示する（素材不要）
  atmosphere-offline render <scenario.json> --out <out.wav> [--log <out.json>]
                            [--placeholders missing|always|never]
      シナリオどおりに描画して WAV を書き出す。見つからない素材は既定で仮音源（ガイド音）にする
  atmosphere-offline test <scenario.json | ディレクトリ>...
      シナリオをまとめて実行し、合否を表示する

終了コード: 0 = 合格, 1 = 期待不一致・検証エラー, 2 = 使い方・入出力の誤り
";

struct Args {
    positional: Vec<PathBuf>,
    out: Option<PathBuf>,
    log: Option<PathBuf>,
    placeholders: PlaceholderPolicy,
    quiet: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        positional: Vec::new(),
        out: None,
        log: None,
        placeholders: PlaceholderPolicy::Missing,
        quiet: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{name} に値がありません"))
        };
        match arg.as_str() {
            "--out" | "-o" => parsed.out = Some(value("--out")?.into()),
            "--log" => parsed.log = Some(value("--log")?.into()),
            "--placeholders" => {
                parsed.placeholders = match value("--placeholders")?.as_str() {
                    "missing" => PlaceholderPolicy::Missing,
                    "always" => PlaceholderPolicy::Always,
                    "never" => PlaceholderPolicy::Never,
                    other => return Err(format!("--placeholders '{other}' は不正です")),
                }
            }
            "--quiet" | "-q" => parsed.quiet = true,
            flag if flag.starts_with('-') => return Err(format!("不明なオプション {flag}")),
            path => parsed.positional.push(path.into()),
        }
    }
    Ok(parsed)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let parsed = match parse_args(rest) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match command.as_str() {
        "validate" => validate(&parsed),
        "simulate" => simulate(&parsed, false),
        "render" => simulate(&parsed, true),
        "test" => test(&parsed),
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

fn validate(args: &Args) -> Result<bool, String> {
    if args.positional.is_empty() {
        return Err("検証する .improj を指定してください".into());
    }
    let mut ok = true;
    for path in &args.positional {
        match load_project(path) {
            Ok(project) => {
                let g = &project.graph;
                println!(
                    "OK  {} — {}（{} BPM {}/{}、状態 {}、遷移 {}、レイヤー {}）",
                    path.display(),
                    g.name,
                    g.grid.tempo().bpm(),
                    g.grid.time_signature().numerator(),
                    g.grid.time_signature().denominator(),
                    g.states.len(),
                    g.transitions.len(),
                    g.layers.len()
                );
                for d in &project.diagnostics {
                    println!("    {d}");
                }
            }
            Err(e) => {
                ok = false;
                println!("NG  {e}");
            }
        }
    }
    Ok(ok)
}

fn simulate(args: &Args, render: bool) -> Result<bool, String> {
    let [scenario] = args.positional.as_slice() else {
        return Err("シナリオファイルを 1 つ指定してください".into());
    };
    if render && args.out.is_none() {
        return Err("render には --out <out.wav> が必要です".into());
    }
    let outcome =
        run_scenario(scenario, render.then_some(args.placeholders)).map_err(|e| e.to_string())?;

    println!("シナリオ: {}", outcome.name);
    println!(
        "プロジェクト: {}（{}）",
        outcome.graph.name,
        outcome.project_path.display()
    );
    for d in outcome
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error || !args.quiet)
    {
        println!("  {d}");
    }
    for stem in &outcome.stems {
        match stem {
            StemStatus::Loaded { path, frames } => {
                println!("  素材 {}（{frames} フレーム）", path.display());
            }
            StemStatus::Placeholder { path } => println!("  仮音源 {}", path.display()),
            StemStatus::Silent { path, reason } => {
                println!("  無音 {}（{reason}）", path.display());
            }
        }
    }
    if !args.quiet {
        println!(
            "\n{:>10}  {:>10}  {:<20} {:<18} 詳細",
            "frame", "小節:拍", "イベント", "名前"
        );
        for record in &outcome.records {
            println!("{}", format_line(record));
        }
    }
    if outcome.dropped_log_entries > 0 {
        println!(
            "警告: ログ {} 件を記録できませんでした",
            outcome.dropped_log_entries
        );
    }
    if let Some(path) = &args.log {
        write_log(path, &outcome).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("遷移ログ: {}", path.display());
    }
    if let (Some(path), Some(audio)) = (&args.out, &outcome.audio) {
        write_wav(path, outcome.graph.sample_rate(), audio)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let level = peak(audio);
        println!(
            "WAV: {}（{:.2} 秒、ピーク {:.1} dBFS{}）",
            path.display(),
            outcome.graph.grid.frames_to_seconds(outcome.frames),
            20.0 * level.max(1e-9).log10(),
            if level > 1.0 {
                "、クリップあり"
            } else {
                ""
            }
        );
    }
    report_result(&outcome.failures);
    Ok(outcome.passed())
}

fn report_result(failures: &[String]) {
    if failures.is_empty() {
        println!("結果: 合格");
    } else {
        println!("結果: 不合格");
        for f in failures {
            println!("  {f}");
        }
    }
}

fn test(args: &Args) -> Result<bool, String> {
    if args.positional.is_empty() {
        return Err("シナリオファイルかディレクトリを指定してください".into());
    }
    let scenarios = collect_scenarios(&args.positional).map_err(|e| e.to_string())?;
    if scenarios.is_empty() {
        return Err("シナリオが見つかりません".into());
    }
    let mut passed = 0;
    for path in &scenarios {
        match run_scenario(path, None) {
            Ok(outcome) if outcome.passed() => {
                passed += 1;
                println!("合格    {}  {}", path.display(), outcome.name);
            }
            Ok(outcome) => {
                println!("不合格  {}  {}", path.display(), outcome.name);
                for f in &outcome.failures {
                    println!("        {f}");
                }
            }
            Err(e) => println!("エラー  {e}"),
        }
    }
    println!("\n{passed} / {} 件合格", scenarios.len());
    Ok(passed == scenarios.len())
}
