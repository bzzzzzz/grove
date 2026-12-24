//! The person's configuration, `~/.config/typed-graph/config.toml`, which `grove` and the extensions read. Here only the
//! port in an extension's own table; the graphs come from `grove graphs`.

use std::io;
use std::path::{Path, PathBuf};

pub fn path(home: &Path) -> PathBuf {
    home.join(".config/typed-graph/config.toml")
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Toml { path: PathBuf, source: toml::de::Error },
    #[error("{path}: the port of [{table}] is a number from 1 to 65535")]
    Port { path: PathBuf, table: String },
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

/// The port that the extension's `table` names in the configuration under `home`; `default` when there is no file or no
/// port in it. Other keys and tables are left alone.
pub fn port(home: &Path, table: &str, default: u16) -> Result<u16, ConfigError> {
    let path = path(home);
    match std::fs::read_to_string(&path) {
        Ok(text) => port_in(&text, path, table, default),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(default),
        Err(source) => Err(ConfigError::Io { path, source }),
    }
}

fn port_in(text: &str, path: PathBuf, table: &str, default: u16) -> Result<u16, ConfigError> {
    let file: toml::Table = match text.parse() {
        Ok(file) => file,
        Err(source) => return Err(ConfigError::Toml { path, source }),
    };
    let Some(port) = file.get(table).and_then(|table| table.get("port")) else {
        return Ok(default);
    };
    let port = port.as_integer().and_then(|port| u16::try_from(port).ok());
    port.filter(|port| *port != 0).ok_or_else(|| ConfigError::Port {
        path,
        table: table.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn port_of(text: &str) -> Result<u16, String> {
        port_in(text, PathBuf::from("config.toml"), "browse", 4871).map_err(|error| error.to_string())
    }

    #[gtest]
    fn the_table_names_the_port_and_the_others_are_left_alone() {
        expect_eq!(
            port_of("[[graphs]]\nroot = \"~/Life\"\n[upheap]\nport = 1\n[browse]\nport = 4999\nlater = 1\n"),
            Ok(4999)
        );
    }

    #[gtest]
    fn the_port_is_the_default_unless_named() {
        expect_eq!(port_of(""), Ok(4871));
        expect_eq!(port_of("[browse]\n"), Ok(4871));
    }

    #[gtest]
    fn a_port_that_is_not_one_is_refused() {
        for port in ["\"x\"", "0", "65536"] {
            let refused = port_of(&format!("[browse]\nport = {port}\n"));

            expect_that!(refused, err(starts_with("config.toml: the port of [browse]")), "{port}");
        }
    }
}
