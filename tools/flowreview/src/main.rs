mod caption_cli;
mod review_cli;
mod shards;

use flowreview::cli;
use flowreview::verify::verify;
use std::error::Error;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "usage:
  flowreview check <flows>
  flowreview profiles <flows>
  flowreview plan <flows> [--context <id>] --profile <id>
  flowreview shard <plan.json> <index> <count>
  flowreview check-shards <flows> <counts.json>
  flowreview merge <flows> <profile> <out> <shard-dir>...
  flowreview verify <flows> --trace <dir> [--settled]
  flowreview review <flows> --base <trace>... --head <trace>... --out <dir> [--pages <dir>] [--base-flows <dir>] [--captions <dir>]
  flowreview caption <flows> --base <trace>... --head <trace>... --cache <dir> [--agent <command>] [--agent-meta <json>]
  flowreview caption-pair --base <png> --head <png> --context <text> --agent <command> [--agent-meta <json>] [--cache <dir>] [--timeout-secs <n>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    match args.split_first() {
        Some((command, rest)) if command == "check" => cli::check(rest, &mut out, &mut err),
        Some((command, rest)) if command == "profiles" => cli::profiles(rest, &mut out, &mut err),
        Some((command, rest)) if command == "plan" => cli::plan(rest, &mut out, &mut err),
        Some((command, rest)) if command == "shard" => {
            report(shards::select(rest, &mut out), &mut err)
        }
        Some((command, rest)) if command == "check-shards" => {
            report(shards::check(rest, &mut out), &mut err)
        }
        Some((command, rest)) if command == "merge" => report(shards::merge(rest), &mut err),
        Some((command, rest)) if command == "verify" => verify(rest, &mut out, &mut err),
        Some((command, rest)) if command == "review" || command == "caption" => {
            report(review_cli::run(command, rest), &mut err)
        }
        Some((command, rest)) if command == "caption-pair" => {
            report(caption_cli::run(rest, &mut out), &mut err)
        }
        _ => {
            let _ = writeln!(err, "{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn report(result: Result<(), Box<dyn Error>>, err: &mut dyn Write) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(err, "flowreview: {error}");
            ExitCode::FAILURE
        }
    }
}
