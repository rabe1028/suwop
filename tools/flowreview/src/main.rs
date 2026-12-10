use flowreview::cli;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "usage:
  flowreview check <flows>
  flowreview plan <flows> --context <id> --profile <id>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    match args.split_first() {
        Some((command, rest)) if command == "check" => cli::check(rest, &mut out, &mut err),
        Some((command, rest)) if command == "plan" => cli::plan(rest, &mut out, &mut err),
        _ => {
            let _ = writeln!(err, "{USAGE}");
            ExitCode::from(2)
        }
    }
}
