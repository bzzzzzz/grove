//! `[remote.servers]` in the person's configuration, and the entries of the graphs there.

use super::Failure;
use super::server::check_address;
use grove_elsewhere::name::is_name;
use grove_local::config::path;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value, value};

/// The address of each server, by its name.
pub struct Servers(BTreeMap<String, String>);

fn fault(home: &Path, why: impl std::fmt::Display) -> Failure {
    Failure::Said(format!("{}: {why}", path(home).display()))
}

fn read_text(home: &Path) -> Result<String, Failure> {
    let path = path(home);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        // Of a link that leads nowhere, only the file is missing.
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(String::new()),
        Err(e) => Err(fault(home, e)),
    }
}

impl Servers {
    pub fn read(home: &Path) -> Result<Servers, Failure> {
        let file: toml::Table = read_text(home)?.parse().map_err(|e| fault(home, e))?;
        let Some(servers) = file.get("remote").and_then(|remote| remote.get("servers")) else {
            return Ok(Servers(BTreeMap::new()));
        };
        let table = servers
            .as_table()
            .ok_or_else(|| fault(home, "remote.servers isn't a table"))?;
        let mut servers = BTreeMap::new();
        for (name, address) in table {
            let address = address.as_str().filter(|_| is_name(name));
            let address = address.ok_or_else(|| {
                fault(
                    home,
                    format!("{name:?} in [remote.servers] isn't a name and an address"),
                )
            })?;
            servers.insert(name.clone(), check_address(address)?);
        }
        Ok(Servers(servers))
    }

    pub fn address(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

/// Changes the file, with its comments and order kept. It is replaced in one step, so nobody reads half of it.
pub fn change(home: &Path, edit: impl FnOnce(&mut DocumentMut) -> Result<(), &'static str>) -> Result<(), Failure> {
    let text = read_text(home)?;
    let mut document: DocumentMut = text.parse().map_err(|e| fault(home, e))?;
    edit(&mut document).map_err(|why| fault(home, why))?;
    let path = path(home);
    let write = || -> io::Result<()> {
        // A configuration kept elsewhere and linked here stays a link.
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        let folder = real.parent().unwrap_or(home);
        std::fs::create_dir_all(folder)?;
        let mut new = tempfile::NamedTempFile::new_in(folder)?;
        new.write_all(document.to_string().as_bytes())?;
        if let Ok(old) = std::fs::metadata(&real) {
            new.as_file().set_permissions(old.permissions())?;
        }
        new.persist(&real).map_err(|e| e.error)?;
        Ok(())
    };
    write().map_err(|e| fault(home, e))
}

/// Adds the server, or gives it the new address, and the entries of its graphs that have none.
pub fn add(document: &mut DocumentMut, server: &str, address: &str, graphs: &[String]) -> Result<(), &'static str> {
    let mut hidden = Table::new();
    hidden.set_implicit(true);
    let remote = document.entry("remote").or_insert(Item::Table(hidden));
    let remote = remote.as_table_like_mut().ok_or("remote isn't a table")?;
    // Who adds one means to use it.
    remote.remove("enabled");
    let servers = remote.entry("servers").or_insert(Item::Table(Table::new()));
    let servers = servers.as_table_like_mut().ok_or("remote.servers isn't a table")?;
    servers.insert(server, value(address));

    let entries = document
        .entry("graphs")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    for graph in graphs {
        let is_there = |entry: &dyn toml_edit::TableLike| is_of(entry, server, Some(graph));
        match entries {
            Item::ArrayOfTables(tables) => {
                if !tables.iter().any(|table| is_there(table)) {
                    let mut entry = Table::new();
                    entry["server"] = value(server);
                    entry["name"] = value(graph);
                    tables.push(entry);
                }
            }
            Item::Value(Value::Array(array)) => {
                if !tables_of(array).any(|table| is_there(table)) {
                    let mut entry = InlineTable::new();
                    entry.insert("server", server.into());
                    entry.insert("name", graph.into());
                    array.push(entry);
                }
            }
            _ => return Err("graphs isn't a list of tables"),
        }
    }
    Ok(())
}

fn tables_of(array: &Array) -> impl Iterator<Item = &InlineTable> {
    array.iter().filter_map(Value::as_inline_table)
}

fn is_of(entry: &dyn toml_edit::TableLike, server: &str, graph: Option<&str>) -> bool {
    let is = |key: &str, text: &str| entry.get(key).and_then(Item::as_str) == Some(text);
    is("server", server) && graph.is_none_or(|graph| is("name", graph))
}

/// Takes the server and the entries of its graphs out.
pub fn remove(document: &mut DocumentMut, server: &str) -> Result<(), &'static str> {
    if let Some(remote) = document.get_mut("remote").and_then(Item::as_table_like_mut) {
        if let Some(servers) = remote.get_mut("servers").and_then(Item::as_table_like_mut) {
            servers.remove(server);
            if servers.is_empty() {
                remote.remove("servers");
            }
        }
        if remote.is_empty() {
            document.remove("remote");
        }
    }
    match document.get_mut("graphs") {
        Some(Item::ArrayOfTables(tables)) => tables.retain(|table| !is_of(table, server, None)),
        Some(Item::Value(Value::Array(array))) => {
            array.retain(|entry| entry.as_inline_table().is_none_or(|table| !is_of(table, server, None)));
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn adding_and_removing_leave_the_rest_as_it_was() {
        let text = "# mine\n[[graphs]]\nroot = \"~/Life\" # here\n\n[browse]\nport = 1\n";
        let mut document: DocumentMut = text.parse().expect("TOML");
        let graphs = ["Life".to_owned(), "Papers".to_owned()];

        for address in ["https://old.example", "https://home.example"] {
            add(&mut document, "home", address, &graphs).expect("added");
        }

        let added: toml::Table = document.to_string().parse().expect("TOML");
        expect_eq!(
            added["remote"]["servers"]["home"].as_str(),
            Some("https://home.example")
        );
        expect_eq!(added["graphs"].as_array().map(Vec::len), Some(3));
        expect_that!(document.to_string(), contains_substring("root = \"~/Life\" # here"));

        remove(&mut document, "home").expect("removed");
        expect_eq!(document.to_string(), text);
    }

    #[gtest]
    fn graphs_written_in_one_line_are_added_to() {
        let mut document: DocumentMut = "graphs = [{ root = \"/a\" }]\n".parse().expect("TOML");

        add(&mut document, "home", "https://h.example", &["Life".to_owned()]).expect("added");

        let added: toml::Table = document.to_string().parse().expect("TOML");
        expect_eq!(added["graphs"][1]["name"].as_str(), Some("Life"));
    }
}
