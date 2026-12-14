//! How a dropped `ExtensionHost` ends its process: utilityProcess.ts `waitForExit(extensionHostGraceTimeMs)`.

use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::*;

/// A stand-in host: `sh -c script` with the host's end of the socket as its stdin, so the first byte it reads is the
/// Terminate frame. `$DIR` is the test's folder.
fn fake_host(script: &str, dir: &Path, grace: Duration) -> (ExtensionHost, i32) {
    let (stream, peer) = Stream::pair().unwrap();
    let child = Command::new("sh").arg("-c").arg(script).env("DIR", dir).stdin(Stdio::from(OwnedFd::from(peer))).spawn().unwrap();
    let pid = i32::try_from(child.id()).unwrap();
    (ExtensionHost::fake(child, stream, Inbox::default(), grace), pid)
}

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("exthost-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_default()
}

/// Waits until the file is written, for at most 5 s.
fn written(dir: &Path, file: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    while read(dir, file).is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    read(dir, file)
}

/// extHostExtensionService.ts `terminate`: the host runs `deactivate` once Terminate arrives and exits after it; the
/// drop leaves it that time (the window closes at once), and `wait_for_exits` (the app's quit) waits for it. Its own
/// children are not signalled, as under VS Code: utilityProcess.ts kills the host process alone.
#[test]
fn a_dropped_host_deactivates_before_it_exits() {
    let dir = test_dir("deactivate");
    let script = r#"sleep 30 & echo $! > "$DIR/child.pid"; head -c 1 >/dev/null; sleep 1; echo deactivated > "$DIR/log""#;
    let (host, pid) = fake_host(script, &dir, GRACE_TIME);
    let grandchild: i32 = written(&dir, "child.pid").trim().parse().unwrap();
    let started = Instant::now();
    drop(host);
    let dropped_in = started.elapsed();
    wait_for_exits();
    let log = read(&dir, "log");
    let (host_alive, grandchild_alive) = (alive(pid), alive(grandchild));
    // SAFETY: ends the test's own sleep.
    unsafe { libc::kill(grandchild, libc::SIGKILL) };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(dropped_in < Duration::from_millis(500), "the drop returned after {dropped_in:?}");
    assert_eq!((log.as_str(), host_alive, grandchild_alive), ("deactivated\n", false, true));
}

/// utilityProcess.ts `waitForExit`: a host still running after its grace time gets `kill()` (SIGTERM on POSIX), and
/// Chromium's reaper sends SIGKILL to one that ignores that too.
#[test]
fn a_dropped_host_that_does_not_exit_is_terminated_after_its_grace_then_killed() {
    let dir = test_dir("hung");
    let script = r#"trap 'echo term >> "$DIR/log"' TERM; echo up > "$DIR/up"; while :; do sleep 0.05; done"#;
    let (host, pid) = fake_host(script, &dir, Duration::from_millis(300));
    written(&dir, "up");
    drop(host);
    std::thread::sleep(Duration::from_millis(150));
    let in_grace = alive(pid);
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let log = read(&dir, "log");
    let exited = !alive(pid);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((in_grace, log.lines().next(), exited), (true, Some("term"), true));
}
