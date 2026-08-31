//! `trazium-verify <bundle.tar | directory>`
//!
//! Exit 0 if every check passes, 1 if any fails, 2 if the input could not be
//! read at all. The exit code is the contract; the printed lines are for a
//! person. A CI job gates on the number.

use std::path::Path;
use trazium_verify::{untar, verify, File};

fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: trazium-verify <bundle.tar | directory>");
        eprintln!();
        eprintln!("Checks a Trazium evidence export against itself. Depends on nothing");
        eprintln!("of Trazium's — the canonicalisation is reimplemented from the spec.");
        return std::process::ExitCode::from(2);
    };

    let files = match load(Path::new(&path)) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            eprintln!("{path}: nothing to verify");
            return std::process::ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("{path}: {e}");
            return std::process::ExitCode::from(2);
        }
    };

    let findings = verify(&files);
    let mut failed = false;
    for f in &findings {
        // A person scanning this wants the failures to stand out, so the mark
        // is the first thing on the line.
        println!(
            "{} {:<14} {}",
            if f.ok { "ok  " } else { "FAIL" },
            f.check,
            f.detail
        );
        failed |= !f.ok;
    }

    println!();
    if failed {
        println!("VERIFICATION FAILED — this export does not match itself.");
        std::process::ExitCode::from(1)
    } else {
        println!("verified — every event, payload and file is what it claims to be.");
        std::process::ExitCode::SUCCESS
    }
}

/// A `.tar` is read and unpacked; a directory is read file by file. Both end
/// up as the same list, so the checks never learn which they came from.
fn load(path: &Path) -> std::io::Result<Vec<File>> {
    if path.is_dir() {
        let mut files = Vec::new();
        collect(path, path, &mut files)?;
        return Ok(files);
    }
    let bytes = std::fs::read(path)?;
    // A bare events.jsonl is a partial export — chain checks, no payloads or
    // manifest. Handed straight through as one file.
    if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
        return Ok(vec![File {
            path: "events.jsonl".into(),
            bytes,
        }]);
    }
    Ok(untar(&bytes))
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<File>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_dir() {
            collect(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(File {
                path: rel,
                bytes: std::fs::read(&p)?,
            });
        }
    }
    Ok(())
}
