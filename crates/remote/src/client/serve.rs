//! `grove remote serve`: for each server, its pages, how its extensions stand, and its notices.
//!
//! The log holds what can't be reached and when it can again: never a name of a graph or a record, nor what a notice
//! says.

use super::config::Servers;
use super::server::Server;
use super::state::{self, Found};
use super::{Failure, pages};
use crate::api::Notice;
use crate::grove::Grove;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Notify};

/// How often each server is asked how its extensions stand.
const LOOKS_EVERY: Duration = Duration::from_secs(60);
/// How long after a failure it is asked again: longer each time.
const FIRST_WAIT: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// What is kept in files of all servers together, so one at a time changes them.
struct Shared {
    home: PathBuf,
    ports: Mutex<BTreeMap<String, u16>>,
    found: Mutex<BTreeMap<String, Found>>,
    last: Mutex<BTreeMap<String, String>>,
}

fn log_unwritten(done: std::io::Result<()>) {
    if let Err(error) = done {
        println!("what was found can't be kept: {}", error.kind());
    }
}

pub async fn serve(home: &Path, grove: &Grove) -> Result<(), Failure> {
    let servers = Servers::read(home)?;
    if servers.names().next().is_none() {
        return Err(Failure::Said(
            "there is no other computer. Run grove remote add".to_owned(),
        ));
    }
    let shared = Arc::new(Shared {
        home: home.to_path_buf(),
        ports: Mutex::new(state::read_ports(home)),
        found: Mutex::new(state::read_extensions(home)),
        last: Mutex::new(state::read_notices(home)),
    });
    let mut tasks = tokio::task::JoinSet::new();
    for name in servers.names() {
        // One whose token can't be read stops nothing of the others.
        match super::open(home, grove, name).await {
            Ok(server) => {
                let server = Arc::new(server);
                tasks.spawn(keep_pages(Arc::clone(&shared), Arc::clone(&server), grove.clone()));
                tasks.spawn(bring_notices(Arc::clone(&shared), server, grove.clone()));
            }
            Err(why) => println!("{why}"),
        }
    }
    if tasks.is_empty() {
        return Err(Failure::Said("no other computer can be asked".to_owned()));
    }
    println!("bringing the pages and notices of other computers");
    tokio::select! {
        () = grove_local::server::stopped() => Ok(()),
        // None of them ends by itself.
        _ = tasks.join_next() => Err(Failure::Said("something went wrong".to_owned())),
    }
}

/// Says in the log when a server can't be reached, once, and when it can again.
#[derive(Default)]
struct Reach {
    is_lost: bool,
}

impl Reach {
    fn found(&mut self, name: &str) {
        if std::mem::take(&mut self.is_lost) {
            println!("{name} can be reached again");
        }
    }

    fn lost(&mut self, name: &str, why: &Failure) {
        if !std::mem::replace(&mut self.is_lost, true) {
            // Of what was refused, only the code: the message may name a graph.
            match why {
                Failure::Refused { code, .. } => println!("{name} refused: {code}"),
                other => println!("{other}"),
            }
        }
    }
}

/// Has every page the server gives at hand, and keeps how its extensions stand.
async fn keep_pages(shared: Arc<Shared>, server: Arc<Server>, grove: Grove) {
    let mut open = BTreeSet::new();
    let look = Arc::new(Notify::new());
    let mut reach = Reach::default();
    loop {
        let asked = async {
            let about = server.about().await?;
            Ok::<_, Failure>((about.pages, server.extensions(false).await?))
        };
        let problem = match asked.await {
            Ok((names, rows)) => {
                reach.found(&server.name);
                for extension in names.into_iter().filter(|name| grove_elsewhere::name::is_name(name)) {
                    if !open.contains(&extension) && open_page(&shared, &server, &extension, &look).await {
                        open.insert(extension);
                    }
                }
                keep(&shared, &server.name, |found| *found = Found { rows, problem: None }).await;
                None
            }
            Err(why) => {
                reach.lost(&server.name, &why);
                // The person may have added it again since, which changes the token and maybe nothing else.
                if matches!(&why, Failure::Refused { code, .. } if code == "not_allowed")
                    && let Ok(token) = super::read_token(&grove, &server.name).await
                {
                    server.use_token(&token);
                }
                Some(why.to_string())
            }
        };
        if problem.is_some() {
            keep(&shared, &server.name, |found| found.problem = problem).await;
        }
        let wait = if reach.is_lost { FIRST_WAIT * 2 } else { LOOKS_EVERY };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = async {
                look.notified().await;
                // A page asks for many things at once.
                tokio::time::sleep(Duration::from_secs(1)).await;
            } => {}
        }
    }
}

async fn keep(shared: &Shared, server: &str, change: impl FnOnce(&mut Found)) {
    let mut all = shared.found.lock().await;
    let found = all.entry(server.to_owned()).or_default();
    let before = found.clone();
    change(found);
    if *found != before {
        log_unwritten(state::write_extensions(&shared.home, &all));
    }
}

async fn open_page(shared: &Shared, server: &Arc<Server>, extension: &str, look: &Arc<Notify>) -> bool {
    let name = format!("{extension}@{}", server.name);
    let mut ports = shared.ports.lock().await;
    let (listener, port) = match pages::listen(&name, ports.get(&name).copied()).await {
        Ok(found) => found,
        Err(error) => {
            println!("no port for {name}: {}", error.kind());
            return false;
        }
    };
    if ports.insert(name, port) != Some(port) {
        log_unwritten(state::write_ports(&shared.home, &ports));
    }
    tokio::spawn(pages::serve(
        listener,
        port,
        Arc::clone(server),
        extension.to_owned(),
        Arc::clone(look),
    ));
    true
}

/// Hands each notice of the server to `grove notify`. The first time, only what comes from then on.
async fn bring_notices(shared: Arc<Shared>, server: Arc<Server>, grove: Grove) {
    let mut wait = FIRST_WAIT;
    loop {
        let after = shared.last.lock().await.get(&server.name).cloned();
        let Ok(found) = server.notices(after.as_deref()).await else {
            // `keep_pages` says so.
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(LONGEST_WAIT);
            continue;
        };
        wait = FIRST_WAIT;
        for notice in &found.notices {
            tell(&grove, &server.name, notice).await;
        }
        if after.as_deref() != Some(found.last.as_str()) {
            let mut last = shared.last.lock().await;
            last.insert(server.name.clone(), found.last);
            log_unwritten(state::write_notices(&shared.home, &last));
        }
    }
}

async fn tell(grove: &Grove, server: &str, notice: &Notice) {
    let notice = json!({
        "from": format!("{}@{server}", notice.extension),
        "title": notice.title,
        "body": notice.body,
        "open": notice.open,
        "key": notice.key,
    });
    if grove.print(&["notify"], Some(&notice.to_string())).await.is_err() {
        println!("a notice of {server} can't be shown");
    }
}
