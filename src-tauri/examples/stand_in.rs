//! Plays the installer and the installed program in `tests/updates.rs`, so that no test runs a real
//! one. What it does stands behind its own code in the file, as `STAND-IN:` and JSON.

#![allow(clippy::unwrap_used)]

use std::{fs, io::Write, path::PathBuf, process::exit, thread::sleep, time::Duration};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "act")]
enum Act {
    /// Installs `from` as `to`.
    Install {
        from: PathBuf,
        to: PathBuf,
    },
    /// Writes down that it was started, with its arguments, does its work and stays for a while.
    Run {
        version: String,
        starts: PathBuf,
        writes: Vec<(PathBuf, String)>,
        stays_ms: u64,
    },
    Fail,
}

fn main() {
    let own = fs::read(std::env::current_exe().unwrap()).unwrap();
    // Put together here, so that this line is not found itself.
    let mark = ["STAND-", "IN:"].concat();
    let at = own.windows(mark.len()).rposition(|part| part == mark.as_bytes()).unwrap();
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    match serde_json::from_slice(&own[at + mark.len()..]).unwrap() {
        Act::Install { from, to } => {
            assert_eq!(arguments, ["/S", "/UPDATE"]);
            fs::copy(from, to).unwrap();
        }
        Act::Run { version, starts, writes, stays_ms } => {
            // Appended in one piece: several can start at the same time.
            let mut starts = fs::OpenOptions::new().create(true).append(true).open(starts).unwrap();
            let line = format!("{version} {}\n", arguments.join(" "));
            starts.write_all(line.as_bytes()).unwrap();
            for (file, text) in writes {
                fs::write(file, text).unwrap();
            }
            sleep(Duration::from_millis(stays_ms));
        }
        Act::Fail => exit(3),
    }
}
