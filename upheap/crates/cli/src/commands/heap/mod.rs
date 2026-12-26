pub mod add;
pub mod archive;
pub mod edit;
pub mod list;
pub mod priority;
pub mod show;
pub mod suggest;
pub mod use_heap;
pub mod weights;

use clap::Args;

use crate::commands::SharedArgs;

/// What the commands that take one heap, and no more, are given.
#[derive(Args, Debug)]
pub struct HeapNameArgs {
    /// team/heap, or a heap slug only one of your teams has. Without it, the default heap
    #[arg(value_name = "HEAP")]
    pub heap: Option<String>,
    #[command(flatten)]
    pub shared: SharedArgs,
}
