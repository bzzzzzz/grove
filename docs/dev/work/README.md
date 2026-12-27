# Work

## In flight

- **The data model** ([model-design.md](model-design.md)): a brief, to agree on before the design goes further.
- **The model specification** ([model-spec.md](model-spec.md)): drafted in full: the data, the operations, the
  query language and the problems.
- **The files representation** ([files-design.md](files-design.md)): how a graph looks on disk. Aligned with the
  specification, with no open layout decisions.
- **The database representation** ([db-design.md](db-design.md)): how a graph sits in SQLite or Postgres:
  one row per record, derivation in a library cache refreshed by change, a full-text index, one `apply` per graph
  at a time, history of its own. A draft.
- **The command-line tool** ([cli-design.md](cli-design.md)): `grove` in Rust over the files representation, its
  commands as the spec's operations in JSON, and extensions as `grove-<name>` executables calling it. A sketch; the
  built slices are making a graph of a folder (`init`), reading it (`get`, `tree`, `describe`, `check`), writing it
  (`apply`), finding records (`query`, and `search` by words, in documents and by meaning) and running an extension.
- **The local service and the classifier** ([service-design.md](service-design.md)): a program that watches the local
  graphs and starts extensions, the first of which suggests where what is dropped into an inbox belongs. Then quick
  capture, a Telegram bot, Upheap on a graph, and access for agents over the network. A draft; the classifier suggests
  where each thing in the inbox goes (`grove classify on` and `run`), and nothing moves before the person has accepted
  it with `grove classify review`, or on its page ([the guide](../../user/classify.md)). Any agent can suggest changes
  the same way, with `grove suggest`. It describes what is filed already too. `grove serve` has it run by itself. Next:
  Grove, the quick capture.
- **Grove** ([app-design.md](app-design.md)): a Mac app that hands a file, a picture or a thought to a graph's inbox
  from a bar opened by a key press. A draft; built: `grove graphs` and `grove classify status`, and the app with typed
  thoughts, files and pictures (also dropped on the menu bar icon), the menu with the number of what waits, the failed
  captures, notifications that open the page of what to go over, a bar that waits in the corner while things are
  collected for it, settings, what is missing and starting at sign-in; the app carries its own `grove` and
  `grove-classify`; `grove serve status`.
- **The Telegram bot** ([telegram-design.md](telegram-design.md)): captures from the phone into a graph through a bot
  that answers only the owner, shows what is suggested for each thing, and lets it be gone over in the chat. A draft;
  built: setup, texts, photos, files and videos, run by the service, notices, going over in the chat.
- **Upheap on a graph** ([upheap-design.md](upheap-design.md)): Upheap's command line, agent loop and web app, moved
  into this repository and cut to one person, with the tasks as records in a graph. Stage 1 built: Upheap's code in `upheap/`;
  its database mirrored to a graph and rebuilt from it, checked after each of the command line's tests; the server on
  a graph for one person (`grove upheap serve`, `setup`, `url`, `open`, `status`); run tokens; the cuts (Jira, mail and the tick;
  sign-in for many people, SSO and operators; members, invites, roles, notifications, parameter management, saved
  views, the Data page, chart blocks; HTML blocks and document images are back, the images kept in the graph); Grove.app carries `grove-upheap` and `upheap`. Next:
  using it, and Jira as an extension of its own if it is missed.
- **The reader** (`grove browse`, see [the guide](../../user/browse.md)): a local web reader of every graph, in Upheap's
  look. Built: the tree, records, links and images, search, diagrams and live HTML blocks, pages that follow the files,
  tables and PDFs, and editing a text. What it shares with Upheap's server is in `crates/local`.
- **One address for all pages** (`grove home`, see [the guide](../../user/home.md)): built, with its bar on the Mac, in
  Grove.app's window and on a phone. Next, if missed: counts in the bar, and a search over all pages.
- **Extensions, one way in** ([extensions-design.md](extensions-design.md)): how an extension describes itself, so the
  service keeps it, Grove.app shows it, and a graph says who and which models may use it. Built, the last stage being
  the review as a page of the classifier.
- **Graphs on another machine** ([remote-design.md](remote-design.md)): `grove share`, where the graphs are, lets a
  device in to the graphs and pages it was given; `grove remote`, on the laptop, brings them to `grove` and Grove.app
  over HTTPS. A phone's browser is let in to the pages by a link. A worker elsewhere reaches Upheap with a token. Built, and
  tried with both ends on one machine; not yet behind a real proxy, on a real phone or on Linux
  ([the guide](../../user/remote.md)).
- **The Claude Code plugin** (`plugins/grove/`, see [the guide](../../user/claude-code.md)): tells a session which graphs
  there are and what they hold, and has skills to find, to add and to set a graph up from existing files. Built. Next:
  using it, to see whether what it adds is worth keeping.
- **The Upheap plugin** (`plugins/upheap/`, see [the guide](../../user/upheap/claude-code.md)): tells a session in Claude
  Code or Copilot CLI which heaps there are and when to use them, and has skills to add, to report and to do the next item.
  Built. Next: using it, to see whether it adds the right items and leaves the rest alone.
- **One interface** ([interface.md](interface.md)): Grove's look, parts and words defined once, in
  [ux.md](../ux.md), and the web apps on one library of parts. Built: the definition, the library's first parts, and the
  reader, the review, the bar of `grove home` and Upheap on it, with the destination beside the review's Add, which
  `grove` works out for the review and the Mac app.

## Next

- The core tools: read and check, query and search, write and move, convert between files and a database.
- Converting a vault of notes on a historical book, a graph in the knowledge-graph layout and an Upheap heap, to test the format.
- The classifier, the first extension, on real crafts and documents.
