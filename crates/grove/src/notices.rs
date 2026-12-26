//! `grove notify`: what an extension has Grove.app show as a notification, each in a file that the app deletes.
//!
//! What a notice says is the person's own: it comes on stdin, as `ps` shows arguments to anyone on the computer, it is
//! kept where only the person can read it, and no message repeats it.

use crate::access::Chain;
use crate::config::Config;
use crate::{Failure, state};
use grove_elsewhere::name::split_extension;
use grove_elsewhere::{REMOTE, SHARE};
use grove_pages::app_path::AppPath;
use serde::{Deserialize, Serialize};
use std::fs::{self, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Who the service's own notices are from.
pub const SERVICE: &str = "service";

/// How long a notice waits for the app.
const WAITS_FOR: Duration = Duration::from_secs(24 * 3600);
/// How many wait at most. The oldest go first.
const MOST: usize = 100;

/// The longest title and key, and the longest body, in characters.
const LONGEST_LINE: usize = 200;
const LONGEST_BODY: usize = 500;
/// The longest `open` and `reveal`, in bytes. Cut, they would lead elsewhere, so a longer one is left out.
const LONGEST_TARGET: usize = 4096;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// The extension elsewhere it is from, `classify@home`, which only the extension that brings it may say.
    #[serde(default, skip_serializing)]
    pub from: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// A path of the extension's page, as it stands in an address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// A file, by its full path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reveal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// What a file holds.
#[derive(Serialize)]
struct Left<'a> {
    extension: &'a str,
    #[serde(flatten)]
    notice: Notice,
}

/// A notice for the other computers that may see it, which `grove share` hands out.
#[derive(Serialize)]
struct Shared<'a> {
    /// The graph it is about, by its folder.
    graph: Option<PathBuf>,
    #[serde(flatten)]
    left: Left<'a>,
}

/// Leaves the notice on the input for the app, from the extension that ran this `grove`, on the graph it names. Nothing
/// when it is muted.
pub fn run(home: &Path, chain: &Chain, graph: Option<PathBuf>, input: &mut dyn Read) -> Result<(), Failure> {
    let extension = chain.last().ok_or(Failure::Denied {
        code: "not_an_extension",
        message: "a notice is an extension's, and no extension ran this: GROVE_EXTENSION is not set".to_owned(),
    })?;
    if !grove_elsewhere::name::is_name(extension) {
        return Err(Failure::Denied {
            code: "invalid_name",
            message: format!("{extension:?} isn't a name: letters, digits, - and _"),
        });
    }
    let mut text = Vec::new();
    input.read_to_end(&mut text).map_err(Failure::Input)?;
    let notice: Notice = serde_json::from_slice(&text).map_err(|e| {
        // The parser's own words may hold what the notice says.
        invalid(format!(
            "at line {}, column {}: give a JSON object with title, and body, open or reveal, and key",
            e.line(),
            e.column()
        ))
    })?;
    let config = Config::read(home)?;
    let graph = graph.map(|graph| std::path::absolute(&graph).unwrap_or(graph));
    if let Some(from) = &notice.from {
        if extension != REMOTE || split_extension(from).is_none() {
            return Err(invalid("from is for the extension that brings notices from elsewhere"));
        }
        let from = from.clone();
        return if config.is_muted(&from) {
            Ok(())
        } else {
            leave(home, &from, notice)
        };
    }
    if config.is_muted(extension) {
        return Ok(());
    }
    if config.has_on(SHARE) {
        // Those who may see it are told who asks, by the folder. That it can't be left is no reason to tell nobody here.
        let left = Left {
            extension,
            notice: check(notice.clone())?,
        };
        let _ = write(&state::folder(home).join("shared-notices"), &Shared { graph, left });
    }
    leave(home, extension, notice)
}

fn invalid(why: impl std::fmt::Display) -> Failure {
    Failure::Denied {
        code: "invalid_notice",
        message: format!("the notice isn't valid: {why}"),
    }
}

/// Writes the notice for the app, whether its sender is muted or not.
pub fn leave(home: &Path, extension: &str, notice: Notice) -> Result<(), Failure> {
    let notice = check(notice)?;
    let folder = state::folder(home).join("notices");
    write(&folder, &Left { extension, notice }).map_err(|source| Failure::Io { path: folder, source })
}

/// The notice as it may be shown: its texts are one line each and not too long.
fn check(notice: Notice) -> Result<Notice, Failure> {
    let title = one_line(&notice.title, LONGEST_LINE);
    if title.is_empty() {
        return Err(invalid("title is empty"));
    }
    if notice.open.is_some() && notice.reveal.is_some() {
        return Err(invalid("open and reveal can't both be there"));
    }
    let open: Option<AppPath> = notice
        .open
        .map(|open| open.parse())
        .transpose()
        .map_err(|_| invalid("open is a path of the page: it starts with one / and holds no control character"))?;
    let is_file = |file: &str| file.starts_with('/') && !file.contains(char::is_control);
    if notice.reveal.as_deref().is_some_and(|file| !is_file(file)) {
        return Err(invalid("reveal is the full path of a file, without control characters"));
    }
    let text = |text: Option<String>, longest| {
        text.map(|text| one_line(&text, longest))
            .filter(|text| !text.is_empty())
    };
    let target = |target: Option<String>| target.filter(|target| target.len() <= LONGEST_TARGET);
    Ok(Notice {
        from: None,
        title,
        body: text(notice.body, LONGEST_BODY),
        open: target(open.map(|open| open.to_string())),
        reveal: target(notice.reveal),
        key: text(notice.key, LONGEST_LINE),
    })
}

/// The text without control characters, cut with an ellipsis when it is longer.
fn one_line(text: &str, longest: usize) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let line = line.trim();
    if line.chars().count() <= longest {
        return line.to_owned();
    }
    let cut: String = line.chars().take(longest - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Writes the file aside and then moves it, so the app never reads half of one. Its name is in the order of time.
fn write(folder: &Path, left: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    drop_old(folder)?;
    // Its mode is 0600.
    let mut new = tempfile::Builder::new().prefix(".new-").tempfile_in(folder)?;
    serde_json::to_writer(&mut new, left)?;
    new.flush()?;
    let name = ulid::Ulid::generate().to_string().to_lowercase();
    new.persist(folder.join(format!("{name}.json"))).map_err(|e| e.error)?;
    Ok(())
}

/// Removes what has waited too long, and the oldest when there are too many. Another may be removing them too.
fn drop_old(folder: &Path) -> io::Result<()> {
    let mut waiting: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let age = entry
            .metadata()
            .and_then(|found| found.modified())
            .map(|at| at.elapsed());
        if age.is_ok_and(|age| age.is_ok_and(|age| age > WAITS_FOR)) {
            let _ = fs::remove_file(entry.path());
        } else if entry.path().extension().is_some_and(|extension| extension == "json") {
            waiting.push(entry.path());
        }
    }
    waiting.sort();
    let extra = (waiting.len() + 1).saturating_sub(MOST);
    for file in &waiting[..extra] {
        let _ = fs::remove_file(file);
    }
    Ok(())
}
