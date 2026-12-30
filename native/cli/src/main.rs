use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = buaa_learn_cli::dispatch(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
