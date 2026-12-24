//! `grove telegram setup`: keeps the token and claims the owner.

use crate::api::{Api, ApiError};
use crate::decide::is_start;
use crate::{Failure, config, secret};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// How long to wait for the owner's `/start`.
const WAIT: Duration = Duration::from_secs(600);

pub fn setup() -> Result<(), Failure> {
    let grove = std::env::var_os("GROVE_BIN")
        .ok_or_else(|| Failure::Said("run this as `grove telegram`: GROVE_BIN is not set".to_owned()))?;
    let grove = Path::new(&grove);
    let home = std::env::home_dir().unwrap_or_default();
    let path = config::path(&home);
    let text = config::read(&path)?;
    let named = config::read_named(&text, &path)?;
    // Before anything is stored, so an abort stores nothing.
    let (graph, chosen) = match named.graphs {
        Some(roots) => (roots[0].clone(), None),
        None => {
            let root = choose(&named.choices, &path)?;
            (root.clone(), Some(root))
        }
    };
    config::expand(&graph, &home, &path)?;
    let graph_name = config::name(std::path::Path::new(&graph));

    // Telegram lets one program read the bot's messages, and the service's bot would not know the new owner.
    let stopped = stop_service(grove);
    let done = claim(grove, &path, &graph_name, chosen.as_deref());
    // Also when it failed.
    let started = stopped.then(|| start_service(grove));
    if let Some(Ok(line)) = &started {
        println!("{line}");
    }
    if let (Some(Err(failure)), Err(_)) = (&started, &done) {
        // The claim's error is the one returned.
        let _ = writeln!(io::stderr(), "grove telegram: {failure}");
    }
    done?;
    match started {
        Some(Ok(_)) => println!("The service runs it."),
        Some(Err(failure)) => return Err(failure),
        None => println!("Start it with grove serve on."),
    }
    Ok(())
}

/// Stops the service when it is running, and says so. Whether it was.
fn stop_service(grove: &Path) -> bool {
    let running = Command::new(grove)
        .args(["serve", "status"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<serde_json::Value>(&output.stdout).ok())
        .is_some_and(|status| status["running"] == true);
    if running {
        println!("Stopping the service while setting up.");
        // If it won't stop, the bot's 409 says so.
        let _ = Command::new(grove).args(["serve", "stop"]).output();
    }
    running
}

/// Turns the service on again, and returns what it says.
fn start_service(grove: &Path) -> Result<String, Failure> {
    let output = Command::new(grove)
        .args(["serve", "start"])
        .output()
        .map_err(|source| Failure::Program {
            program: grove.display().to_string(),
            source,
        })?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() {
        Ok(said)
    } else {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(Failure::Said(format!("{why}\nStart the service with grove serve on.")))
    }
}

/// Keeps the token and claims the owner: what is done with the service stopped.
fn claim(grove: &Path, path: &Path, graph_name: &str, chosen: Option<&str>) -> Result<(), Failure> {
    let token = rpassword::prompt_password("Token from @BotFather: ").map_err(Failure::Input)?;
    let api = Api::new(token.trim().to_owned());
    let bot = api.get_me().map_err(|error| match error {
        ApiError::Unauthorized => {
            Failure::Said("Telegram doesn't know this token. Copy it again from @BotFather.".to_owned())
        }
        other => Failure::Said(format!("cannot reach Telegram: {other}")),
    })?;
    secret::store(grove, token.trim())?;
    println!(
        "Kept in the Keychain. Now send /start to @{} from your phone. Waiting… (ten minutes)",
        bot.username
    );

    let (owner, first_name) = wait_for_start(&api, graph_name)?;
    write_owner(path, owner, chosen)?;
    println!("Answering {first_name} only. It saves to {graph_name}.");
    Ok(())
}

/// Names the owner in the configuration as it is now: it may have changed in the minutes since setup began.
fn write_owner(path: &Path, owner: i64, chosen: Option<&str>) -> Result<(), Failure> {
    let claimed = config::claim(&config::read(path)?, path, owner, chosen)?;
    config::write(path, &claimed)
}

/// The root the owner picks from the numbered ones of the configuration.
fn choose(roots: &[String], path: &std::path::Path) -> Result<String, Failure> {
    if roots.is_empty() {
        return Err(Failure::Said(format!("Name a graph in {} first.", path.display())));
    }
    for (number, root) in roots.iter().enumerate() {
        println!("{}. {root}", number + 1);
    }
    print!("Number of the graph the bot saves to: ");
    io::stdout().flush().map_err(Failure::Input)?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).map_err(Failure::Input)?;
    line.trim()
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| roots.get(index))
        .cloned()
        .ok_or_else(|| Failure::Said(format!("{:?} is not one of the numbers above.", line.trim())))
}

/// Waits for a `/start` in a private chat, answers it and confirms what was read. Returns the account's number and name.
fn wait_for_start(api: &Api, graph_name: &str) -> Result<(i64, String), Failure> {
    let deadline = Instant::now() + WAIT;
    // A /start sent before setup began may be a stranger's, waiting in Telegram's queue.
    let began = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs().cast_signed());
    let mut offset = None;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Failure::Said(
                "No /start came in ten minutes. Run grove telegram setup again.".to_owned(),
            ));
        }
        let updates = api.get_updates(offset, left.as_secs().min(30)).map_err(poll_failure)?;
        for update in updates {
            offset = Some(update.update_id + 1);
            let Some(message) = update.message else { continue };
            let from = message.from.filter(|_| message.chat.r#type == "private");
            let starts = message.text.as_deref().is_some_and(is_start) && message.date >= began;
            if let (Some(from), true) = (from, starts) {
                let reply = format!("This bot now saves what you send to {graph_name}.");
                api.send_message(message.chat.id, &reply, Some(message.message_id), &[])
                    .map_err(poll_failure)?;
                // What was read is marked, so `serve` doesn't see it again.
                api.get_updates(offset, 0).map_err(poll_failure)?;
                return Ok((from.id, from.first_name));
            }
        }
    }
}

fn poll_failure(error: ApiError) -> Failure {
    if matches!(error, ApiError::Conflict) {
        return Failure::Said(
            "The service, or a grove telegram serve elsewhere, is reading the bot's messages. Stop it, then run setup again.".to_owned(),
        );
    }
    Failure::Said(format!("cannot reach Telegram: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::os::unix::fs::PermissionsExt;

    /// A `grove` that records its arguments in `calls` beside it, and says what `serve status` should.
    fn fake_grove(status: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::TempDir::new().expect("a temp dir");
        let path = dir.path().join("grove");
        let script = format!(
            "#!/bin/sh\necho \"$@\" >> \"$(dirname \"$0\")/calls\"\n\
             case \"$2\" in status) {status};; start) echo 'The service is on.';; esac\n"
        );
        // Written by a process of its own: a file this one has open for writing is also open in what other tests start
        // meanwhile, and Linux runs no file that is.
        let written = Command::new("/bin/sh")
            .args(["-c", "printf %s \"$1\" > \"$0\""])
            .arg(&path)
            .arg(script)
            .status();
        assert!(written.expect("sh runs").success(), "a script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("executable");
        (dir, path)
    }

    fn calls(dir: &tempfile::TempDir) -> String {
        std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default()
    }

    #[gtest]
    fn the_owner_is_written_to_the_configuration_as_it_is_then_and_a_link_stays_one() {
        let dir = tempfile::TempDir::new().expect("a temp dir");
        let (real, path) = (dir.path().join("real.toml"), dir.path().join("config.toml"));
        std::os::unix::fs::symlink(&real, &path).expect("a link");

        let dangling = write_owner(&path, 5, None);
        std::fs::write(&real, "[[graphs]]\nroot = \"/a\"\nallow = []\n").expect("a file");
        write_owner(&path, 5, Some("/a")).expect("written");

        expect_that!(dangling.is_err(), eq(true));
        expect_that!(path.is_symlink(), eq(true));
        expect_eq!(
            std::fs::read_to_string(&real).expect("a file"),
            "[[graphs]]\nroot = \"/a\"\nallow = []\n\n[telegram]\nowner = 5\ngraphs = [\"/a\"]\n"
        );
    }

    #[gtest]
    fn a_running_service_is_stopped_and_started_again() {
        let (dir, grove) = fake_grove("echo '{\"running\": true}'");

        let stopped = stop_service(&grove);
        let started = start_service(&grove).expect("it starts");

        expect_that!(stopped, eq(true));
        expect_eq!(started, "The service is on.");
        expect_eq!(calls(&dir), "serve status\nserve stop\nserve start\n");
    }

    #[gtest]
    fn a_service_that_is_off_or_cannot_be_asked_is_left_alone() {
        let (off_dir, off) = fake_grove("echo '{\"running\": false}'");
        let (failing_dir, failing) = fake_grove("exit 1");

        expect_that!(stop_service(&off), eq(false));
        expect_that!(stop_service(&failing), eq(false));
        expect_that!(stop_service(Path::new("/no/such/grove")), eq(false));
        expect_eq!(calls(&off_dir), "serve status\n");
        expect_eq!(calls(&failing_dir), "serve status\n");
    }
}
