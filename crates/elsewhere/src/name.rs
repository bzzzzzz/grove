//! What is elsewhere is named with its server: a graph `home:Life`, an extension `classify@home`.

/// Whether this can be the name of a server, an extension, a secret or a device, and nothing more, such as a path.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// The extension and the server of `classify@home`; none for the name of one that is here, or of neither.
pub fn split_extension(name: &str) -> Option<(&str, &str)> {
    let (extension, server) = name.split_once('@')?;
    (is_name(extension) && is_name(server)).then_some((extension, server))
}

/// What `--graph` takes for a graph elsewhere, wherever it is run.
pub fn graph_root(server: &str, graph: &str) -> String {
    format!("{server}:{graph}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn an_extension_elsewhere_is_told_from_one_here_and_from_what_is_no_name() {
        expect_eq!(split_extension("classify@home"), Some(("classify", "home")));
        for other in [
            "classify",
            "@home",
            "classify@",
            "../x@home",
            "a@b@c",
            "-x@home",
            "a@b/c",
        ] {
            expect_eq!(split_extension(other), None, "{other}");
        }
    }
}
