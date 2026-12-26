//! `upheap work run` as a worker: let in by a code or with a token from the environment, what its runs may reach, and
//! how it stops, against the real API on in-memory SQLite with a stand-in for the agent tool.

mod common;

use std::time::Duration as StdDuration;

use anyhow::{Context, Result};
use cli::{SignIn, ToolReport, ToolStart};
use common::{
    Buffer, HEAP, ONCE, Outcome, StandIn, TestCli, TestServer, TestUser, add_house, add_note, env_of, send_to_agent,
    take_work_from_the_heap, wait_until,
};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;

const LOOP: &[&str] = &["work", "run", "--tool", "claude", "--no-review"];

/// A server with Ada, whose default heap has a note for an agent, and a machine that has no token. Returns the note's
/// key.
async fn with_a_machine() -> Result<(TestServer, TestUser, TestCli, String)> {
    let server = TestServer::start().await?;
    let ada = server.register("ada", "Ada").await?;
    take_work_from_the_heap(&server, &ada).await?;
    let note = add_note(&server, &ada, "Rotate the certs").await?;
    send_to_agent(&server, &ada, &note).await?;
    let mut cli = TestCli::new(&server)?;
    cli.env.hostname = Some("build-box.local".to_owned());
    Ok((server, ada, cli, note))
}

/// [`with_a_machine`], with a token for its environment.
async fn with_a_token() -> Result<(TestServer, TestUser, TestCli, String)> {
    let (server, ada, mut cli, note) = with_a_machine().await?;
    let made = server
        .send(&ada, "POST", "/me/worker-tokens", Some(json!({ "name": "build-box" })))
        .await?;
    cli.env.token = Some(made["secret"].as_str().context("a secret")?.to_owned());
    Ok((server, ada, cli, note))
}

/// An agent that does nothing.
fn idle_agent() -> StandIn {
    StandIn::new(|_| async { Ok(ToolReport::default()) })
}

/// The last code the worker showed.
fn code_in(notes: &str) -> Option<String> {
    let (_, after) = notes.rsplit_once("/let-in-worker#")?;
    after.lines().next().map(str::to_owned)
}

async fn let_in(server: &TestServer, ada: &TestUser, code: &str) -> Result<()> {
    server
        .send(ada, "POST", &format!("/workers/waiting/{code}/let-in"), None)
        .await?;
    Ok(())
}

/// The worker let in as `name`, as the Agents page has it: `null` when none is.
async fn worker_of(server: &TestServer, ada: &TestUser, name: &str) -> Result<Value> {
    let agents = server.send(ada, "GET", "/me/agents", None).await?;
    let agent = agents["agents"]
        .as_array()
        .context("agents")?
        .iter()
        .find(|agent| agent["name"] == name)
        .cloned();
    Ok(agent.map_or(Value::Null, |agent| agent["worker"].clone()))
}

/// Runs a worker with `args`, and lets it in with the code it shows.
async fn run_let_in(
    server: &TestServer,
    ada: &TestUser,
    cli: &TestCli,
    args: &[&str],
    tool: &StandIn,
) -> Result<(Outcome, String)> {
    let (_interrupt, interrupts) = unbounded_channel();
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let looping = cli.run_work_watched(args, tool, interrupts, &stdout, &stderr);
    let person = async {
        wait_until("a code", || code_in(&stderr.contents()).is_some()).await?;
        let code = code_in(&stderr.contents()).context("a code")?;
        let_in(server, ada, &code).await?;
        Ok::<_, anyhow::Error>(code)
    };
    let (outcome, code) = tokio::join!(looping, person);
    Ok((outcome, code?))
}

#[gtest]
#[tokio::test]
async fn a_machine_without_a_token_is_let_in_with_the_code_it_shows() -> Result<()> {
    // Arrange
    let (server, ada, cli, note) = with_a_machine().await?;
    let tool = idle_agent();

    // Act
    let (outcome, code) = run_let_in(&server, &ada, &cli, ONCE, &tool).await?;

    // Assert
    expect_that!(outcome.exited(0), eq(true), "{outcome:?}");
    let said: Vec<&str> = outcome.stderr.lines().take(3).collect();
    expect_that!(
        said,
        elements_are![
            eq(&"GitHub: signed in as ada.  Claude: signed in."),
            eq(&format!(
                "To let this worker in, open  {}/let-in-worker#{code}",
                server.url
            )),
            eq(&format!(
                "or in Upheap open Agents, press Let a worker in, and type  {code}"
            )),
        ]
    );
    expect_that!(
        outcome.stdout,
        starts_with("build-box is let in. Working in Personal with claude.")
    );
    expect_that!(outcome.stdout, contains_substring(note.as_str()));
    let start = &tool.starts()[0];
    expect_that!(env_of(start, "UPHEAP_TOKEN"), some(starts_with("upr_")));
    for file in std::fs::read_dir(cli.config_dir.path())? {
        let text = std::fs::read(file?.path()).unwrap_or_default();
        expect_that!(String::from_utf8_lossy(&text).contains("upw_"), eq(false));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_let_in_by_its_code_signs_out_when_it_stops() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_a_machine().await?;
    let during = std::sync::Arc::new(tokio::sync::Notify::new());
    let ending = std::sync::Arc::new(tokio::sync::Notify::new());
    let tool = StandIn::new({
        let (during, ending) = (during.clone(), ending.clone());
        move |_| {
            let (during, ending) = (during.clone(), ending.clone());
            async move {
                during.notify_one();
                ending.notified().await;
                Ok(ToolReport::default())
            }
        }
    });

    // Act
    let looping = run_let_in(&server, &ada, &cli, ONCE, &tool);
    let looking = async {
        during.notified().await;
        let worker = worker_of(&server, &ada, "build-box").await;
        ending.notify_one();
        worker
    };
    let (outcome, let_in_worker) = tokio::join!(looping, looking);

    // Assert
    expect_that!(outcome?.0.exited(0), eq(true));
    expect_that!(let_in_worker?.is_object(), eq(true));
    expect_that!(worker_of(&server, &ada, "build-box").await?, eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_code_that_lapsed_is_followed_by_a_new_one() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_a_machine().await?;
    let tool = idle_agent();
    let (_interrupt, interrupts) = unbounded_channel();
    let (stdout, stderr) = (Buffer::default(), Buffer::default());

    // Act
    let looping = cli.run_work_watched(ONCE, &tool, interrupts, &stdout, &stderr);
    let person = async {
        wait_until("a code", || code_in(&stderr.contents()).is_some()).await?;
        let first = code_in(&stderr.contents());
        server.advance(Duration::from_minutes(11));
        wait_until("a new code", || code_in(&stderr.contents()) != first).await?;
        let_in(&server, &ada, &code_in(&stderr.contents()).context("a code")?).await
    };
    let (outcome, person) = tokio::join!(looping, person);

    // Assert
    person?;
    expect_that!(outcome.exited(0), eq(true), "{outcome:?}");
    expect_that!(outcome.stderr, contains_substring("Here is a new one."));
    expect_that!(tool.starts().len(), eq(1));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn ctrl_c_while_it_waits_to_be_let_in_ends_it() -> Result<()> {
    // Arrange
    let (_server, _ada, cli, _) = with_a_machine().await?;
    let tool = idle_agent();
    let (interrupt, interrupts) = unbounded_channel();
    let (stdout, stderr) = (Buffer::default(), Buffer::default());

    // Act
    let looping = cli.run_work_watched(LOOP, &tool, interrupts, &stdout, &stderr);
    let person = async {
        wait_until("a code", || code_in(&stderr.contents()).is_some()).await?;
        interrupt.send(cli::Interrupt::CtrlC)?;
        Ok::<_, anyhow::Error>(())
    };
    let (outcome, person) = tokio::join!(looping, person);

    // Assert
    person?;
    expect_that!(outcome.exited(0), eq(true));
    expect_that!(tool.starts().len(), eq(0));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_machine_that_isnt_signed_in_asks_for_nothing_and_says_what_to_run() -> Result<()> {
    // Arrange
    let (_server, _ada, cli, _) = with_a_machine().await?;
    cli.machine.sign_out_of(&[SignIn::GitHub, SignIn::Claude]);

    // Act
    let outcome = cli.run_work(ONCE, &idle_agent()).await;

    // Assert
    expect_that!(outcome.exited(6), eq(true));
    expect_that!(
        outcome.stderr,
        eq("error: this machine isn't signed in to GitHub and Claude\n\
            hint: run gh auth login and claude auth login, then start this again\n")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_token_in_the_environment_needs_no_code_and_outlives_the_loop() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_a_token().await?;
    let tool = idle_agent();

    // Act
    let outcome = cli.run_work(ONCE, &tool).await;

    // Assert
    expect_that!(outcome.exited(0), eq(true), "{outcome:?}");
    expect_that!(outcome.stderr, not(contains_substring("let-in-worker")));
    expect_that!(outcome.stdout, starts_with("build-box is let in."));
    expect_that!(env_of(&tool.starts()[0], "UPHEAP_TOKEN"), some(starts_with("upr_")));
    expect_that!(worker_of(&server, &ada, "build-box").await?.is_object(), eq(true));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_token_that_another_program_has_too_isnt_used() -> Result<()> {
    // Arrange
    let (_server, _ada, mut cli, _) = with_a_token().await?;
    cli.machine.token_in_sight = true;
    let tool = idle_agent();

    // Act
    let outcome = cli.run_work(ONCE, &tool).await;

    // Assert
    expect_that!(outcome.exited(6), eq(true));
    expect_that!(outcome.stderr, contains_substring("sh (process 1) has the token"));
    expect_that!(outcome.stderr, contains_substring("exec upheap"));
    expect_that!(tool.starts().len(), eq(0));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_is_called_what_its_token_says() -> Result<()> {
    // Arrange
    let (_server, _ada, cli, _) = with_a_token().await?;

    // Act
    let other = cli
        .run_work(&[ONCE, &["--name", "other"]].concat(), &idle_agent())
        .await;

    // Assert
    expect_that!(other.exited(0), eq(true));
    expect_that!(
        other.stderr,
        contains_substring("was made for build-box, so this worker is that and not other.")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_takes_no_heaps_from_its_command_line() -> Result<()> {
    // Arrange
    let (_server, _ada, cli, _) = with_a_machine().await?;

    // Act
    let outcome = cli.run_work(&[ONCE, &["--heap", HEAP]].concat(), &idle_agent()).await;

    // Assert
    expect_that!(outcome.exited(2), eq(true));
    expect_that!(outcome.stderr, contains_substring("Agents page"));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_signed_out_during_a_run_stops_the_agent_and_exits_6() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_a_token().await?;
    let tool = StandIn::new(|_| std::future::pending());

    // Act
    let looping = cli.run_work(LOOP, &tool);
    let person = async {
        wait_until("a run", || !tool.starts().is_empty()).await?;
        server.send(&ada, "DELETE", "/me/agents/build-box/worker", None).await
    };
    let (outcome, person) = tokio::join!(tokio::time::timeout(StdDuration::from_secs(20), looping), person);

    // Assert
    person?;
    let outcome = outcome?;
    expect_that!(outcome.exited(6), eq(true), "{outcome:?}");
    expect_that!(outcome.stderr, contains_substring("error: this worker was signed out"));
    expect_that!(tool.stopped(), eq(1));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_whose_machine_lost_a_sign_in_takes_nothing_until_it_is_back() -> Result<()> {
    // Arrange: the first run fails, as the tool is no longer signed in.
    let (server, ada, cli, _) = with_a_token().await?;
    let machine = cli.machine.clone();
    let tool = StandIn::new(move |_| {
        machine.sign_out_of(&[SignIn::Claude]);
        async {
            Ok(ToolReport {
                failure: Some("not signed in".to_owned()),
                ..ToolReport::default()
            })
        }
    });
    let (interrupt, interrupts) = unbounded_channel();
    let (stdout, stderr) = (Buffer::default(), Buffer::default());

    // Act
    let looping = cli.run_work_watched(LOOP, &tool, interrupts, &stdout, &stderr);
    let person = async {
        wait_until("the loss", || {
            stderr.contents().contains("no longer signed in to Claude")
        })
        .await?;
        tokio::time::sleep(StdDuration::from_millis(100)).await;
        let runs_while_out = tool.starts().len();
        let shown = worker_of(&server, &ada, "build-box").await?;
        cli.machine.sign_out_of(&[]);
        wait_until("another run", || tool.starts().len() > runs_while_out).await?;
        interrupt.send(cli::Interrupt::Now)?;
        Ok::<_, anyhow::Error>((runs_while_out, shown))
    };
    let (outcome, person) = tokio::join!(looping, person);

    // Assert
    let (runs_while_out, shown) = person?;
    expect_that!(runs_while_out, eq(1));
    expect_that!(shown["signed_out_of"], eq(&json!(["claude"])));
    expect_that!(outcome.stderr, contains_substring("run claude auth login"));
    expect_that!(outcome.stderr, contains_substring("This machine is signed in again."));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_agent_comments_on_another_item_and_suggests_what_the_next_run_is_told() -> Result<()> {
    // Arrange
    let (server, ada, cli, note) = with_a_token().await?;
    let other = add_note(&server, &ada, "Write the guide").await?;
    let agent = cli.agent();
    let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let tool = StandIn::new({
        let (agent, other, done) = (agent.clone(), other.clone(), done.clone());
        move |start: ToolStart| {
            let (agent, other, done) = (agent.clone(), other.clone(), done.clone());
            async move {
                let commented = agent
                    .upheap(&start, &["comment", "add", &other, "The certs moved."])
                    .await;
                let suggested = agent
                    .upheap_with_stdin(
                        &start,
                        &[
                            "heap",
                            "suggest",
                            "--context-file",
                            "-",
                            "--link",
                            "Docs=https://docs.example.com",
                            "--why",
                            "The certs are in the vault",
                        ],
                        "Certs live in the vault.\n",
                    )
                    .await;
                if let Ok(mut done) = done.lock() {
                    done.extend([commented, suggested]);
                }
                Ok(ToolReport::default())
            }
        }
    });

    // Act
    cli.run_work(ONCE, &tool).await;
    let again = cli.run_work(ONCE, &tool).await;
    let mut person = TestCli::signed_in(&server, &ada).await?;
    person.env.heap = Some(HEAP.to_owned());
    let comments = person.run(&["comment", "list", &other]).await;
    let waiting = person.run(&["question", "list"]).await;

    // Assert
    let done = common::taken(&done)?;
    for outcome in &done {
        expect_that!(outcome.exited(0), eq(true), "{outcome:?}");
    }
    expect_that!(
        done[1].stdout,
        eq("Suggested to the person for ada/personal. Nothing changes until they accept it, so go on.\n")
    );
    expect_that!(comments.stdout, contains_substring(format!(", working on {note}\n")));
    expect_that!(
        waiting.stdout,
        contains_substring("Waiting for me page: 2 changes agents suggest to heaps.")
    );
    expect_that!(again.exited(0), eq(true));
    let starts = tool.starts();
    expect_that!(starts[0].brief, not(contains_substring("## Changes already suggested")));
    expect_that!(
        starts[1].brief,
        contains_substring("- Waits for the person: \"The certs are in the vault\"")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_agent_of_a_worker_cant_use_the_loops_own_commands() -> Result<()> {
    // Arrange
    let (server, ada, cli, _) = with_a_token().await?;
    add_house(&server, &ada).await?;
    let agent = cli.agent();
    let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let tool = StandIn::new({
        let done = done.clone();
        move |start: ToolStart| {
            let (agent, done) = (agent.clone(), done.clone());
            async move {
                let accept = agent.upheap(&start, &["work", "accept", "ada/house"]).await;
                let edit = agent.upheap(&start, &["heap", "edit", "--no-context"]).await;
                if let Ok(mut done) = done.lock() {
                    done.extend([accept, edit]);
                }
                Ok(ToolReport::default())
            }
        }
    });

    // Act
    cli.run_work(ONCE, &tool).await;

    // Assert
    let done = common::taken(&done)?;
    expect_that!(done.len(), eq(2));
    for outcome in &done {
        expect_that!(outcome.exited(0), eq(false), "{outcome:?}");
    }
    Ok(())
}
