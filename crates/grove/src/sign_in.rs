//! Starting the service at sign-in, through launchd, which does so on macOS.

use crate::Failure;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

const LABEL: &str = "grove.serve";

/// Starts the service now and at each sign-in, and returns the file it writes to. One that is on already is started
/// anew, with the configuration and the `grove` of now.
pub fn turn_on(home: &Path) -> Result<PathBuf, Failure> {
    let bin = std::env::current_exe().map_err(Failure::OwnPath)?;
    let log = home.join("Library/Logs/grove.log");
    let path = std::env::var("PATH").unwrap_or_default();
    let agent = agent_file(home)?;
    for file in [&agent, &log] {
        let folder = file.parent().unwrap_or(home);
        fs::create_dir_all(folder).map_err(io_error(folder))?;
    }
    stop(home)?;
    let text = describe(&bin.to_string_lossy(), &path, &log.to_string_lossy());
    fs::write(&agent, text).map_err(io_error(&agent))?;
    let output = launchctl(&["bootstrap", &domain(home)?, &agent.to_string_lossy()])?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(Failure::NotStarted { why });
    }
    Ok(log)
}

/// Stops the service and has it start no more. Whether it was on.
pub fn turn_off(home: &Path) -> Result<bool, Failure> {
    let agent = agent_file(home)?;
    stop(home)?;
    match fs::remove_file(&agent) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(io_error(&agent)(source)),
    }
}

/// Stops the service for now, and leaves it set to start at the next sign-in.
pub fn pause(home: &Path) -> Result<(), Failure> {
    agent_file(home)?;
    stop(home)
}

/// Starts the service again as `turn_on` set it up, with its file as it is.
pub fn resume(home: &Path) -> Result<PathBuf, Failure> {
    let agent = agent_file(home)?;
    if !agent.is_file() {
        return Err(Failure::NotOn);
    }
    let output = launchctl(&["bootstrap", &domain(home)?, &agent.to_string_lossy()])?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(Failure::NotStarted { why });
    }
    Ok(home.join("Library/Logs/grove.log"))
}

/// Whether the service runs now: launchd keeps a service that has ended loaded, as `not running`.
pub fn is_running(home: &Path) -> Result<bool, Failure> {
    agent_file(home)?;
    let service = format!("{}/{LABEL}", domain(home)?);
    let output = launchctl(&["print", &service])?;
    Ok(output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.trim() == "state = running"))
}

/// Stops the service if it runs, and waits until launchd has let go of it: until then it starts no other.
fn stop(home: &Path) -> Result<(), Failure> {
    let service = format!("{}/{LABEL}", domain(home)?);
    launchctl(&["bootout", &service])?;
    for _ in 0..100 {
        if !launchctl(&["print", &service])?.status.success() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(Failure::NotStopped)
}

fn agent_file(home: &Path) -> Result<PathBuf, Failure> {
    if cfg!(target_os = "macos") {
        Ok(home.join(format!("Library/LaunchAgents/{LABEL}.plist")))
    } else {
        Err(Failure::NoSignIn)
    }
}

/// What launchd calls the person's session, which goes by their number: their home folder is theirs.
fn domain(home: &Path) -> Result<String, Failure> {
    let owner = fs::metadata(home).map_err(io_error(home))?.uid();
    Ok(format!("gui/{owner}"))
}

fn launchctl(args: &[&str]) -> Result<std::process::Output, Failure> {
    Command::new("launchctl")
        .args(args)
        .output()
        .map_err(io_error(Path::new("launchctl")))
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> Failure {
    let path = path.to_path_buf();
    move |source| Failure::Io { path, source }
}

/// The service as launchd takes it. It gets the `PATH` of now, as launchd's own has neither the extensions nor the
/// agent they ask.
fn describe(bin: &str, path: &str, log: &str) -> String {
    let [bin, path, log] =
        [bin, path, log].map(|text| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{bin}</string>
		<string>serve</string>
	</array>
	<key>EnvironmentVariables</key>
	<dict>
		<key>PATH</key>
		<string>{path}</string>
	</dict>
	<key>RunAtLoad</key>
	<true/>
	<key>StandardOutPath</key>
	<string>{log}</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
    )
}
