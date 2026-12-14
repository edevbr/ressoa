use cyclomatic::{allowed, analyze_source, parse_allow, rust_files};
use std::process::ExitCode;

struct Args {
    max: usize,
    report: bool,
    allow: Vec<String>,
    dirs: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        max: 10,
        report: false,
        allow: Vec::new(),
        dirs: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--report" => a.report = true,
            "--max" => {
                a.max = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--max needs a number")?
            }
            "--allow" => {
                let f = it.next().ok_or("--allow needs a file")?;
                let text = std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?;
                a.allow = parse_allow(&text);
            }
            _ => a.dirs.push(arg),
        }
    }
    if a.dirs.is_empty() {
        return Err("usage: cyclomatic --max 10 [--allow FILE] [--report] <dirs...>".into());
    }
    Ok(a)
}

fn run(a: &Args) -> Result<bool, String> {
    let mut failed = false;
    for dir in &a.dirs {
        for file in rust_files(std::path::Path::new(dir)) {
            let path = file.to_string_lossy().replace('\\', "/");
            let src = std::fs::read_to_string(&file).map_err(|e| format!("{path}: {e}"))?;
            let fns = analyze_source(&src).map_err(|e| format!("{path}: parse error: {e}"))?;
            for f in fns {
                let over = f.cc > a.max && !allowed(&a.allow, &path, &f.name);
                failed |= over;
                if over || a.report {
                    println!("{path}:{} {} {}", f.line, f.name, f.cc);
                }
            }
        }
    }
    Ok(failed)
}

fn main() -> ExitCode {
    match parse_args().and_then(|a| run(&a)) {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("cyclomatic: {e}");
            ExitCode::from(2)
        }
    }
}
