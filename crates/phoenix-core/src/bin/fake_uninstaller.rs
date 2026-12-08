//! Stand-in uninstaller for integration tests.
//!
//! `--child-delay-ms N` relaunches itself as a child that does the work after
//! `N` ms, while the parent exits at once (like NSIS and Inno uninstallers that
//! copy themselves to %TEMP%). The work is: write `--marker FILE`, then delete
//! `--delete-key PATH` under HKEY_CURRENT_USER. `--exit CODE` sets the exit code.

use std::process::Command;
use std::time::Duration;

fn value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

#[expect(
    clippy::zombie_processes,
    reason = "the parent exits before its child, like uninstallers that relaunch from %TEMP%"
)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(delay) = value(&args, "--child-delay-ms") {
        let mut child = Command::new(std::env::current_exe().expect("own path"));
        child.args(["--sleep-ms", &delay]);
        for name in ["--marker", "--delete-key"] {
            if let Some(value) = value(&args, name) {
                child.args([name, &value]);
            }
        }
        child.spawn().expect("spawn child");
    } else {
        if let Some(delay) = value(&args, "--sleep-ms").and_then(|ms| ms.parse().ok()) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        if let Some(marker) = value(&args, "--marker") {
            std::fs::write(marker, b"done").expect("write marker");
        }
        if let Some(key) = value(&args, "--delete-key") {
            windows_registry::CURRENT_USER
                .remove_tree(&key)
                .expect("delete key");
        }
    }
    std::process::exit(
        value(&args, "--exit")
            .and_then(|code| code.parse().ok())
            .unwrap_or(0),
    );
}
