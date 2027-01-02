mod tools;

use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

pub fn run(args: &[String], mut data_dir: Option<PathBuf>) -> i32 {
    let mut memory_only = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg == "--study-memory" {
            memory_only = true;
            continue;
        }
        if matches!(arg, "-h" | "--help") {
            eprintln!("用法: buaa-learn-cli mcp [--study-memory] [--data-dir <PATH>]");
            return 0;
        }
        let path = if arg == "--data-dir" {
            args.next()
        } else {
            arg.strip_prefix("--data-dir=")
        };
        let Some(path) = path.filter(|s| !s.trim().is_empty() && !s.starts_with("--")) else {
            eprintln!("无效参数或缺少目录: {arg}");
            return 2;
        };
        data_dir = Some(path.into());
    }
    if let Err(e) = serve(data_dir.as_deref(), memory_only) {
        eprintln!("MCP 标准流错误: {e}");
        return 1;
    }
    0
}

fn serve(dir: Option<&Path>, memory_only: bool) -> io::Result<()> {
    let catalog = if memory_only {
        tools::memory_catalog()
    } else {
        tools::catalog()
    };
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().split(b'\n') {
        let line = line?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let response = match serde_json::from_slice(&line) {
            Ok(request) => handle(request, dir, &catalog),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        if let Some(response) = response {
            writeln!(out, "{response}")?;
            out.flush()?;
        }
    }
    Ok(())
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn handle(request: Value, dir: Option<&Path>, catalog: &[Value]) -> Option<Value> {
    let id = &request["id"];
    let method = request["method"].as_str();
    if request["jsonrpc"] != "2.0"
        || method.is_none()
        || !(id.is_null() || id.is_string() || id.is_number())
    {
        return Some(error(&Value::Null, -32600, "Invalid Request"));
    }
    request.get("id")?;
    let params = &request["params"];
    let result = match method? {
        "initialize" => {
            let version = match params["protocolVersion"].as_str() {
                Some("2024-11-05") => "2024-11-05",
                _ => "2025-03-26",
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"buaa-learn","version":env!("CARGO_PKG_VERSION")},
                "instructions":"请先调用 get_status、list_courses 或 get_today。若 materials_ready 为 false，请提示用户在 BUAA Learn 同步材料，不得编造课堂内容。"})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":catalog}),
        "tools/call" => {
            let Some(tool) = catalog.iter().find(|t| t["name"] == params["name"]) else {
                return Some(error(id, -32602, "工具名缺失或未知"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            tools::call(tool, args, dir)
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
