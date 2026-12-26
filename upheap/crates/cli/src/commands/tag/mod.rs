//! The tag commands: their args and flows.

use clap::builder::{PossibleValuesParser, TypedValueParser};
use domain::tag::TagColor;

use crate::commands::HeapArgs;
use crate::commands::heap_api::named_heap;
use crate::lookup::HeapName;
use crate::{App, CliError};

pub mod add;
pub mod edit;
pub mod list;
pub mod promote;
mod refusal;

/// Whose tags a command works on: those of the team `--team` names, or a heap's.
enum TagScope<'a> {
    Team(&'a str),
    Heap(HeapName<'a>),
}

impl<'a> TagScope<'a> {
    fn find(team: Option<&'a str>, heap: &'a HeapArgs, app: &'a App) -> Result<Self, CliError> {
        match team {
            Some(team) => Ok(Self::Team(team)),
            None => Ok(Self::Heap(named_heap(heap.name.as_deref(), app)?)),
        }
    }
}

/// The value parser of `--color`: one of the palette's codes, which `--help` lists, read into the colour.
fn color_parser() -> impl TypedValueParser<Value = TagColor> {
    PossibleValuesParser::new(TagColor::ALL.map(TagColor::code)).try_map(|code| TagColor::from_code(&code).ok_or(code))
}
