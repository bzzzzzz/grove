//! `grove upheap setup`: the graph, the owner's token, the configuration, and the command line pointed at the server.

use crate::{Failure, config, secret};
use rand::RngCore;
use std::path::Path;
use std::process::Command;

pub async fn setup(graph: &str, folder: Option<String>, port: Option<u16>) -> Result<(), Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    let path = config::path(&home);
    let text = config::read(&path)?;
    let root = config::expand(graph, &home, &path)?;
    let port = port
        .or(config::named_port(&text, &path)?)
        .unwrap_or(config::DEFAULT_PORT);
    let folder = match folder {
        Some(folder) => Some(folder),
        None => config::named_folder(&text, &path)?,
    };
    if let Some(folder) = &folder {
        config::check_folder(folder)?;
    }
    // Before anything is kept, so a folder that can't be used leaves nothing behind.
    config::with_served(&text, &path, graph, folder.as_deref(), Some(port))?;

    let grove = secret::grove()?;
    make_graph(&root, &grove)?;
    if let Some(folder) = &folder {
        check_free(&root, folder, &grove)?;
    }
    // Before the configuration, which the service follows: it starts the server once it finds both.
    if secret::kept(&grove)?.is_some() {
        println!("The token in the Keychain is kept.");
    } else {
        secret::store(&grove, &new_token())?;
        println!("The token is kept in the Keychain.");
    }
    // As it is now: the Keychain may have waited for the person.
    let configured = config::with_served(&config::read(&path)?, &path, graph, folder.as_deref(), Some(port))?;
    config::write(&path, &configured)?;
    println!("The graph is {}, and the configuration says so.", root.display());
    if let Some(folder) = &folder {
        println!("The tasks are in its folder {folder}.");
    }

    let server = format!("http://127.0.0.1:{port}");
    let dir = cli::Environment::read()
        .config_dir
        .ok_or(cli::ConfigError::NoConfigDir)?;
    cli::update_config(&dir, move |file| file.server = Some(server)).await?;
    println!("The upheap command line talks to http://127.0.0.1:{port}.");

    println!(
        "\nThe service, if it is on, starts the server now; otherwise run grove serve on. Then: grove upheap open."
    );
    Ok(())
}

/// Refuses a name that something in the graph has, unless it is the folder of the tasks already.
fn check_free(root: &Path, folder: &str, grove: &Path) -> Result<(), Failure> {
    let output = Command::new(grove)
        .arg("--graph")
        .arg(root)
        .args(["get", folder])
        .output()
        .map_err(|source| Failure::Program {
            program: grove.display().to_string(),
            source,
        })?;
    let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    // Nothing has the name, or what has it is found by an alias and is elsewhere.
    let is_there = output.status.success() && record["path"].as_str().is_some_and(|path| !path.contains('/'));
    if !is_there || record["type"] == "upheap_heap" {
        return Ok(());
    }
    Err(Failure::Said(format!(
        "{} already has {folder:?}, which isn't Upheap's. Name another folder for the tasks with --folder.",
        root.display()
    )))
}

/// Makes `root` a graph with `grove init`, if it isn't one. Refuses a folder that holds anything but isn't a graph.
fn make_graph(root: &Path, grove: &Path) -> Result<(), Failure> {
    if root.join("graph.toml").is_file() {
        return Ok(());
    }
    let io = |source| Failure::Io {
        path: root.to_path_buf(),
        source,
    };
    match std::fs::read_dir(root) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(Failure::Said(format!(
                    "{} holds files and isn't a graph. Name another folder, or an empty one.",
                    root.display()
                )));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(root).map_err(io)?,
        Err(source) => return Err(io(source)),
    }
    let output = Command::new(grove)
        .arg("init")
        .arg(root)
        .output()
        .map_err(|source| Failure::Program {
            program: grove.display().to_string(),
            source,
        })?;
    if output.status.success() {
        return Ok(());
    }
    Err(Failure::Said(format!(
        "grove init failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

/// 32 random bytes in hexadecimal, with what makes the server take it for a personal token.
fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}{hex}", domain::personal_token::PERSONAL_TOKEN_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_graph_that_is_there_is_left_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("graph.toml"), "format = \"0.1\"\n").expect("a graph");
        std::fs::write(folder.path().join("a note.md"), "text").expect("a file");

        expect_that!(make_graph(folder.path(), Path::new("/no/grove")), ok(anything()));
    }

    #[gtest]
    fn a_folder_with_files_that_is_not_a_graph_is_refused() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("a note.md"), "text").expect("a file");

        let refused = make_graph(folder.path(), Path::new("/no/grove"))
            .expect_err("refused")
            .to_string();

        expect_that!(refused, contains_substring("holds files and isn't a graph"));
    }

    #[gtest]
    fn a_token_is_a_personal_token_of_64_hexadecimal_digits() {
        let token = new_token();

        expect_that!(token, starts_with("uph_"));
        expect_that!(token.len(), eq(4 + 64));
        expect_that!(token[4..].chars().all(|c| c.is_ascii_hexdigit()), eq(true));
    }
}
