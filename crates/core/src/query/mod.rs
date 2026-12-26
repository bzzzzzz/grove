//! The query language: parsed from text, then evaluated over a graph.
//!
//! A query answers with records only. Reading never refuses for a problem in the graph, so what a query reads is
//! what `get` shows, and a value that isn't valid for its declaration is read as missing.

mod eval;
mod parse;

use crate::graph::{Graph, ROOT, Ref, Refusal};
use crate::key::key_of;
use crate::links::NameIndex;
use crate::{SERVICE, SUGGESTIONS};
use jiff::ZonedDateTime;
use std::collections::HashSet;

/// What `query` keeps and when it is asked.
#[derive(Debug, Clone)]
pub struct QueryOptions {
    /// Only the records below this one, as `from` does.
    pub scope: Option<usize>,
    /// Include the service tree.
    pub service: bool,
    /// The moment `today` and `now` are read from, in the caller's time zone. The core never reads the clock.
    pub now: ZonedDateTime,
}

impl Graph {
    /// The records a query matches, in its order. The query is refused if it doesn't parse (`invalid_query`), if
    /// a reference in `from` or `under` names no single record (`invalid_query`) or if it asks for what the graph
    /// doesn't read yet (`unsupported`).
    pub fn query(&self, query: &str, options: &QueryOptions) -> Result<Vec<usize>, Refusal> {
        let parsed = parse::parse(self, query, &options.now)?;
        let reach = Reach::new(self);
        let eval = eval::Eval::new(self, &reach, options);
        let covered = reach.covered(self, &parsed.from, options.scope, options.service);
        let mut found: Vec<usize> = match &parsed.condition {
            Some(condition) => covered.into_iter().filter(|&idx| eval.holds(idx, condition)).collect(),
            None => covered,
        };
        eval.order(&mut found, &parsed.order);
        if let Some(limit) = parsed.limit {
            found.truncate(limit);
        }
        Ok(found)
    }
}

/// How the records reach each other: through the home and the secondary parents, and by name.
pub(crate) struct Reach {
    /// Each record's home and its resolved secondary parents.
    parents: Vec<Vec<usize>>,
    /// The records each is a secondary parent of.
    secondary_children: Vec<Vec<usize>>,
    pub(crate) names: NameIndex,
}

impl Reach {
    pub(crate) fn new(graph: &Graph) -> Reach {
        let names = graph.name_index();
        let parents: Vec<Vec<usize>> = graph
            .nodes
            .iter()
            .map(|node| {
                let secondary = node.read.parent.iter().flatten();
                let resolved = secondary.filter_map(|plain| graph.link_target(plain, &names));
                node.input.home.into_iter().chain(resolved).collect()
            })
            .collect();
        let mut secondary_children = vec![Vec::new(); graph.nodes.len()];
        for (idx, node) in graph.nodes.iter().enumerate() {
            for &parent in parents[idx].iter().filter(|&&parent| Some(parent) != node.input.home) {
                secondary_children[parent].push(idx);
            }
        }
        Reach {
            parents,
            secondary_children,
            names,
        }
    }

    /// The children of a record, the secondary ones included. The service tree is left out unless asked for.
    pub(crate) fn children(&self, graph: &Graph, idx: usize, service: bool) -> impl Iterator<Item = usize> {
        let secondary = self.secondary_children[idx].iter().copied();
        let secondary = secondary.filter(move |&child| service || !in_service(graph, child));
        graph.shown_children(idx, service).chain(secondary)
    }

    /// Whether `idx` is below `ancestor` through its home or any secondary parent, `ancestor` itself left out.
    pub(crate) fn is_below(&self, idx: usize, ancestor: usize) -> bool {
        if idx == ancestor {
            return false;
        }
        let mut visited = HashSet::from([idx]);
        let mut pending = vec![idx];
        while let Some(current) = pending.pop() {
            for &parent in &self.parents[current] {
                if parent == ancestor {
                    return true;
                }
                if visited.insert(parent) {
                    pending.push(parent);
                }
            }
        }
        false
    }

    /// The records a query or search covers, in the graph's order: those below any of `from`, if any is given, and
    /// below `scope`, if given. The service tree is left out unless asked for, or unless a `from` or the scope is
    /// in it, and the suggestions unless one of them is there.
    pub(crate) fn covered(&self, graph: &Graph, from: &[usize], scope: Option<usize>, service: bool) -> Vec<usize> {
        let bounds = from.iter().chain(&scope);
        let service = service || bounds.clone().any(|&bound| in_service(graph, bound));
        let suggestions = graph.resolve(&Ref::Path(SUGGESTIONS.to_owned())).ok();
        // The path may lead elsewhere by an alias.
        let suggestions = suggestions.filter(|&idx| key_of(&graph.nodes[idx].path) == key_of(SUGGESTIONS));
        let is_suggested =
            |idx: usize| suggestions.is_some_and(|suggestions| idx == suggestions || self.is_below(idx, suggestions));
        let with_suggested = bounds.clone().any(|&bound| is_suggested(bound));
        (0..graph.nodes.len())
            .filter(|&idx| service || !in_service(graph, idx))
            .filter(|&idx| with_suggested || !is_suggested(idx))
            .filter(|&idx| from.is_empty() || from.iter().any(|&bound| self.is_below(idx, bound)))
            .filter(|&idx| scope.is_none_or(|bound| self.is_below(idx, bound)))
            .collect()
    }
}

/// Whether the home chain of a record passes through the service tree, which it may be.
fn in_service(graph: &Graph, idx: usize) -> bool {
    let mut current = idx;
    while let Some(home) = graph.nodes[current].input.home {
        if home == ROOT {
            return graph.nodes[current].input.name == SERVICE;
        }
        current = home;
    }
    false
}
