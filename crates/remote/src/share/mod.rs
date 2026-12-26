//! `grove share`: where the graphs are. Its server lets in the devices the person added, each to what it was given.

mod browser;
mod capture;
mod devices;
mod notices;
mod pages;
mod serve;

use crate::grove::Grove;
#[cfg(test)]
pub(crate) use capture::take as take_capture;
use clap::{Parser, Subcommand};
use grove_elsewhere::SHARE;
use grove_elsewhere::name::is_name;
use serde::Deserialize;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Where it listens when `[share]` names no port.
const PORT: u16 = 4873;

/// How long to wait for a server that is on and doesn't answer yet, as right after it was turned on.
const STARTS_WITHIN: Duration = Duration::from_secs(5);

#[derive(Debug, Parser)]
#[command(name = "grove-share", bin_name = "grove share", version)]
/// Lets other devices of yours use graphs of this computer, through grove remote there.
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the devices on 127.0.0.1, at the port `[share]` names (4873 by default). Runs until stopped. Something in
    /// front of it has to give it an address and HTTPS, such as tailscale serve.
    Serve,
    /// Let a device in, and print its token, once.
    Add {
        /// What you call the device: letters, digits, - and _.
        name: String,
        /// A graph it may read and write, by the name grove graphs gives it. Repeat for each.
        #[arg(long = "graph", value_name = "NAME")]
        graphs: Vec<String>,
        /// An extension whose page it may open: browse, classify, or upheap with the graph its tasks are in. The page
        /// shows only the device's graphs. Repeat for each.
        #[arg(long = "page", value_name = "EXTENSION")]
        pages: Vec<String>,
        /// Let in the browser of a phone or a tablet, where grove remote can't run: print a link and its QR code in place
        /// of a token. The https:// address that this computer has for your devices, such as the one tailscale serve
        /// prints.
        #[arg(long, value_name = "URL")]
        address: Option<String>,
    },
    /// Print a new link for a device that was added with --address: when the first was too old, or the browser has been
    /// signed out. The browser that had been let in is out once the new link is used.
    Link { name: String },
    /// Print the devices, and what each may use.
    List,
    /// Let a device in no more. Its token stops working at once.
    Remove { name: String },
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    #[error("the devices can't be read or written: {0}")]
    Devices(#[from] std::io::Error),
}

/// A graph of this computer that `share` may use, as `grove graphs` prints it.
#[derive(Clone, Deserialize)]
struct Graph {
    name: String,
    root: PathBuf,
    usable: bool,
}

impl Graph {
    /// Whether this is the graph in that folder, however its path is written.
    fn is_at(&self, folder: &std::path::Path) -> bool {
        let real = self.root.canonicalize();
        real.is_ok_and(|real| folder.canonicalize().is_ok_and(|folder| folder == real))
    }
}

async fn graphs(grove: &Grove) -> Result<Vec<Graph>, String> {
    let printed = grove.print(&["graphs"], None).await?;
    serde_json::from_str(&printed).map_err(|_| "grove graphs printed what can't be read".to_owned())
}

/// The extensions whose pages keep to a device's graphs, as `grove extensions` tells of them.
fn is_shareable(row: &serde_json::Value) -> bool {
    row["description"]["page"] == true && row["description"]["shareable"] == true
}

async fn extensions(grove: &Grove, with_status: bool) -> Result<crate::api::Rows, String> {
    let args = if with_status {
        &["extensions", "--status"][..]
    } else {
        &["extensions"]
    };
    let printed = grove.print(args, None).await?;
    serde_json::from_str(&printed).map_err(|_| "grove extensions printed what can't be read".to_owned())
}

fn describe() -> serde_json::Value {
    serde_json::json!({
        "api": 1,
        "title": "Sharing",
        "about": "Lets your other devices use the graphs of this computer",
        "scope": "person",
        "serves": true,
    })
}

/// Runs the command line and returns its exit code.
pub async fn run() -> u8 {
    if std::env::args().nth(1).is_some_and(|first| first == "--describe") {
        println!("{:#}", describe());
        return 0;
    }
    let command = Cli::parse().command;
    let done = match Grove::given() {
        None => Err(Failure::Said(
            "run this as grove share: GROVE_BIN is not set".to_owned(),
        )),
        Some(grove) => match command {
            Command::Serve => serve::serve(grove).await,
            Command::Add {
                name,
                graphs,
                pages,
                address,
            } => add(&grove, name, &graphs, pages, address).await,
            Command::Link { name } => link(&grove, &name).await,
            Command::List => list(&grove).await,
            Command::Remove { name } => remove(&name),
        },
    };
    match done {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("grove share: {failure}");
            1
        }
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

async fn add(
    grove: &Grove,
    name: String,
    wanted: &[String],
    pages: Vec<String>,
    address: Option<String>,
) -> Result<(), Failure> {
    if !is_name(&name) {
        return Err(Failure::Said(format!(
            "{name:?} isn't a name: letters, digits, - and _"
        )));
    }
    if wanted.is_empty() && pages.is_empty() {
        return Err(Failure::Said(
            "name what it may use, with --graph and --page: nothing is given by itself".to_owned(),
        ));
    }
    if let Some(page) = pages.iter().find(|page| !is_name(page)) {
        return Err(Failure::Said(format!("{page:?} isn't the name of an extension")));
    }
    let address = address.as_deref().map(browser::check_address).transpose()?;
    if address.is_some() && (pages.is_empty() || wanted.is_empty()) {
        return Err(Failure::Said(
            "a browser opens pages, which show the graphs it was given: name both, with --page and --graph".to_owned(),
        ));
    }
    if !pages.is_empty() {
        let rows = extensions(grove, false).await.map_err(Failure::Said)?;
        let is_one = |page: &String| rows.iter().any(|row| row["name"] == page.as_str() && is_shareable(row));
        if let Some(page) = pages.iter().find(|page| !is_one(page)) {
            return Err(Failure::Said(format!(
                "{page} has no page here that keeps to the graphs a device was given, so it can't be shared"
            )));
        }
    }
    let listed = graphs(grove).await.map_err(Failure::Said)?;
    let mut roots = Vec::new();
    for graph in wanted {
        let found = listed.iter().find(|one| one.name == *graph).ok_or_else(|| {
            Failure::Said(format!(
                "there is no graph {graph} here to share. If grove graphs lists it, its allow in \
                 ~/.config/typed-graph/config.toml doesn't have \"share\""
            ))
        })?;
        roots.push(
            found
                .root
                .canonicalize()
                .map_err(|e| Failure::Said(format!("the folder of {graph} can't be read: {}", e.kind())))?,
        );
    }
    if address.is_some() {
        // Before the device is written: refused here, the same command can be run again.
        check_running(grove).await?;
    }
    let (device, token) = match address {
        Some(address) => (devices::make_browser(name, roots, pages, address), None),
        None => {
            let (device, token) = devices::make(name, roots, pages);
            (device, Some(token))
        }
    };
    let name = device.name.clone();
    devices::update(&home(), |devices| {
        if devices.iter().any(|device| device.name == name) {
            return Err(Failure::Said(format!(
                "there is a device {name} already. To give it something else, run grove share remove {name} first"
            )));
        }
        devices.push(device);
        Ok(())
    })?;
    let Some(token) = token else {
        return link(grove, &name).await;
    };
    println!("{token}");
    eprintln!(
        "This is the token of {name}. It isn't shown again.\n\
         On {name}, run grove remote add <a name for this computer> <its https:// address> and give it the token."
    );
    if let Err(failure) = check_running(grove).await {
        eprintln!("It can't be reached yet: {failure}");
    }
    Ok(())
}

/// Refuses when nothing would answer the devices, and says how to change that.
async fn check_running(grove: &Grove) -> Result<(), Failure> {
    let port = port()?;
    if answers(port).await {
        return Ok(());
    }
    let rows = extensions(grove, false).await.map_err(Failure::Said)?;
    if !rows.iter().any(|row| row["name"] == SHARE && row["on"] == true) {
        return Err(Failure::Said(
            "sharing is off on this computer. Turn it on with grove extensions enable share".to_owned(),
        ));
    }
    let since = Instant::now();
    while since.elapsed() < STARTS_WITHIN {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if answers(port).await {
            return Ok(());
        }
    }
    Err(Failure::Said(format!(
        "sharing is on, but doesn't answer on port {port}. Start the service with grove serve on, or see what \
         grove extensions says of share"
    )))
}

/// Whether `grove share serve` is what answers on the port.
async fn answers(port: u16) -> bool {
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build();
    let Ok(http) = http else { return false };
    let asked = http.get(format!("http://127.0.0.1:{port}{}", crate::api::ABOUT)).send();
    asked
        .await
        .is_ok_and(|answer| answer.headers().contains_key(crate::api::ANSWERS))
}

fn port() -> Result<u16, Failure> {
    grove_local::config::port(&home(), SHARE, PORT).map_err(|e| Failure::Said(e.to_string()))
}

/// Prints a new link for a browser, and what has to be in front of this computer for its pages.
async fn link(grove: &Grove, name: &str) -> Result<(), Failure> {
    check_running(grove).await?;
    let (address, pages, code) = devices::update(&home(), |devices| {
        let device = devices.iter_mut().find(|device| device.name == name);
        let device = device.ok_or_else(|| Failure::Said(format!("there is no device {name}")))?;
        let code = device.make_code(SystemTime::now());
        let (Some(browser), Some(code)) = (&device.browser, code) else {
            return Err(Failure::Said(format!(
                "{name} has a token and no link. To let in its browser, add it under another name with --address"
            )));
        };
        Ok::<_, Failure>((browser.address.clone(), device.pages.clone(), code))
    })?;
    let link = browser::link(&address, &code);
    println!("{link}");
    if std::io::stderr().is_terminal() {
        eprintln!("\n{}", browser::qr_code(&link));
    }
    eprintln!(
        "Open this on {name}, such as with its camera. The link works once, within {} minutes, and lets in whoever opens \
         it: don't send it to anybody.\n",
        devices::LINK_GOOD_FOR.as_secs() / 60
    );
    let own = port()?;
    let mut fronts = vec![browser::port_of(&address)];
    for page in &pages {
        let printed = grove.print(&[page, "url"], None).await;
        match printed.ok().and_then(|printed| pages::read_link(&printed)) {
            Some((port, _)) => fronts.push(port),
            None => eprintln!("{page} isn't running, so its port isn't known: look with grove extensions.\n"),
        }
    }
    eprintln!(
        "Each page is on its own port of that address, and all of them lead to port {own} here. With Tailscale, once:\n"
    );
    for port in fronts {
        eprintln!("  tailscale serve --bg --https={port} {own}");
    }
    Ok(())
}

async fn list(grove: &Grove) -> Result<(), Failure> {
    let devices = devices::read(&home()).map_err(Failure::Devices)?;
    let listed = graphs(grove).await.map_err(Failure::Said)?;
    let rows: Vec<_> = devices
        .iter()
        .map(|device| {
            let graphs: Vec<_> = given(&listed, device).map(|graph| &graph.name).collect();
            let mut row = serde_json::json!({"name": device.name, "graphs": graphs, "pages": device.pages});
            if let Some(browser) = &device.browser {
                row["address"] = browser.address.as_str().into();
                row["signed_in"] = device.is_signed_in(SystemTime::now()).into();
            }
            row
        })
        .collect();
    println!("{:#}", serde_json::Value::from(rows));
    Ok(())
}

fn remove(name: &str) -> Result<(), Failure> {
    devices::update(&home(), |devices| {
        let before = devices.len();
        devices.retain(|device| device.name != name);
        if devices.len() == before {
            return Err(Failure::Said(format!("there is no device {name}")));
        }
        Ok(())
    })?;
    println!("{name} is let in no more.");
    Ok(())
}

/// The graphs the device was given that are still there to share.
fn given<'a>(listed: &'a [Graph], device: &'a devices::Device) -> impl Iterator<Item = &'a Graph> {
    listed.iter().filter(|graph| {
        let real = graph.root.canonicalize();
        graph.usable && real.is_ok_and(|real| device.graphs.contains(&real))
    })
}
