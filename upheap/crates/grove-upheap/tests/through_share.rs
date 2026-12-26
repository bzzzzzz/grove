//! Upheap's workers and their agents through `grove share`, with the real programs: the only address that a worker knows,
//! and the one that the person's phone uses.

use anyhow::{Context, Result, ensure};
use googletest::prelude::*;
use grove_testing::{Answer, Running, free_port, keep_secrets_in, run_with, wait_for};
use serde_json::{Value, json};
use std::fs::File;
use std::net::TcpStream;

const TOKEN: &str = "uph_the-owners-token-for-tests";
/// The address that the phone was let in at.
const HOST: &str = "home.example";

struct Home {
    home: grove_testing::Home,
    share: u16,
    upheap: u16,
    /// Stopped in this order.
    running: Vec<Running>,
}

impl Home {
    /// The computer with the graphs: Tasks, which Upheap keeps; Recipes, open to workers; and Life, which isn't. Upheap
    /// and `share` run.
    fn new() -> Result<Self> {
        let home = grove_testing::Home::default();
        let (share, upheap) = (free_port(), free_port());
        home.graph("Tasks");
        for (graph, record) in [("Recipes", "Soup"), ("Life", "Secret plan")] {
            home.graph(graph);
            home.write(&format!("{graph}/{record}.md"), "Two onions.\n");
        }
        home.configure(&format!(
            "[[graphs]]\nroot = \"~/Tasks\"\n[[graphs]]\nroot = \"~/Life\"\n\
             [[graphs]]\nroot = \"~/Recipes\"\nworkers = true\n\
             [share]\nport = {share}\n[upheap]\ngraph = \"~/Tasks\"\nfolder = \"Personal\"\nport = {upheap}\n"
        ));
        let mut home = Self {
            home,
            share,
            upheap,
            running: Vec::new(),
        };
        home.serve("upheap", upheap)?;
        home.serve("share", share)?;
        Ok(home)
    }

    fn run(&self, args: &[&str]) -> Answer {
        run_with(&mut self.command(args), "").into()
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = self.home.grove(args);
        keep_secrets_in(self.home.folder(), &mut command);
        command.env("USER", "ada").env("GROVE_UPHEAP_TOKEN", TOKEN);
        command
    }

    fn serve(&mut self, extension: &str, port: u16) -> Result<()> {
        let log = self.home.path(&format!("{extension}.log"));
        let out = File::create(&log)?;
        let mut command = self.command(&[extension, "serve"]);
        let child = command.stdout(out.try_clone()?).stderr(out).spawn();
        self.running.push(Running(child?));
        wait_for(extension, || TcpStream::connect(("127.0.0.1", port)).ok());
        Ok(())
    }

    fn through_share(&self, method: &str, path: &str) -> reqwest::RequestBuilder {
        request(self.share, method, path)
    }

    /// Asks Upheap on this computer, as the owner.
    async fn own(&self, method: &str, path: &str, body: Value) -> Result<Value> {
        let answer = request(self.upheap, method, path)
            .bearer_auth(TOKEN)
            .json(&body)
            .send()
            .await?;
        let status = answer.status();
        let text = answer.text().await?;
        ensure!(status.is_success(), "{method} {path}: {status} {text}");
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    /// Lets a phone in that has Upheap's page, and gives its cookie.
    async fn add_phone(&self) -> Result<String> {
        let address = format!("https://{HOST}");
        let added = self.run(&[
            "share",
            "add",
            "phone",
            "--graph",
            "Tasks",
            "--page",
            "upheap",
            "--address",
            &address,
        ]);
        ensure!(added.code == Some(0), "{}", added.err);
        let (_, form) = added.out.trim().split_once('?').context("a link")?;
        let let_in = self
            .through_share("POST", "/let-in")
            .header("host", HOST)
            .body(form.to_owned())
            .send()
            .await?;
        let cookie = let_in.headers().get("set-cookie").context("a cookie")?.to_str()?;
        Ok(cookie.split(';').next().unwrap_or_default().to_owned())
    }

    /// What the phone asks of Upheap's page.
    fn on_phone(&self, cookie: &str, method: &str, path: &str) -> reqwest::RequestBuilder {
        self.through_share(method, path)
            .header("host", format!("{HOST}:{}", self.upheap))
            .header("cookie", cookie)
            .header("x-csrf-protection", "1")
    }

    async fn ask_to_join(&self) -> Result<Value> {
        let asked = self
            .through_share("POST", "/api/v1/workers/join")
            .header("x-csrf-protection", "1")
            .json(&json!({"name": "build-box", "version": "0.6.0"}))
            .send()
            .await?;
        ensure!(asked.status() == 201, "{}", asked.text().await?);
        Ok(asked.json().await?)
    }

    /// A worker that the phone let in, as its token.
    async fn join_by_phone(&self, cookie: &str) -> Result<String> {
        let asked = self.ask_to_join().await?;
        let code = asked["code"].as_str().context("a code")?;
        let waiting = self
            .on_phone(cookie, "GET", &format!("/api/v1/workers/waiting/{code}"))
            .send()
            .await?;
        ensure!(waiting.json::<Value>().await?["name"] == "build-box", "another worker");
        let let_in = self
            .on_phone(cookie, "POST", &format!("/api/v1/workers/waiting/{code}/let-in"))
            .send()
            .await?;
        ensure!(let_in.status() == 204, "{}", let_in.text().await?);
        let joined: Value = self
            .through_share("POST", "/api/v1/workers/join/wait")
            .header("x-csrf-protection", "1")
            .json(&json!({"secret": asked["secret"]}))
            .send()
            .await?
            .json()
            .await?;
        Ok(joined["token"].as_str().context("a token")?.to_owned())
    }

    async fn status_for(&self, token: &str, path: &str) -> Result<u16> {
        let answer = self.through_share("GET", path).bearer_auth(token).send().await?;
        Ok(answer.status().as_u16())
    }

    /// Runs `grove` as an agent on another computer does, with what the loop gives it.
    fn agent(&self, token: &str, args: &[&str]) -> Answer {
        let elsewhere = grove_testing::Home::default();
        // It has a configuration of its own, and stands in a graph: neither counts.
        elsewhere.graph("Mine");
        elsewhere.configure("[[graphs]]\nroot = \"~/Mine\"\n");
        let mut command = elsewhere.grove(args);
        command
            .current_dir(elsewhere.path("Mine"))
            .env("GROVE_SERVER", format!("http://127.0.0.1:{}", self.share))
            .env("GROVE_TOKEN", token);
        run_with(&mut command, "[]").into()
    }
}

fn request(port: u16, method: &str, path: &str) -> reqwest::RequestBuilder {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default();
    let method = method.parse().unwrap_or_default();
    client.request(method, format!("http://127.0.0.1:{port}{path}"))
}

/// Makes an item and sends it to the agent, whose heap is its own. Gives the item's path.
async fn send_a_chore(home: &Home) -> Result<String> {
    home.own("POST", "/api/v1/teams/ada/heaps", json!({"name": "Chores"}))
        .await?;
    let items = "/api/v1/teams/ada/heaps/chores/items";
    let chore = json!({"title": "Cook", "need": "expected", "description": "Soup."});
    let item = home.own("POST", items, chore).await?;
    let key = item["key"].as_str().context("a key")?;
    home.own("PUT", "/api/v1/teams/ada/heaps/chores/agent", Value::Null)
        .await?;
    home.own("POST", &format!("{items}/{key}/turn"), json!({"reach": "one"}))
        .await?;
    Ok(format!("{items}/{key}"))
}

/// Claims the chore as the worker, and gives its run's ID and token.
async fn claim(home: &Home, worker: &str) -> Result<(String, String)> {
    send_a_chore(home).await?;
    let claimed = home
        .through_share("POST", "/api/v1/work/runs")
        .bearer_auth(worker)
        .json(&json!({"heaps": ["ada/chores"]}))
        .send()
        .await?;
    ensure!(claimed.status().is_success(), "{}", claimed.text().await?);
    let claimed: Value = claimed.json().await?;
    let run = claimed["run"]["id"].as_str().context("a run")?.to_owned();
    let token = claimed["run_token"].as_str().context("a token")?.to_owned();
    Ok((run, token))
}

#[gtest]
#[tokio::test]
async fn a_worker_let_in_by_a_phone_works_through_share_until_the_phone_is_removed() -> Result<()> {
    let home = Home::new()?;
    let phone = home.add_phone().await?;

    let worker = home.join_by_phone(&phone).await?;

    expect_that!(home.status_for(&worker, "/api/v1/worker").await?, eq(200));
    // Only the API is there, and only with a token of a worker or a run.
    for (token, path) in [
        (worker.as_str(), "/"),
        (&worker, "/v1/about"),
        (TOKEN, "/api/v1/me"),
        ("upw_no", "/api/v1/me"),
        ("upr_no", "/v1/about"),
    ] {
        expect_that!(home.status_for(token, path).await?, eq(401), "{path}");
    }
    let removed = home.run(&["share", "remove", "phone"]);
    expect_that!(removed.code, some(eq(0)));
    expect_that!(home.status_for(&worker, "/api/v1/worker").await?, eq(401));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_let_in_at_home_stays_when_a_device_is_removed() -> Result<()> {
    let home = Home::new()?;
    home.add_phone().await?;
    let asked = home.ask_to_join().await?;
    let code = asked["code"].as_str().context("a code")?;
    let made = home.own("POST", "/api/v1/local/sign-in-codes", Value::Null).await?;
    let sign_in = format!("/local/sign-in?code={}", made["code"].as_str().context("a code")?);
    let signed_in = request(home.upheap, "GET", &sign_in).send().await?;
    let cookie = signed_in.headers()["set-cookie"].to_str()?.to_owned();
    let let_in = request(home.upheap, "POST", &format!("/api/v1/workers/waiting/{code}/let-in"))
        .header("cookie", cookie.split(';').next().unwrap_or_default())
        .header("x-csrf-protection", "1")
        .send()
        .await?;
    expect_that!(let_in.status().as_u16(), eq(204));
    let joined: Value = home
        .through_share("POST", "/api/v1/workers/join/wait")
        .header("x-csrf-protection", "1")
        .json(&json!({"secret": asked["secret"]}))
        .send()
        .await?
        .json()
        .await?;
    let worker = joined["token"].as_str().context("a token")?;

    expect_that!(home.run(&["share", "remove", "phone"]).code, some(eq(0)));

    expect_that!(home.status_for(worker, "/api/v1/worker").await?, eq(200));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_agent_reads_the_graphs_open_to_workers_until_its_run_ends() -> Result<()> {
    let home = Home::new()?;
    let phone = home.add_phone().await?;
    let worker = home.join_by_phone(&phone).await?;
    let (run, agent) = claim(&home, &worker).await?;

    let listed = home.agent(&agent, &["graphs"]);
    let read = home.agent(&agent, &["--graph", "Recipes", "get", "Soup"]);
    let found = home.agent(&agent, &["--graph", "home:Recipes", "search", "onions"]);

    let listed = listed.json();
    expect_that!(listed.as_array().map(Vec::len), some(eq(1)), "{listed}");
    expect_that!(listed[0]["name"].as_str(), some(eq("Recipes")));
    expect_that!(read.out, contains_substring("Two onions."), "{}", read.err);
    // It is the only file the agent learns of, and not where it is.
    expect_that!(read.json().get("file"), none());
    expect_that!(found.out, contains_substring("Soup"), "{}", found.err);
    let expect_refused = |args: &[&str], code: i32, why: &str| {
        let refused = home.agent(&agent, args);
        expect_that!(
            refused.refusal(),
            eq(&(Some(code), why.to_owned())),
            "{args:?}: {}",
            refused.err
        );
    };
    // One that isn't open is as one that isn't there.
    expect_refused(&["--graph", "Life", "tree"], 4, "not_found");
    expect_refused(&["--graph", "None", "tree"], 4, "not_found");
    expect_refused(&["tree"], 4, "not_found");
    expect_refused(&["--graph", "Recipes", "apply"], 3, "not_allowed");
    expect_refused(&["--graph", "Recipes", "capture", "--text", "x"], 3, "not_allowed");
    expect_refused(&["--graph", "Recipes", "extensions"], 3, "unsupported");
    expect_that!(home.status_for(&agent, "/v1/extensions").await?, eq(403));
    expect_that!(home.status_for(&worker, "/v1/about").await?, eq(401));

    let finished = home
        .through_share("POST", &format!("/api/v1/work/runs/{run}/finish"))
        .bearer_auth(&worker)
        .json(&json!({"failure": "Stopped."}))
        .send()
        .await?;
    ensure!(finished.status().is_success(), "{}", finished.text().await?);
    expect_refused(&["graphs"], 3, "not_allowed");
    Ok(())
}

/// The stand-in for the agent's tool: it reads the graph that is open, comments on the item and leaves what it was given.
const CLAUDE: &str = r#"case "$1 $2" in
"--version "*) echo "99.0.0 (Claude Code)"; exit;;
"auth status") exit 0;;
esac
cat > "$HOME/brief"
env > "$HOME/env"
grove --graph Recipes get Soup > "$HOME/soup"
upheap comment add "$(sed -n 's/^\([a-z0-9]*\)  Cook$/\1/p' "$HOME/brief")" "Two onions will do." > "$HOME/comment" 2>&1
upheap work hand-back --reason "Looked" > "$HOME/hand-back" 2>&1
echo '{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.1,"result":"Done."}'"#;

#[gtest]
#[tokio::test]
async fn the_loop_on_another_computer_is_let_in_with_its_code_and_its_agent_does_the_rest() -> Result<()> {
    let home = Home::new()?;
    let phone = home.add_phone().await?;
    let item = send_a_chore(&home).await?;
    let elsewhere = grove_testing::Home::default();
    elsewhere.program("bin/claude", CLAUDE);
    elsewhere.program("bin/gh", "echo 'Logged in to github.com account ada (keyring)'");
    let said = elsewhere.path("said");
    let out = File::create(&said)?;
    let path = format!("{}:{}", elsewhere.path("bin").display(), std::env::var("PATH")?);

    let child = std::process::Command::new(grove_testing::program("upheap"))
        .args(["work", "run", "--tool", "claude", "--once", "--name", "build-box"])
        .args(["--server", &format!("http://127.0.0.1:{}", home.share)])
        .env("HOME", elsewhere.folder())
        .env("PATH", path)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("UPHEAP_TOKEN")
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out)
        .spawn()?;
    let mut running = Running(child);
    let code = wait_for("a code", || {
        let said = elsewhere.read("said");
        let (_, after) = said.split_once("/let-in-worker#")?;
        Some(after.lines().next()?.trim().to_owned())
    });
    let let_in = home
        .on_phone(&phone, "POST", &format!("/api/v1/workers/waiting/{code}/let-in"))
        .send()
        .await?;
    ensure!(let_in.status() == 204, "{}", let_in.text().await?);
    let ended = wait_for("the loop to end", || running.0.try_wait().ok().flatten());

    let said = elsewhere.read("said");
    expect_that!(ended.success(), eq(true), "{said}");
    expect_that!(said, contains_substring("GitHub: signed in as ada"));
    expect_that!(said, contains_substring("build-box is let in."));
    let (brief, env) = (elsewhere.read("brief"), elsewhere.read("env"));
    expect_that!(brief, contains_substring("The graphs: \"Recipes\""));
    expect_that!(brief, not(contains_substring("Life")));
    expect_that!(env, contains_substring("UPHEAP_TOKEN=upr_"));
    expect_that!(env, not(contains_substring("upw_")));
    expect_that!(elsewhere.read("soup"), contains_substring("Two onions."), "{said}");
    let comments = home.own("GET", &item, Value::Null).await?["comments"].to_string();
    expect_that!(
        comments,
        contains_substring("Two onions will do."),
        "{}",
        elsewhere.read("comment")
    );
    // It signed itself out as it stopped.
    let agents = home.own("GET", "/api/v1/me/agents", Value::Null).await?.to_string();
    expect_that!(agents, contains_substring("build-box"));
    expect_that!(agents, not(contains_substring("since_label")));
    // Nothing that was printed or kept there holds the worker's token.
    expect_that!(said, not(contains_substring("upw_")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_link_a_worker_shows_leads_to_upheap_and_lets_nobody_in() -> Result<()> {
    let home = Home::new()?;
    let phone = home.add_phone().await?;
    let open = |cookie: &str| {
        home.through_share("GET", "/let-in-worker")
            .header("host", HOST)
            .header("cookie", cookie)
            .send()
    };

    let let_in = open(&phone).await?;
    let stranger = open("a=b").await?;

    expect_that!(let_in.status().as_u16(), eq(303));
    // The browser keeps what is after the `#`.
    expect_that!(
        let_in.headers()["location"].to_str()?,
        eq(&format!("https://{HOST}:{}/let-in-worker", home.upheap))
    );
    let page = home.on_phone(&phone, "GET", "/let-in-worker").send().await?;
    // Not 200: a build without the web app has no page to give.
    expect_that!(page.status().as_u16(), any![eq(200), eq(404)]);
    expect_that!(stranger.status().as_u16(), eq(200));
    let policy = stranger.headers()["content-security-policy"].to_str()?.to_owned();
    expect_that!(policy, contains_substring("script-src 'nonce-"));
    let page = stranger.text().await?;
    expect_that!(
        page,
        contains_substring(format!("href=\"http://127.0.0.1:{}/let-in-worker\"", home.upheap))
    );
    expect_that!(page, not(contains_substring("build-box")));
    Ok(())
}
