pub mod bridge_client;
pub mod cli;
pub mod mcp;

use std::path::PathBuf;

/// Extract leading/trailing global `--data-dir` when entering `mcp` mode so
/// `buaa-learn-cli mcp --data-dir ...` and `buaa-learn-cli --data-dir ... mcp`
/// both work seamlessly.
pub fn dispatch(args: &[String]) -> i32 {
    let mut i = 0;
    let mut data_dir: Option<PathBuf> = None;
    while i < args.len() {
        if args[i] == "--data-dir" {
            if let Some(val) = args.get(i + 1) {
                data_dir = Some(PathBuf::from(val));
                i += 2;
                continue;
            }
            break;
        }
        if let Some(val) = args[i].strip_prefix("--data-dir=") {
            data_dir = Some(PathBuf::from(val));
            i += 1;
            continue;
        }
        if args[i] == "mcp" {
            let rest = &args[i + 1..];
            return mcp::run(rest, data_dir);
        }
        break;
    }
    cli::run(args)
}
