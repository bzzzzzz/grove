# Grove

Your files as a graph that you and your agents both can read, search and write.

Point `grove` at a folder and it becomes a **typed graph**: every file and folder is a record, with a type, fields and
links to others. The files stay ordinary files that you can open, sync and keep in git. A file dropped in is already a
record, and what you know about it goes in a small `.toml` beside it. Each folder can say what belongs in it, so a person or
an agent adding something knows where it goes and what it must say.

On top of that come programs that do work with a graph:

- **A classifier** files what you drop in an inbox: it asks a model what a thing is and where it belongs, and you go over
  what it did. The model can be one on your own computer.
- **Grove.app,** a Mac menu bar app, takes a thought, a file or a picture from anywhere with one key press.
- **A reader** shows every graph in the browser.
- **Upheap,** a ranked todo list, hands tasks to coding agents and brings back their questions and reviews.
- **A Telegram bot** captures from the phone, and **an Obsidian plugin** shows types and links in your notes.
- **A plugin for Claude Code** has it look things up in your graphs, and keep there what is worth keeping.
- **Sharing** lets your laptop use graphs that are on another computer of yours.

Everything runs on your own computers, for one person. A model, Telegram or a tunnel sees your data only when you set one
up, and a graph can say which programs may use it and that only a local model may read it.

> **This is an early personal project.** Its author uses it, on macOS, and everything can still change:
> the format, the commands and the configuration. Keep a backup, or your graph in git.

## Try it

On a Mac with Apple silicon and macOS 14 or later, [Homebrew](https://brew.sh) installs Grove.app and `grove`, with all its
extensions:

```sh
brew install --cask bzzzzzz/tap/grove
```

On Linux, download the [latest release](https://github.com/bzzzzzz/grove/releases/latest) and keep its programs in one
folder, as `grove` finds its extensions beside itself:

```sh
curl -fsSLO "https://github.com/bzzzzzz/grove/releases/latest/download/grove-$(uname -m)-unknown-linux-musl.tar.gz"
mkdir -p ~/.local/lib/grove ~/.local/bin
tar -xzf grove-*-unknown-linux-musl.tar.gz -C ~/.local/lib/grove
ln -sf ~/.local/lib/grove/grove ~/.local/lib/grove/upheap ~/.local/bin/   # a folder on your PATH
```

Then make a graph:

```sh
mkdir -p ~/things/Books && echo "A good one on joints." > ~/things/Books/Woodwork.md
grove init ~/things                          # makes the folder a graph; writes only graph.toml
grove --graph ~/things tree
grove --graph ~/things search joints
grove --graph ~/things capture --text "Build a shelf for the hall"
```

Everything it prints is JSON, for programs and agents as much as for you. `grove guide` tells an agent how to use it.

To build it yourself, with [Rust](https://rustup.rs): `cargo install --path crates/grove` in a checkout installs `grove`
alone. For the whole of it, with [Bazel](docs/dev/building.md): `bazelisk build --config=release //packaging:programs`, or
`//app` on a Mac with Xcode, which is Grove.app.

## Documentation

- [Using grove](docs/user/grove.md): the commands, the classifier, the service, Grove.app, the bot and Obsidian.
- [From Claude Code](docs/user/claude-code.md): the plugin, `/plugin install grove --marketplace bzzzzzz/grove`.
  [Upheap's](docs/user/upheap/claude-code.md) is beside it, for Claude Code and Copilot CLI.
- [The reader](docs/user/browse.md), [the review](docs/user/classify.md), [Upheap](docs/user/upheap/README.md) and
  [graphs on another computer](docs/user/remote.md).
- [The data model](docs/dev/work/model-design.md) and why it is shaped so, [how it looks as
  files](docs/dev/work/files-design.md), and [the other designs](docs/dev/work/README.md).
- [Building](docs/dev/building.md): how to build and test it.
- [Releasing](docs/dev/releasing.md): how a version is built and published.
- [Security](SECURITY.md): what is protected, what isn't, and how to report a hole.

## The code

A Rust workspace in `crates/`, a Swift app in `app/`, web apps in TypeScript beside the program that serves each, Upheap
in `upheap/`, and the plugin in `obsidian/`. [CLAUDE.md](CLAUDE.md) says what each part is and lists the checks to run.
Most of the code is written with Claude Code.

Issues are welcome. Before a large change, open one first: the direction is one person's.

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you like. Unless you say otherwise, what you contribute is under
both.
