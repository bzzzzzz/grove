//! What passes between `grove remote` and `grove share`, under `/v1`. No address holds a name of a graph or a record, as
//! proxies log addresses.

use grove_elsewhere::command::{CaptureOptions, Command};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of this API.
pub const API: u32 = 1;

pub const ABOUT: &str = "/v1/about";
pub const RUN: &str = "/v1/run";
pub const CAPTURE: &str = "/v1/capture";
pub const EXTENSIONS: &str = "/v1/extensions";
pub const NOTICES: &str = "/v1/notices";

/// On every answer of `grove share`, so that one of something in front of it isn't taken for its own.
pub const ANSWERS: &str = "grove-share";
/// On an answer that a page's server gave.
pub const PAGE: &str = "page";
/// The path asked of a page, with its query.
pub const PATH: &str = "grove-path";

/// The entries of a capture's tar: what is said of it, the file or folder in a folder of its own, and the end, without
/// which it was cut off.
pub const CAPTURE_REQUEST: &str = "request.json";
pub const CAPTURE_ITEM: &str = "item";
pub const CAPTURE_END: &str = "end";

#[derive(Debug, Deserialize, Serialize)]
pub struct About {
    pub api: u32,
    pub graphs: Vec<String>,
    pub pages: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub graph: String,
    pub command: Command,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Captured {
    pub graph: String,
    pub options: CaptureOptions,
}

/// How a command of `grove` ended.
#[derive(Debug, Deserialize, Serialize)]
pub struct Ran {
    pub code: u8,
    pub out: String,
    pub err: String,
}

/// A path of a page: the one wanted, and the one that leads there.
#[derive(Debug, Deserialize, Serialize)]
pub struct PagePath {
    pub path: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Notices {
    /// What to ask after the next time.
    pub last: String,
    pub notices: Vec<Notice>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Notice {
    pub extension: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// The rows of `grove extensions`, passed on as they are but for what `share` leaves out.
pub type Rows = Vec<Value>;

/// Why something isn't answered.
#[derive(Debug, Deserialize, Serialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

pub fn page_url(extension: &str) -> String {
    format!("/v1/pages/{extension}/url")
}

pub fn page_request(extension: &str) -> String {
    format!("/v1/pages/{extension}/request")
}
