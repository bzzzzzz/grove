//! The typed-graph model, with no storage and no IO.
//!
//! A representation (the files crate today) reads its storage into a list of [`RecordInput`]s. [`Graph`] turns
//! them into what the commands answer: records by path or id, views, trees and the structural problems of a
//! graph. The input types and the view types are separate, so a storage can change without changing the answers.

#![forbid(unsafe_code)]

mod apply;
mod convert;
mod decl;
mod declare;
mod declares;
mod edit;
mod front_matter;
mod graph;
mod input;
mod key;
mod links;
mod order;
mod patch;
mod pattern;
mod query;
mod relink;
mod scope;
mod search;
mod sounds;
mod values;
mod view;

pub use apply::{Applied, ApplyRefusal, FieldOrder, Outcome, Relinked, apply};
pub use decl::{
    BlobTypes, ByShape, ChildTypes, Content, Declarations, FieldDecl, FieldKind, MatchRule, Rules, SourceKind, TypeDecl,
};
pub use edit::{ApplyOptions, BlobInput, Create, Edit, EditRef};
pub use front_matter::split_front_matter;
pub use graph::{Graph, Ref, Refusal};
pub use input::{BlobInfo, FieldValue, Number, Origin, RecordInput, Writer};
pub use key::{FORBIDDEN, is_device, key_of, name_defect};
pub use pattern::path_matches;
pub use query::QueryOptions;
pub use search::{Hit, SearchOptions, WordIndex, Words};
pub use values::RESERVED_KEYS;
pub use view::{
    DeclaredField, DeclaredType, IncompleteEntry, Level, LinkFrom, Place, Problem, RecordRef, RecordView, Report,
    ReportEntry, ResolvedType, TreeNode,
};

/// The name of the service tree, the one dot name a record may have, directly under the root.
pub const SERVICE: &str = ".service";

/// Where suggestions are kept, changes that wait for a person. A query or a search looks there only when asked to, so that
/// what was only suggested isn't taken for a fact.
pub const SUGGESTIONS: &str = "Inbox/Suggestions";
