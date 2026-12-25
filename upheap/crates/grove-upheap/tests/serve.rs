//! `grove upheap serve`, run as the service runs it: a temporary home with its configuration, a graph made by `grove init`,
//! the token in the environment, and a free port.

use anyhow::{Context, Result, ensure};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const TOKEN: &str = "uph_the-owners-token-for-tests";

/// `grove`, at `$GROVE_BIN` or where `cargo build -p grove` at the repository root puts it.
fn grove_binary() -> Result<PathBuf> {
    let binary = std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/grove"));
    ensure!(
        binary.exists(),
        "build grove first: cargo build -p grove at the repository root"
    );
    Ok(binary)
}

/// A home with a configuration naming a graph, and the port the server is to listen on.
struct Home {
    dir: tempfile::TempDir,
    port: u16,
    /// The `grove` the server is given, when not the real one.
    grove: Option<PathBuf>,
}

/// A port that nothing listens on, and that no other test here gets. Below those the system gives to outgoing
/// connections, or one of them could take it before the server does.
fn free_port() -> u16 {
    static START: LazyLock<u64> = LazyLock::new(|| RandomState::new().build_hasher().finish() % 20_000);
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    loop {
        let next = (*START + TAKEN.fetch_add(1, Ordering::Relaxed)) % 20_000;
        let port = 10_000 + next as u16;
        // Asked by connecting: a listener opened here could be inherited by a program another test starts just then,
        // and would hold the port.
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            return port;
        }
    }
}

impl Home {
    fn new() -> Result<Home> {
        let dir = tempfile::tempdir()?;
        let graph = dir.path().join("Tasks");
        fs::create_dir(&graph)?;
        let made = Command::new(grove_binary()?).arg("init").arg(&graph).output()?;
        ensure!(made.status.success(), "grove init failed");
        let port = free_port();
        let config = dir.path().join(".config/typed-graph/config.toml");
        fs::create_dir_all(config.parent().context("a folder")?)?;
        fs::write(
            &config,
            format!("[upheap]\ngraph = \"~/Tasks\"\nfolder = \"Personal\"\nport = {port}\n"),
        )?;
        Ok(Home { dir, port, grove: None })
    }

    fn graph(&self) -> PathBuf {
        self.dir.path().join("Tasks")
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// A `grove` that is the real one, except that when `$HOME/arm` is there its next `apply` goes through and then says it
    /// failed, as a write does that is interrupted after it has landed.
    fn grove_that_fails_once_after_applying(&self) -> Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let script = self.dir.path().join("grove-flaky");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\n'{}' \"$@\" || exit $?\ncase \"$*\" in *' apply'*) if [ -e '{arm}' ]; then rm '{arm}'; exit 1; fi;; esac\n",
                grove_binary()?.display(),
                arm = self.dir.path().join("arm").display(),
            ),
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        Ok(script)
    }

    fn command(&self) -> Result<Command> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_grove-upheap"));
        command
            .arg("serve")
            .env("HOME", self.dir.path())
            .env("USER", "ada")
            .env("GROVE_BIN", self.grove.clone().map_or_else(grove_binary, Ok)?)
            .env("GROVE_UPHEAP_TOKEN", TOKEN)
            // As `grove` starts an extension: the notices are left in its name.
            .env("GROVE_EXTENSION", "upheap")
            .stdin(Stdio::null());
        Ok(command)
    }

    /// Starts the server and waits until it answers.
    async fn serve(&self) -> Result<Running> {
        let log = self.dir.path().join(format!("log-{}", self.port));
        let out = fs::File::options().create(true).append(true).open(&log)?;
        let child = self.command()?.stdout(out.try_clone()?).stderr(out).spawn()?;
        let mut running = Running(Some(child));
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until {
            if let Some(status) = running.child()?.try_wait()? {
                anyhow::bail!("the server ended with {status}: {}", fs::read_to_string(&log)?);
            }
            if client()
                .get(self.url("/api/v1/me"))
                .bearer_auth(TOKEN)
                .send()
                .await
                .is_ok()
            {
                return Ok(running);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::bail!("the server didn't answer: {}", fs::read_to_string(&log)?)
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let response = client().get(self.url(path)).bearer_auth(TOKEN).send().await?;
        ensure!(response.status().is_success(), "GET {path}: {}", response.status());
        Ok(response.json().await?)
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.post_as(TOKEN, path, body).await
    }

    async fn post_as(&self, token: &str, path: &str, body: Value) -> Result<Value> {
        let response = client()
            .post(self.url(path))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        ensure!(status.is_success(), "POST {path}: {status} {text}");
        Ok(serde_json::from_str(&text)?)
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

/// Stopped when dropped, so a failing test leaves nothing running.
struct Running(Option<Child>);

impl Running {
    fn child(&mut self) -> Result<&mut Child> {
        self.0.as_mut().context("a child that is running")
    }

    /// Asks the server to stop, as the service does, and waits for it.
    fn stop(mut self) -> Result<()> {
        let mut child = self.0.take().context("a child")?;
        Command::new("kill").args(["-TERM", &child.id().to_string()]).status()?;
        let status = child.wait()?;
        ensure!(status.success(), "the server stopped with {status}");
        Ok(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Makes the heap "Chores" and an item in it, and returns the item's key.
async fn add_chore(home: &Home) -> Result<String> {
    home.post("/api/v1/teams/ada/heaps", json!({"name": "Chores"})).await?;
    let item = home
        .post(
            "/api/v1/teams/ada/heaps/chores/items",
            json!({"title": "Water the plants", "need": "expected", "description": "Twice a week."}),
        )
        .await?;
    Ok(item["key"].as_str().context("a key")?.to_owned())
}

fn item_file(home: &Home) -> PathBuf {
    home.graph().join("Personal/Chores/Water the plants.md")
}

async fn description(home: &Home, key: &str) -> Result<String> {
    let item = home.get(&format!("/api/v1/teams/ada/heaps/chores/items/{key}")).await?;
    Ok(item["description"].as_str().unwrap_or_default().to_owned())
}

#[gtest]
#[tokio::test]
async fn the_owner_and_one_personal_team_are_there() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;

    let me = home.get("/api/v1/me").await?;

    expect_that!(me["user"]["username"].as_str(), some(eq("ada")));
    let teams = me["teams"].as_array().context("teams")?;
    expect_that!(teams.len(), eq(1));
    expect_that!(teams[0]["personal"], eq(&json!(true)));
    expect_that!(teams[0]["slug"].as_str(), some(eq("ada")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn what_is_made_is_in_the_graph_and_is_still_there_after_a_restart() -> Result<()> {
    let home = Home::new()?;
    let server = home.serve().await?;

    let key = add_chore(&home).await?;

    // Written before the answer came.
    expect_that!(home.graph().join("Personal/Chores").is_dir(), eq(true));
    let file = fs::read_to_string(item_file(&home))?;
    expect_that!(file, contains_substring("Water the plants"));
    expect_that!(file, contains_substring("Twice a week."));
    server.stop()?;
    let _again = home.serve().await?;
    expect_that!(description(&home, &key).await?, contains_substring("Twice a week."));
    expect_that!(
        home.get("/api/v1/me").await?["teams"].as_array().map(Vec::len),
        some(eq(1))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_file_edited_on_disk_is_read_again() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;

    let file = item_file(&home);
    let text = fs::read_to_string(&file)?;
    fs::write(&file, text.replace("Twice a week.", "Every other day."))?;

    let until = Instant::now() + Duration::from_secs(10);
    let mut said = description(&home, &key).await?;
    while !said.contains("Every other day.") && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(200)).await;
        said = description(&home, &key).await?;
    }
    expect_that!(said, contains_substring("Every other day."));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_second_server_on_the_same_graph_refuses() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;

    let second = home.command()?.output()?;

    expect_that!(second.status.success(), eq(false));
    let refusal = format!("Another grove upheap serve is running on {}.", home.graph().display());
    expect_that!(
        String::from_utf8_lossy(&second.stderr).into_owned(),
        contains_substring(refusal.as_str())
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_sign_in_code_opens_one_session() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let made = home.post("/api/v1/local/sign-in-codes", json!(null)).await?;
    let code = made["code"].as_str().context("a code")?;
    let link = home.url(&format!("/local/sign-in?code={code}"));

    let spent = client().get(&link).send().await?;

    expect_that!(spent.status().as_u16(), eq(303));
    expect_that!(spent.headers()["location"].to_str()?, eq("/"));
    let cookie = spent.headers()["set-cookie"].to_str()?.to_owned();
    let session = cookie.split(';').next().context("a cookie")?;
    let me = client()
        .get(home.url("/api/v1/me"))
        .header("cookie", session)
        .send()
        .await?;
    expect_that!(me.status().as_u16(), eq(200));
    expect_that!(me.json::<Value>().await?["user"]["username"].as_str(), some(eq("ada")));
    let again = client().get(&link).send().await?;
    expect_that!(again.status().as_u16(), eq(403));
    expect_that!(again.text().await?, contains_substring("grove upheap open"));
    Ok(())
}

/// Runs `grove-upheap` with `args` against the server of `home`.
fn run(home: &Home, args: &[&str]) -> Result<std::process::Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_grove-upheap"))
        .args(args)
        .env("HOME", home.dir.path())
        .env("GROVE_BIN", grove_binary()?)
        .env("GROVE_UPHEAP_TOKEN", TOKEN)
        .stdin(Stdio::null())
        .output()?)
}

#[gtest]
#[tokio::test]
async fn url_prints_a_link_that_lands_on_its_page_once() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;

    for (args, page) in [
        (&["url"][..], "/"),
        (&["url", "--path", "/waiting"][..], "/waiting"),
        (&["url", "--path", "/a%20b?q=1#h"][..], "/a%20b?q=1#h"),
        (
            &["url", "--path", "/h/ada/a%20b?x=1&y=é"][..],
            "/h/ada/a%20b?x=1&y=%C3%A9",
        ),
    ] {
        let printed = run(&home, args)?;
        let link = String::from_utf8(printed.stdout)?;

        expect_that!(printed.status.success(), eq(true));
        expect_that!(link, starts_with(home.url("/local/sign-in?code=")));
        expect_that!(link.lines().count(), eq(1));
        let spent = client().get(link.trim_end()).send().await?;
        expect_that!(spent.status().as_u16(), eq(303));
        expect_that!(spent.headers()["location"].to_str()?, eq(page));
        expect_that!(spent.headers().contains_key("set-cookie"), eq(true));
        expect_that!(client().get(link.trim_end()).send().await?.status().as_u16(), eq(403));
    }
    Ok(())
}

/// What leads elsewhere, or would end the `Location` header. The command refuses it, and so does the server when the
/// command is gone round.
#[gtest]
#[tokio::test]
async fn a_link_leads_only_to_the_app() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let ask = async |path: &str| -> Result<reqwest::Response> {
        Ok(client()
            .post(home.url("/api/v1/local/sign-in-codes"))
            .bearer_auth(TOKEN)
            .json(&json!({"path": path}))
            .send()
            .await?)
    };

    for path in [
        "",
        "waiting",
        "//evil.example",
        "/\\evil.example",
        "https:",
        "https://evil.example",
        "%2F%2Fevil.example",
        "/\t/evil.example",
        "/waiting\r\nSet-Cookie: a=b",
    ] {
        expect_that!(ask(path).await?.status().as_u16(), eq(422), "{path:?}");
        expect_that!(
            run(&home, &["url", "--path", path])?.status.code(),
            some(eq(2)),
            "{path:?}"
        );
    }
    // Encoded, they are characters of a path on this host, and stay so.
    for path in ["/%2Fevil.example", "/%5Cevil.example", "/a%0D%0ASet-Cookie:%20a=b"] {
        let made: Value = ask(path).await?.json().await?;
        let code = made["code"].as_str().context("a code")?;
        // What the link itself says of a page counts for nothing.
        let link = home.url(&format!("/local/sign-in?code={code}&path=//evil.example"));
        let spent = client().get(link).send().await?;

        expect_that!(spent.headers()["location"].to_str()?, eq(path));
        expect_that!(spent.headers().get_all("set-cookie").iter().count(), eq(1));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn status_counts_what_waits_for_the_owner() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;
    let status = || -> Result<Value> { Ok(serde_json::from_slice(&run(&home, &["status"])?.stdout)?) };

    let before = status()?;
    home.post(
        &format!("/api/v1/teams/ada/heaps/chores/items/{key}/questions"),
        json!({"kind": "question", "text": "Which plants?"}),
    )
    .await?;

    expect_that!(
        before,
        eq(&json!({"attention": 0, "line": "Nothing waits for you", "graph": home.graph()}))
    );
    expect_that!(
        status()?,
        eq(&json!({"attention": 1, "line": "1 waits for you", "graph": home.graph()}))
    );
    Ok(())
}

#[gtest]
fn url_and_status_say_when_nothing_answers() -> Result<()> {
    let home = Home::new()?;

    for command in ["url", "status"] {
        let output = run(&home, &[command])?;

        expect_that!(output.status.code(), some(eq(1)));
        expect_that!(output.stdout.is_empty(), eq(true));
        expect_that!(
            String::from_utf8(output.stderr)?,
            contains_substring(format!("nothing answers at {}.", home.url("/")))
        );
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_sign_in_code_is_made_only_for_the_owners_token() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;

    let without = client().post(home.url("/api/v1/local/sign-in-codes")).send().await?;
    let wrong = client()
        .post(home.url("/api/v1/local/sign-in-codes"))
        .bearer_auth("uph_not-the-token")
        .send()
        .await?;

    expect_that!(without.status().as_u16(), eq(401));
    expect_that!(wrong.status().as_u16(), eq(401));
    Ok(())
}

/// A session of the web app, as its cookie.
async fn sign_in(home: &Home) -> Result<String> {
    let made = home.post("/api/v1/local/sign-in-codes", json!(null)).await?;
    let code = made["code"].as_str().context("a code")?;
    let spent = client()
        .get(home.url(&format!("/local/sign-in?code={code}")))
        .send()
        .await?;
    let cookie = spent.headers()["set-cookie"].to_str()?;
    Ok(cookie.split(';').next().context("a cookie")?.to_owned())
}

#[gtest]
#[tokio::test]
async fn another_computer_gets_the_api_with_a_token_and_nothing_else() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let session = sign_in(&home).await?;
    for (name, value) in [("host", "tasks.example"), ("x-forwarded-for", "10.0.0.1")] {
        let get = |path: &str| client().get(home.url(path)).header(name, value);

        let with_token = get("/api/v1/me").bearer_auth(TOKEN).send().await?;
        expect_that!(with_token.status().as_u16(), eq(200));
        let with_cookie = get("/api/v1/me").header("cookie", &session).send().await?;
        expect_that!(with_cookie.status().as_u16(), eq(401));
        let wrong = get("/api/v1/me").bearer_auth("uph_no").send().await?;
        expect_that!(wrong.status().as_u16(), eq(401));
        for path in ["/", "/local/sign-in?code=x", "/assets/x.js"] {
            let page = get(path).bearer_auth(TOKEN).send().await?;
            expect_that!(page.status().as_u16(), eq(404), "{path}");
        }
        let code = client()
            .post(home.url("/api/v1/local/sign-in-codes"))
            .header(name, value)
            .bearer_auth(TOKEN)
            .send()
            .await?;
        expect_that!(code.status().as_u16(), eq(404));
    }
    Ok(())
}

/// `grove share` names the graphs of the other computer in a header.
#[gtest]
#[tokio::test]
async fn another_computer_gets_the_web_app_only_with_the_graph_of_the_tasks() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let session = sign_in(&home).await?;
    let ask = async |graphs: &str| -> Result<Vec<u16>> {
        let mut statuses = Vec::new();
        for path in ["/api/v1/me", "/"] {
            let request = client().get(home.url(path)).header("cookie", &session);
            statuses.push(request.header("grove-graphs", graphs).send().await?.status().as_u16());
        }
        Ok(statuses)
    };

    // A graph that the configuration doesn't list can't be given.
    expect_that!(ask("Tasks").await?, elements_are![eq(&403), eq(&403)]);
    let config = home.dir.path().join(".config/typed-graph/config.toml");
    let listed = format!("{}[[graphs]]\nroot = \"~/Tasks\"\n", fs::read_to_string(&config)?);
    fs::write(&config, listed)?;
    for (graphs, status) in [("Tasks", 200), ("Life,Tasks", 200), ("Life", 403), ("", 403)] {
        let me = ask(graphs).await?[0];
        expect_that!(me, eq(status), "{graphs:?}");
    }

    // It makes no token: that would be good after it was taken out.
    let made = client()
        .post(home.url("/api/v1/me/personal-tokens"))
        .header("cookie", &session)
        .header("x-csrf-protection", "1")
        .header("grove-graphs", "Tasks")
        .json(&json!({"name": "worker", "expires_in": "30_days"}))
        .send()
        .await?;
    expect_that!(made.status().as_u16(), eq(403));
    expect_that!(made.json::<Value>().await?["code"].as_str(), some(eq("forbidden")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_token_made_for_a_worker_outlives_the_server_until_it_is_revoked() -> Result<()> {
    let home = Home::new()?;
    let server = home.serve().await?;
    let session = sign_in(&home).await?;
    let made: Value = client()
        .post(home.url("/api/v1/me/personal-tokens"))
        .header("cookie", &session)
        .header("x-csrf-protection", "1")
        .json(&json!({"name": "worker", "expires_in": "30_days"}))
        .send()
        .await?
        .json()
        .await?;
    let secret = made["secret"].as_str().context("a secret")?.to_owned();
    let file = home.dir.path().join(".local/state/typed-graph/upheap-tokens.json");
    let kept = fs::read_to_string(&file)?;
    expect_that!(kept, contains_substring("worker"));
    expect_that!(kept, not(contains_substring(secret.as_str())));
    expect_that!(kept, not(contains_substring("This Mac")));
    let me = |secret: String| client().get(home.url("/api/v1/me")).bearer_auth(secret).send();

    server.stop()?;
    let server = home.serve().await?;
    expect_that!(me(secret.clone()).await?.status().as_u16(), eq(200));

    let session = sign_in(&home).await?;
    let id = made["token"]["id"].as_str().context("an id")?;
    let revoked = client()
        .delete(home.url(&format!("/api/v1/me/personal-tokens/{id}")))
        .header("cookie", &session)
        .header("x-csrf-protection", "1")
        .send()
        .await?;
    expect_that!(revoked.status().as_u16(), eq(204));
    server.stop()?;
    let _server = home.serve().await?;
    expect_that!(me(secret).await?.status().as_u16(), eq(401));
    Ok(())
}

/// Adds an item with `title` to "Chores".
async fn add_to_chores(home: &Home, title: &str) -> Result<Value> {
    home.post(
        "/api/v1/teams/ada/heaps/chores/items",
        json!({"title": title, "need": "expected"}),
    )
    .await
}

fn edit_description(home: &Home, from: &str, to: &str) -> Result<()> {
    let file = item_file(home);
    let text = fs::read_to_string(&file)?;
    fs::write(&file, text.replace(from, to))?;
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_edit_made_just_before_a_change_is_kept() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;

    edit_description(&home, "Twice a week.", "Every other day.")?;
    add_to_chores(&home, "Feed the cat").await?;

    expect_that!(description(&home, &key).await?, contains_substring("Every other day."));
    expect_that!(
        fs::read_to_string(item_file(&home))?,
        contains_substring("Every other day.")
    );
    expect_that!(home.graph().join("Personal/Chores/Feed the cat.md").is_file(), eq(true));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_edit_made_just_after_a_change_is_picked_up_and_kept() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;

    add_to_chores(&home, "Feed the cat").await?;
    edit_description(&home, "Twice a week.", "Every other day.")?;
    let until = Instant::now() + Duration::from_secs(10);
    while !description(&home, &key).await?.contains("Every other day.") && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    add_to_chores(&home, "Walk the dog").await?;

    expect_that!(description(&home, &key).await?, contains_substring("Every other day."));
    expect_that!(
        fs::read_to_string(item_file(&home))?,
        contains_substring("Every other day.")
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_change_that_cannot_be_written_is_refused_and_not_kept() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new()?;
    let _server = home.serve().await?;
    add_chore(&home).await?;
    // `grove apply` can't take its lock in a folder it can't write, and so changes nothing.
    let folder = home.graph().join(".typed-graph");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555))?;

    let refused = client()
        .post(home.url("/api/v1/teams/ada/heaps/chores/items"))
        .bearer_auth(TOKEN)
        .json(&json!({"title": "Feed the cat", "need": "expected"}))
        .send()
        .await?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;

    expect_that!(refused.status().as_u16(), eq(503));
    let problem: Value = refused.json().await?;
    expect_that!(problem["code"].as_str(), some(eq("graph_not_written")));
    expect_that!(problem["request_id"].as_str(), some(not(eq(""))));
    let items = home.get("/api/v1/teams/ada/heaps/chores/items").await?.to_string();
    expect_that!(items, not(contains_substring("Feed the cat")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_change_that_landed_although_the_write_said_it_failed_is_answered_as_made() -> Result<()> {
    let mut home = Home::new()?;
    home.grove = Some(home.grove_that_fails_once_after_applying()?);
    let _server = home.serve().await?;
    add_chore(&home).await?;
    fs::write(home.dir.path().join("arm"), "")?;

    let made = add_to_chores(&home, "Feed the cat").await?;

    expect_that!(made["title"].as_str(), some(eq("Feed the cat")));
    expect_that!(home.graph().join("Personal/Chores/Feed the cat.md").is_file(), eq(true));
    let items = home.get("/api/v1/teams/ada/heaps/chores/items").await?.to_string();
    expect_that!(items, contains_substring("Feed the cat"));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_write_interrupted_after_its_journal_is_unsure_until_the_graph_can_be_read_and_then_consistent() -> Result<()>
{
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new()?;
    let _server = home.serve().await?;
    add_chore(&home).await?;
    let folder = home.graph().join("Personal/Chores");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555))?;

    let refused = client()
        .post(home.url("/api/v1/teams/ada/heaps/chores/items"))
        .bearer_auth(TOKEN)
        .json(&json!({"title": "Feed the cat", "need": "expected"}))
        .send()
        .await?;
    let read = client().get(home.url("/api/v1/me")).bearer_auth(TOKEN).send().await?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;

    // The graph can't be read while the interrupted write waits, so nothing is said of what it did.
    expect_that!(refused.status().as_u16(), eq(503));
    expect_that!(
        refused.json::<Value>().await?["code"].as_str(),
        some(eq("graph_write_unsure"))
    );
    expect_that!(read.status().as_u16(), eq(503));
    // The next change starts from the graph, in which `grove` finished the write.
    add_to_chores(&home, "Walk the dog").await?;
    let items = home.get("/api/v1/teams/ada/heaps/chores/items").await?.to_string();
    expect_that!(items, contains_substring("Walk the dog"));
    // `grove` finished the write: the graph and the database both hold the item the 503 spoke of.
    expect_that!(items, contains_substring("Feed the cat"));
    expect_that!(home.graph().join("Personal/Chores/Feed the cat.md").is_file(), eq(true));
    Ok(())
}

/// Runs `grove-upheap setup` in `home` as `grove` would, with a Keychain that is a file in the home.
fn set_up(home: &std::path::Path) -> Result<std::process::Output> {
    use std::os::unix::fs::PermissionsExt;
    let security = home.join("security");
    fs::write(
        &security,
        "#!/bin/sh\nitem=\"$HOME/item\"\n\
         if [ \"$1\" = -i ]; then read -r command; set -- $command; printf %s \"$8\" | xxd -r -p > \"$item\"\n\
         echo '[browse]' >> \"$HOME/.config/typed-graph/config.toml\"; exit; fi\n\
         [ \"$3 $5\" = 'grove-upheap token' ] && [ -e \"$item\" ] || exit 44\ncat \"$item\"\n",
    )?;
    fs::set_permissions(&security, fs::Permissions::from_mode(0o755))?;
    Ok(Command::new(env!("CARGO_BIN_EXE_grove-upheap"))
        .args(["setup", "--graph", "~/New"])
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GROVE_UPHEAP_TOKEN")
        .env("GROVE_BIN", grove_binary()?)
        .env("GROVE_EXTENSION", "upheap")
        .env("GROVE_SECURITY", &security)
        .stdin(Stdio::null())
        .output()?)
}

#[gtest]
fn setup_keeps_one_token_and_names_the_graph_in_the_configuration_as_it_is_then() -> Result<()> {
    let home = tempfile::tempdir()?;
    fs::create_dir_all(home.path().join(".config/typed-graph"))?;
    let real = home.path().join("real.toml");
    fs::write(&real, "")?;
    std::os::unix::fs::symlink(&real, home.path().join(".config/typed-graph/config.toml"))?;

    let first = set_up(home.path())?;
    let token = fs::read_to_string(home.path().join("item"))?;
    let again = set_up(home.path())?;

    expect_that!(
        first.status.success(),
        eq(true),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    expect_that!(again.status.success(), eq(true));
    expect_that!(token, starts_with("uph_"));
    expect_that!(fs::read_to_string(home.path().join("item"))?, eq(&token));
    expect_that!(home.path().join("New/graph.toml").is_file(), eq(true));
    expect_that!(
        fs::read_to_string(&real)?,
        // The Keychain here adds the first table while setup waits for it.
        eq("[browse]\n\n[upheap]\ngraph = \"~/New\"\nfolder = \"Tasks\"\nport = 4870\n")
    );
    expect_that!(
        home.path().join(".config/typed-graph/config.toml").is_symlink(),
        eq(true)
    );
    let said = String::from_utf8_lossy(&first.stdout).into_owned();
    expect_that!(said.contains(token.as_str()), eq(false));
    Ok(())
}

#[gtest]
fn setup_refuses_a_folder_that_holds_something_else() -> Result<()> {
    let home = tempfile::tempdir()?;
    let graph = home.path().join("New");
    fs::create_dir_all(&graph)?;
    fs::create_dir_all(home.path().join(".config/typed-graph"))?;
    let made = Command::new(grove_binary()?).arg("init").arg(&graph).output()?;
    ensure!(made.status.success(), "grove init failed");
    fs::create_dir(graph.join("tasks"))?;
    fs::write(graph.join("tasks/Mine.md"), "Mine.\n")?;

    let refused = set_up(home.path())?;

    expect_that!(refused.status.success(), eq(false));
    expect_that!(
        String::from_utf8_lossy(&refused.stderr).into_owned(),
        contains_substring("--folder")
    );
    expect_that!(home.path().join("item").exists(), eq(false));
    expect_that!(home.path().join(".config/typed-graph/config.toml").exists(), eq(false));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_folder_is_named_in_the_configuration_and_renamed_with_it_beside_what_else_there_is() -> Result<()> {
    let home = Home::new()?;
    fs::create_dir(home.graph().join("Lamps"))?;
    fs::write(home.graph().join("Lamps/Desk.md"), "Mine.\n")?;
    let server = home.serve().await?;
    add_chore(&home).await?;
    server.stop()?;
    let config = home.dir.path().join(".config/typed-graph/config.toml");
    let named = fs::read_to_string(&config)?.replace("Personal", "My work");
    fs::write(&config, named)?;

    let _server = home.serve().await?;

    expect_that!(
        home.graph().join("My work/Chores/Water the plants.md").is_file(),
        eq(true)
    );
    expect_that!(home.graph().join("Personal").exists(), eq(false));
    expect_that!(fs::read_to_string(home.graph().join("Lamps/Desk.md"))?, eq("Mine.\n"));
    let heap = home.get("/api/v1/teams/ada/heaps/my-work").await?;
    expect_that!(heap["name"].as_str(), some(eq("My work")));
    Ok(())
}

#[gtest]
fn grove_reads_what_it_says_of_itself() -> Result<()> {
    let home = tempfile::tempdir()?;
    let folder = PathBuf::from(env!("CARGO_BIN_EXE_grove-upheap"))
        .parent()
        .context("a folder")?
        .to_path_buf();
    // Named, as it isn't beside `grove` here.
    let config = home.path().join(".config/typed-graph/config.toml");
    fs::create_dir_all(config.parent().context("a folder")?)?;
    fs::write(&config, "[upheap]\n")?;

    let output = Command::new(grove_binary()?)
        .arg("extensions")
        .env("HOME", home.path())
        .env("PATH", folder)
        // Not the real Keychain: here it can't be read.
        .env("GROVE_SECURITY", "/usr/bin/false")
        .output()?;
    let listed: Vec<Value> = serde_json::from_slice(&output.stdout)?;
    let own = listed.iter().find(|one| one["name"] == "upheap").context("listed")?;

    expect_that!(own["state"].as_str(), some(eq("needs_setup")));
    expect_that!(own["description"]["serves"].as_bool(), some(eq(true)));
    expect_that!(own["description"]["page"].as_bool(), some(eq(true)));
    expect_that!(own["description"]["status"].as_bool(), some(eq(true)));
    expect_that!(own["description"]["scope"].as_str(), some(eq("person")));
    Ok(())
}

/// Sends the item to the owner's agent, claims it as the loop does, and gives the run's ID and token.
async fn start_run(home: &Home, key: &str) -> Result<(String, String)> {
    let accepted = client()
        .put(home.url("/api/v1/teams/ada/heaps/chores/agent"))
        .bearer_auth(TOKEN)
        .send()
        .await?;
    ensure!(accepted.status().is_success(), "PUT agent: {}", accepted.status());
    home.post(
        &format!("/api/v1/teams/ada/heaps/chores/items/{key}/turn"),
        json!({"reach": "one"}),
    )
    .await?;
    claim(home).await
}

async fn claim(home: &Home) -> Result<(String, String)> {
    let claimed = home.post("/api/v1/work/runs", json!({"heaps": ["ada/chores"]})).await?;
    let run = claimed["run"]["id"].as_str().context("a run")?.to_owned();
    let token = claimed["run_token"].as_str().context("a run token")?.to_owned();
    Ok((run, token))
}

/// Takes the notices away, as the app does, once there are `count`: they are sent after the answer.
async fn take_notices(home: &Home, count: usize) -> Result<Vec<Value>> {
    let folder = home.dir.path().join(".local/state/typed-graph/notices");
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let mut files = Vec::new();
        if folder.exists() {
            for entry in fs::read_dir(&folder)? {
                files.push(entry?.path());
            }
        }
        files.retain(|file| file.extension().is_some_and(|extension| extension == "json"));
        files.sort();
        if files.len() >= count {
            let mut notices = Vec::new();
            for file in files {
                notices.push(serde_json::from_slice(&fs::read(&file)?)?);
                fs::remove_file(file)?;
            }
            return Ok(notices);
        }
        ensure!(Instant::now() < until, "{} notices, not {count}", files.len());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn notice(key: &str, body: &str) -> Value {
    json!({
        "extension": "upheap",
        "title": "Water the plants",
        "body": body,
        "open": format!("/teams/ada/heaps/chores/items/{key}"),
        "key": key,
    })
}

/// The notices come in the order of what they are about, so the first one being the agent's shows that the owner's own
/// question before it told of nothing.
#[gtest]
#[tokio::test]
async fn an_agents_question_is_told_and_the_owners_own_is_not() -> Result<()> {
    let home = Home::new()?;
    let config = home.dir.path().join(".config/typed-graph/config.toml");
    fs::write(&config, format!("{}[share]\n", fs::read_to_string(&config)?))?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;
    let other = add_to_chores(&home, "Buy soil").await?;
    let questions = |key: &str| format!("/api/v1/teams/ada/heaps/chores/items/{key}/questions");
    home.post(
        &questions(other["key"].as_str().context("a key")?),
        json!({"kind": "question", "text": "Which soil?"}),
    )
    .await?;
    let (run, token) = start_run(&home, &key).await?;

    home.post_as(
        &token,
        &questions(&key),
        json!({"kind": "question", "text": "How much water?"}),
    )
    .await?;
    home.post(&format!("/api/v1/work/runs/{run}/finish"), json!({})).await?;

    expect_that!(
        take_notices(&home, 1).await?,
        elements_are![eq(&notice(&key, "Asks: How much water?"))]
    );
    // What is left for other computers names the graph, so that only one that was given it is told.
    let shared = home.dir.path().join(".local/state/typed-graph/shared-notices");
    for entry in fs::read_dir(shared)? {
        let left: Value = serde_json::from_slice(&fs::read(entry?.path())?)?;
        expect_that!(left["graph"], eq(&json!(home.graph())));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn failed_runs_are_told_until_the_item_is_stuck_and_a_stopped_one_is_not() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;
    let (first, _) = start_run(&home, &key).await?;
    let finish = |run: String, failure: &'static str| {
        let home = &home;
        async move {
            home.post(&format!("/api/v1/work/runs/{run}/finish"), json!({"failure": failure}))
                .await
        }
    };

    finish(first, "Stopped by the person.").await?;
    finish(claim(&home).await?.0, "No network").await?;
    finish(claim(&home).await?.0, "No network again").await?;

    let told = take_notices(&home, 2).await?;
    expect_that!(
        told,
        elements_are![
            eq(&notice(&key, "Its agent's run failed: No network")),
            eq(&notice(&key, "Its agent failed 3 times in a row: No network again")),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_stuck_by_the_persons_own_stop_is_not_told() -> Result<()> {
    let home = Home::new()?;
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;
    let (mut run, _) = start_run(&home, &key).await?;
    for failure in ["No network", "No network", "Stopped by the person."] {
        home.post(&format!("/api/v1/work/runs/{run}/finish"), json!({"failure": failure}))
            .await?;
        if failure == "No network" {
            run = claim(&home).await?.0;
        }
    }
    // A failure on another item shows that nothing came between.
    let other = add_to_chores(&home, "Another").await?["key"]
        .as_str()
        .context("a key")?
        .to_owned();
    let (failing, _) = start_run(&home, &other).await?;
    home.post(
        &format!("/api/v1/work/runs/{failing}/finish"),
        json!({"failure": "Last"}),
    )
    .await?;

    let told: Vec<_> = take_notices(&home, 3)
        .await?
        .iter()
        .map(|notice| notice["body"].clone())
        .collect();
    expect_that!(
        told,
        elements_are![
            eq(&json!("Its agent's run failed: No network")),
            eq(&json!("Its agent's run failed: No network")),
            eq(&json!("Its agent's run failed: Last")),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_notice_that_cannot_be_sent_neither_fails_nor_holds_up_the_request_and_is_not_quoted() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut home = Home::new()?;
    let script = home.dir.path().join("grove-that-cannot-notify");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$3\" = notify ]; then sleep 3; cat >&2; exit 1; fi\nexec '{}' \"$@\"\n",
            grove_binary()?.display()
        ),
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    home.grove = Some(script);
    let _server = home.serve().await?;
    let key = add_chore(&home).await?;
    let (run, _) = start_run(&home, &key).await?;
    let log = home.dir.path().join(format!("log-{}", home.port));

    let finished = home
        .post(
            &format!("/api/v1/work/runs/{run}/finish"),
            json!({"failure": "A private reason"}),
        )
        .await?;
    let logged_by_then = fs::read_to_string(&log)?;
    let until = Instant::now() + Duration::from_secs(15);
    while !fs::read_to_string(&log)?.contains("a notice wasn't sent") && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    expect_that!(finished["end"], eq(&json!("failed")));
    expect_that!(logged_by_then, not(contains_substring("a notice wasn't sent")));
    let logged = fs::read_to_string(&log)?;
    expect_that!(logged, contains_substring("a notice wasn't sent: grove notify failed"));
    expect_that!(logged, not(contains_substring("A private reason")));
    expect_that!(logged, not(contains_substring("Water the plants")));
    Ok(())
}
