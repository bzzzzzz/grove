//! What a worker asks of the machine it runs on: that the agents can't read its token there, and whether `gh` and the
//! agent's tool are signed in.
//!
//! The agents run as the same user as the loop, so the system lets them look into it unless told otherwise. On Linux a
//! process can close itself to the user's other programs, memory and environment both. On a Mac `ps` shows anyone the
//! environment that a program of the same user was started with, so a token may not come in that way.

use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;

use super::Tool;

/// A sign-in of the machine that runs need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    /// `gh`, for GitHub.
    GitHub,
    Claude,
}

impl SignIn {
    /// Those that runs of `tool` need. Copilot CLI has no command that says whether it is signed in.
    pub const fn needed_by(tool: Tool) -> &'static [Self] {
        match tool {
            Tool::Claude => &[Self::GitHub, Self::Claude],
            Tool::Copilot => &[Self::GitHub],
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Claude => "Claude",
        }
    }

    /// The command that signs in.
    pub const fn command(self) -> &'static str {
        match self {
            Self::GitHub => "gh auth login",
            Self::Claude => "claude auth login",
        }
    }

    /// The command that says whether it is signed in, by how it exits.
    const fn status(self) -> &'static [&'static str] {
        match self {
            Self::GitHub => &["gh", "auth", "status"],
            Self::Claude => &["claude", "auth", "status"],
        }
    }
}

/// Whether the machine is signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignedIn {
    /// It is, as this account when it is known.
    As(Option<String>),
    No,
    /// The program isn't there.
    NotInstalled,
}

/// Why a token in the environment would be an agent's to take.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenInSight {
    #[error("on a Mac, any program of yours can read the token in UPHEAP_TOKEN, and so could the agents")]
    OnAMac,
    #[error("{program} (process {pid}) has the token in its environment too, where the agents could read it")]
    InProgram { program: String, pid: u32 },
}

/// The machine a worker runs on.
pub trait Machine: Send + Sync {
    /// Closes this process to the user's other programs, where the system can.
    fn hide(&self);

    /// Whether another program could read `token`, which this process was started with. Asked once it is hidden.
    fn token_in_sight(&self, token: &str) -> Option<TokenInSight>;

    fn signed_in(&self, sign_in: SignIn) -> Pin<Box<dyn Future<Output = SignedIn> + Send + '_>>;

    /// Whether an agent finds `grove` here, to read a graph with.
    fn has_grove(&self) -> bool;
}

/// This machine.
pub struct SystemMachine;

impl Machine for SystemMachine {
    fn hide(&self) {
        #[cfg(target_os = "linux")]
        if let Err(error) = rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable) {
            tracing::warn!(%error, "couldn't close this process to other programs");
        }
    }

    #[cfg(target_os = "linux")]
    fn token_in_sight(&self, token: &str) -> Option<TokenInSight> {
        program_with(token)
    }

    #[cfg(not(target_os = "linux"))]
    fn token_in_sight(&self, _token: &str) -> Option<TokenInSight> {
        Some(TokenInSight::OnAMac)
    }

    fn has_grove(&self) -> bool {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        let beside = std::env::current_exe().ok();
        let beside = beside
            .iter()
            .filter_map(|own| own.parent())
            .map(|folder| folder.join("grove"));
        std::env::split_paths(&folders)
            .map(|folder| folder.join("grove"))
            .chain(beside)
            .any(|program| program.is_file())
    }

    fn signed_in(&self, sign_in: SignIn) -> Pin<Box<dyn Future<Output = SignedIn> + Send + '_>> {
        Box::pin(async move {
            let [program, arguments @ ..] = sign_in.status() else {
                return SignedIn::NotInstalled;
            };
            let output = super::program(program)
                .args(arguments)
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output()
                .await;
            match output {
                Ok(output) if output.status.success() => {
                    let said = [output.stdout, output.stderr].concat();
                    SignedIn::As(account(sign_in, &String::from_utf8_lossy(&said)))
                }
                Ok(_) => SignedIn::No,
                Err(error) => {
                    tracing::warn!(program, %error, "couldn't ask whether it is signed in");
                    SignedIn::NotInstalled
                }
            }
        })
    }
}

/// The account that `gh auth status` names first, which is the one it uses: `Logged in to github.com account ada
/// (keyring)`. Claude's is an email address, which has no place in a container's log.
fn account(sign_in: SignIn, said: &str) -> Option<String> {
    if sign_in != SignIn::GitHub {
        return None;
    }
    let (_, after) = said.split_once(" account ")?;
    after.split_whitespace().next().map(str::to_owned)
}

/// A program of this user, other than this one, that has `token` in the environment it was started with: a shell that
/// started `upheap` without `exec`, or a container's `init`.
#[cfg(target_os = "linux")]
fn program_with(token: &str) -> Option<TokenInSight> {
    let own = std::process::id();
    let programs = std::fs::read_dir("/proc").ok()?;
    programs.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        if pid == own {
            return None;
        }
        let environment = std::fs::read(entry.path().join("environ")).ok()?;
        let has = environment
            .windows(token.len().max(1))
            .any(|window| window == token.as_bytes());
        has.then(|| TokenInSight::InProgram {
            program: std::fs::read_to_string(entry.path().join("comm"))
                .map_or_else(|_| "a program".to_owned(), |name| name.trim().to_owned()),
            pid,
        })
    })
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn githubs_account_is_the_first_that_gh_names() {
        let said = "github.com\n  ✓ Logged in to github.com account ada (keyring)\n  - Active account: true\n\n  \
                    ✓ Logged in to github.com account other (keyring)\n";

        expect_that!(account(SignIn::GitHub, said), some(eq("ada")));
        expect_that!(account(SignIn::GitHub, "something else"), none());
    }

    #[gtest]
    fn claudes_account_is_never_said() {
        expect_that!(account(SignIn::Claude, "{\"account \": \"ada@example.com\"}"), none());
    }

    /// Not a test: a program that hides itself, says so on its output, and stays.
    #[cfg(target_os = "linux")]
    #[gtest]
    fn hides_and_stays() {
        if std::env::var_os("HIDES_AND_STAYS").is_some() {
            SystemMachine.hide();
            println!("hidden");
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }

    #[cfg(target_os = "linux")]
    #[gtest]
    fn a_program_of_the_same_user_cant_look_into_one_that_hid() -> googletest::Result<()> {
        use std::io::BufRead;

        // Arrange
        let secret = format!("upw_test{}", std::process::id());
        let start = |hides: bool| {
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args(["--exact", "agent::machine::tests::hides_and_stays", "--nocapture"])
                .env("KEPT", &secret)
                .stdout(Stdio::piped());
            if hides {
                command.env("HIDES_AND_STAYS", "1");
                let mut child = command.spawn().unwrap();
                let output = std::io::BufReader::new(child.stdout.take().unwrap());
                let hidden = output
                    .lines()
                    .any(|line| line.is_ok_and(|line| line.contains("hidden")));
                assert!(hidden, "it never hid");
                child
            } else {
                let mut sleep = std::process::Command::new("sleep");
                sleep.arg("60").env("KEPT", &secret).spawn().unwrap()
            }
        };

        // Act
        let mut hidden = start(true);
        let seen_hidden = program_with(&secret);
        let files = ["environ", "mem", "maps"].map(|file| {
            std::fs::File::open(format!("/proc/{}/{file}", hidden.id())).map(|mut open| {
                let mut some = [0_u8; 16];
                std::io::Read::read(&mut open, &mut some)
            })
        });
        let descriptors = std::fs::read_dir(format!("/proc/{}/fd", hidden.id())).is_ok();
        let mut open = start(false);
        // `spawn` returns once the new program is there, with its own environment.
        let seen_open = program_with(&secret);
        let _ = (hidden.kill(), hidden.wait(), open.kill(), open.wait());

        // Assert
        expect_that!(seen_hidden, none());
        for file in files {
            expect_that!(matches!(file, Err(_) | Ok(Err(_))), eq(true));
        }
        expect_that!(descriptors, eq(false));
        verify_that!(
            seen_open,
            some(matches_pattern!(TokenInSight::InProgram {
                pid: eq(&open.id()),
                ..
            }))
        )
    }
}
