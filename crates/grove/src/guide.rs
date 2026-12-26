//! `grove guide`: every command with its arguments and flags, and how to work with a graph, in one read.
//!
//! It is for an agent that meets `grove` for the first time, and would otherwise run `--help` on each command. The
//! commands are read from the clap definitions `--help` prints, so the two can't disagree; the instructions are text
//! kept here. It reads no graph and no configuration, so it works before anything is set up.

use crate::Failure;
use crate::cli::Cli;
use clap::{Arg, Command, CommandFactory};
use std::io::Write;

/// What a graph is, with a pointer to the instructions, which come last: an agent that reads only the head of a long
/// output still learns that they are there.
const INTRO: &str = include_str!("guide/intro.txt");

/// What `--help` can't say: how records are named, the edits, the query language and the usual care.
const FOR_AGENTS: &str = include_str!("guide/agents.txt");

pub fn print(out: &mut dyn Write) -> Result<(), Failure> {
    out.write_all(render(&Cli::command()).as_bytes())
        .map_err(Failure::Output)
}

fn render(root: &Command) -> String {
    let name = root.get_name();
    let version = root.get_version().unwrap_or_default();
    let mut lines = vec![
        format!("{name} {version}. {}.", about(root)),
        INTRO.trim_end().to_owned(),
        String::new(),
        "<required> and [optional] arguments come before the flags. Every command takes".to_owned(),
    ];
    lines.extend(rows(root, "  "));
    lines.push(String::new());
    lines.push("Commands".to_owned());
    for command in root.get_subcommands() {
        push_command(&mut lines, name, command);
    }
    lines.push(String::new());
    lines.push(FOR_AGENTS.to_owned());
    lines.join("\n")
}

/// The command, then those under it, each with the whole of what is typed.
fn push_command(lines: &mut Vec<String>, before: &str, command: &Command) {
    if command.is_hide_set() {
        return;
    }
    let path = format!("{before} {}", command.get_name());
    let mut usage = path.clone();
    for input in command.get_positionals() {
        usage.push(' ');
        usage.push_str(&label(input));
    }
    if command.is_subcommand_required_set() {
        usage.push_str(" <COMMAND>");
    }
    lines.push(format!("  {usage}: {}", about(command)));
    lines.extend(rows(command, "      "));
    for below in command.get_subcommands() {
        push_command(lines, &path, below);
    }
}

fn about(command: &Command) -> String {
    command.get_about().map(ToString::to_string).unwrap_or_default()
}

/// One line for each argument of the command's own, its help in a column.
fn rows(command: &Command, indent: &str) -> Vec<String> {
    let args: Vec<(String, String)> = command
        .get_arguments()
        .filter(|arg| !arg.is_hide_set())
        .map(|arg| (label(arg), arg.get_help().map(ToString::to_string).unwrap_or_default()))
        .collect();
    let width = args.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0);
    args.iter()
        .map(|(label, help)| format!("{indent}{label:<width$}  {help}").trim_end().to_owned())
        .collect()
}

/// How an argument is typed: `<REF>`, `[REF]`, `--depth <DEPTH>`, `--as <person|agent>`.
fn label(arg: &Arg) -> String {
    let choices = arg.get_possible_values();
    let value = if choices.is_empty() {
        arg.get_value_names()
            .and_then(|names| names.first())
            .map_or_else(|| arg.get_id().as_str().to_uppercase(), ToString::to_string)
    } else {
        let names: Vec<&str> = choices.iter().map(|choice| choice.get_name()).collect();
        names.join("|")
    };
    match arg.get_long() {
        Some(long) if arg.get_action().takes_values() => format!("--{long} <{value}>"),
        Some(long) => format!("--{long}"),
        None if arg.is_required_set() => format!("<{value}>"),
        None => format!("[{value}]"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use clap::error::ErrorKind;
    use googletest::prelude::*;
    use typed_graph_core::Edit;

    /// The command lines the instructions name between backticks, but for a query, whose quotes a shell would take.
    fn commands_named(text: &str) -> Vec<&str> {
        text.split('`')
            .filter(|code| code.starts_with("grove ") && !code.contains('\''))
            .collect()
    }

    #[gtest]
    fn every_command_is_listed_and_hidden_ones_are_not() {
        let root = Cli::command();

        let guide = render(&root);

        for command in root.get_subcommands() {
            let start = format!("\n  grove {}", command.get_name());
            expect_eq!(guide.contains(&start), !command.is_hide_set(), "{start}");
        }
        expect_that!(guide, contains_substring("\n  grove get <REF>: Print a record\n"));
        expect_that!(guide, contains_substring("\n  grove tree [REF]: "));
        expect_that!(guide, contains_substring("\n  grove serve on: "));
        expect_that!(guide, contains_substring("\n  grove secret <COMMAND>: "));
        expect_that!(guide, contains_substring("\n      --as <person|agent>  "));
        expect_that!(guide, not(contains_substring("grove serve stop")));
    }

    #[gtest]
    fn the_flag_every_command_takes_is_listed_once() {
        let guide = render(&Cli::command());

        let listed = guide.lines().filter(|line| line.trim_start().starts_with("--graph <"));
        expect_eq!(listed.count(), 1);
    }

    #[gtest]
    fn the_head_says_where_the_instructions_are() {
        let guide = render(&Cli::command());

        let head: Vec<&str> = guide.lines().take(2).collect();
        expect_that!(head[0], starts_with("grove "));
        expect_that!(head[1], contains_substring("under \"For agents\""));
        expect_that!(guide, contains_substring("\n\nFor agents\n\nWhich graph\n"));
    }

    #[gtest]
    fn every_command_the_instructions_name_exists() {
        // The plugin for Claude Code sends an agent to the same commands.
        let plugin = [
            include_str!("../../../plugins/grove/rules/grove.md"),
            include_str!("../../../plugins/grove/skills/find/SKILL.md"),
            include_str!("../../../plugins/grove/skills/add/SKILL.md"),
            include_str!("../../../plugins/grove/skills/setup/SKILL.md"),
        ];
        let mut named = commands_named(FOR_AGENTS);
        named.extend(plugin.into_iter().flat_map(commands_named));

        let refused: Vec<String> = named
            .iter()
            // An extension's.
            .filter(|line| !line.starts_with("grove <name>") && !line.starts_with("grove classify"))
            .filter_map(|line| {
                let words = line.split_whitespace().map(|word| word.trim_matches('"'));
                match Cli::try_parse_from(words) {
                    Ok(cli) if !matches!(cli.command, crate::cli::Command::Extension(_)) => None,
                    Ok(_) => Some(format!("{line}: not built in")),
                    Err(error)
                        if matches!(
                            error.kind(),
                            ErrorKind::MissingRequiredArgument
                                | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
                                | ErrorKind::MissingSubcommand
                        ) =>
                    {
                        None
                    }
                    Err(error) => Some(format!("{line}: {}", error.kind())),
                }
            })
            .collect();
        expect_that!(named.len(), ge(15));
        expect_that!(refused, is_empty());
    }

    #[gtest]
    fn every_edit_the_instructions_show_is_one() {
        let shown: Vec<String> = FOR_AGENTS
            .lines()
            .filter_map(|line| line.strip_prefix("    {"))
            .map(|line| {
                format!("{{{line}")
                    .replace("{...}", "{}")
                    .replace("REF", r#"{"path": "A"}"#)
                    .replace("BLOB", r#"{"mediaType": "text/markdown", "bytes": "aGk="}"#)
            })
            .collect();

        // What follows the edit on its line is what it does.
        let refused: Vec<&String> = shown
            .iter()
            .filter(|line| {
                let first = serde_json::Deserializer::from_str(line).into_iter::<Edit>().next();
                !matches!(first, Some(Ok(_)))
            })
            .collect();
        expect_eq!(shown.len(), 10);
        expect_that!(refused, is_empty());
    }
}
