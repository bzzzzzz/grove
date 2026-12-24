//! `grove share`: where the graphs are. Its server lets in the devices the person added, each to what it was given.

mod capture;
mod devices;
mod notices;
mod pages;
mod serve;

use crate::grove::Grove;
use crate::name::is_name;
#[cfg(test)]
pub(crate) use capture::take as take_capture;
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::path::PathBuf;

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
    },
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
    Devices(std::io::Error),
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
            Command::Add { name, graphs, pages } => add(&grove, name, &graphs, pages).await,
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

async fn add(grove: &Grove, name: String, wanted: &[String], pages: Vec<String>) -> Result<(), Failure> {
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
    if !pages.is_empty() {
        let rows = extensions(grove, false).await.map_err(Failure::Said)?;
        let is_one = |page: &String| rows.iter().any(|row| row["name"] == page.as_str() && is_shareable(row));
        if let Some(page) = pages.iter().find(|page| !is_one(page)) {
            return Err(Failure::Said(format!(
                "{page} has no page here that keeps to the graphs a device was given, so it can't be shared"
            )));
        }
    }
    let mut devices = devices::read(&home()).map_err(Failure::Devices)?;
    if devices.iter().any(|device| device.name == name) {
        return Err(Failure::Said(format!(
            "there is a device {name} already. To give it something else, run grove share remove {name} first"
        )));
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
    let (device, token) = devices::make(name, roots, pages);
    let name = device.name.clone();
    devices.push(device);
    devices::write(&home(), &devices).map_err(Failure::Devices)?;
    println!("{token}");
    eprintln!(
        "This is the token of {name}. It isn't shown again.\n\
         On {name}, run grove remote add <a name for this computer> <its https:// address> and give it the token.\n\
         Sharing runs once grove extensions enable share was run here."
    );
    Ok(())
}

async fn list(grove: &Grove) -> Result<(), Failure> {
    let devices = devices::read(&home()).map_err(Failure::Devices)?;
    let listed = graphs(grove).await.map_err(Failure::Said)?;
    let rows: Vec<_> = devices
        .iter()
        .map(|device| {
            let graphs: Vec<_> = given(&listed, device).map(|graph| &graph.name).collect();
            serde_json::json!({"name": device.name, "graphs": graphs, "pages": device.pages})
        })
        .collect();
    println!("{:#}", serde_json::Value::from(rows));
    Ok(())
}

fn remove(name: &str) -> Result<(), Failure> {
    let mut devices = devices::read(&home()).map_err(Failure::Devices)?;
    let before = devices.len();
    devices.retain(|device| device.name != name);
    if devices.len() == before {
        return Err(Failure::Said(format!("there is no device {name}")));
    }
    devices::write(&home(), &devices).map_err(Failure::Devices)?;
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
