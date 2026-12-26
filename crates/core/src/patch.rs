//! Changing part of a text by a unified diff, for the edit `patch`.

/// The text with the diff made in it, or why it can't be. The lines of a hunk say where it goes: the numbers in its
/// header only choose among places that are alike, as the text may have changed since the diff was made.
pub fn patch(text: &str, diff: &str) -> Result<String, String> {
    let hunks = read(diff)?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    // Where the hunk before ends, and by how much the lines have moved since the diff's numbers.
    let (mut from, mut moved) = (0, 0);
    for (number, hunk) in (1..).zip(&hunks) {
        let at = find(&lines, from, moved, hunk).map_err(|why| format!("part {number} of the diff {why}"))?;
        lines.splice(at..at + hunk.old.len(), hunk.new.iter().copied());
        from = at + hunk.new.len();
        moved += hunk.new.len() as isize - hunk.old.len() as isize;
    }
    Ok(lines.join("\n"))
}

struct Hunk<'a> {
    /// The line it starts at by its header, from 0.
    line: isize,
    old: Vec<&'a str>,
    new: Vec<&'a str>,
}

fn read(diff: &str) -> Result<Vec<Hunk<'_>>, String> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let diff = diff.strip_suffix('\n').unwrap_or(diff);
    for line in diff.split('\n') {
        if let Some(header) = line.strip_prefix("@@") {
            let start = header.trim_start().strip_prefix('-');
            let digits = start.map(|start| start.chars().take_while(char::is_ascii_digit).collect::<String>());
            let line = digits
                .and_then(|digits| digits.parse::<isize>().ok())
                .ok_or_else(|| format!("{line:?} doesn't start a part of a unified diff"))?;
            hunks.push(Hunk {
                line: (line - 1).max(0),
                old: Vec::new(),
                new: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            // The names of the files, which some tools put first.
            if line.starts_with("--- ") || line.starts_with("+++ ") {
                continue;
            }
            return Err("the diff doesn't start with a line such as @@ -3,1 +3,1 @@".to_owned());
        };
        match line.chars().next() {
            Some('-') => hunk.old.push(&line[1..]),
            Some('+') => hunk.new.push(&line[1..]),
            Some(' ') => {
                hunk.old.push(&line[1..]);
                hunk.new.push(&line[1..]);
            }
            // An empty line whose space was dropped on the way.
            None => {
                hunk.old.push("");
                hunk.new.push("");
            }
            // "\ No newline at end of file": how the text ends stays as it is.
            Some('\\') => {}
            Some(_) => {
                return Err(format!(
                    "{line:?} is no line of a unified diff: it starts with ' ', '-' or '+'"
                ));
            }
        }
    }
    if hunks.is_empty() {
        return Err("the diff is empty".to_owned());
    }
    Ok(hunks)
}

fn find(lines: &[&str], from: usize, moved: isize, hunk: &Hunk) -> Result<usize, &'static str> {
    if hunk.old.is_empty() {
        // Only an empty text has no line to say where.
        return if lines == [""] {
            Ok(0)
        } else {
            Err("has no line that is there already, to say where it goes")
        };
    }
    let places: Vec<usize> = lines
        .windows(hunk.old.len())
        .enumerate()
        .skip(from)
        .filter(|(_, window)| *window == hunk.old.as_slice())
        .map(|(at, _)| at)
        .collect();
    match places.as_slice() {
        [] => Err("doesn't fit: the text no longer has the lines it changes"),
        [only] => Ok(*only),
        many => many
            .iter()
            .copied()
            .find(|&at| at as isize == hunk.line + moved)
            .ok_or("fits in several places: give it more of the lines around it"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    const TEXT: &str = "# Tote\n\nLeather: 2 mm\nThread: black\n";

    #[gtest]
    fn a_line_is_changed_where_it_is_now() {
        let diff = "--- a\n+++ b\n@@ -1,1 +1,2 @@\n-Leather: 2 mm\n+Leather: 3 mm\n+Edge: raw\n";

        expect_eq!(
            patch(TEXT, diff),
            Ok("# Tote\n\nLeather: 3 mm\nEdge: raw\nThread: black\n".to_owned())
        );
    }

    #[gtest]
    fn several_parts_are_made_in_order() {
        let diff = "@@ -1,2 +1,3 @@\n # Tote\n+For work\n\n@@ -4 +5 @@\n-Thread: black\n+Thread: red";

        expect_eq!(
            patch(TEXT, diff),
            Ok("# Tote\nFor work\n\nLeather: 2 mm\nThread: red\n".to_owned())
        );
    }

    #[gtest]
    fn a_line_that_is_there_twice_is_told_by_its_number() {
        let text = "a\nx\nb\nx\n";

        expect_eq!(patch(text, "@@ -4 +4 @@\n-x\n+y\n"), Ok("a\nx\nb\ny\n".to_owned()));
        expect_that!(
            patch(text, "@@ -9 +9 @@\n-x\n+y\n"),
            err(contains_substring("several places"))
        );
        expect_eq!(patch(text, "@@ -9 +9 @@\n b\n-x\n+y\n"), Ok("a\nx\nb\ny\n".to_owned()));
    }

    #[gtest]
    fn an_empty_text_is_written() {
        expect_eq!(patch("", "@@ -0,0 +1 @@\n+first\n"), Ok("first\n".to_owned()));
    }

    #[gtest]
    fn what_does_not_fit_is_refused() {
        expect_that!(
            patch(TEXT, "@@ -3 +3 @@\n-Leather: 5 mm\n+x\n"),
            err(contains_substring("no longer"))
        );
        expect_that!(patch(TEXT, "@@ -3 +3 @@\n+x\n"), err(contains_substring("say where")));
        expect_that!(
            patch(TEXT, "Leather: 3 mm"),
            err(contains_substring("start with a line"))
        );
        expect_that!(
            patch(TEXT, "@@ -3 +3 @@\nLeather: 3 mm"),
            err(contains_substring("no line of"))
        );
        expect_that!(patch(TEXT, ""), err(anything()));
    }
}
