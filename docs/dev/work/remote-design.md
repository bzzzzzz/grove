# Graphs on another machine

A graph that lives on one computer, used from another: the person keeps their knowledge base on a machine that is always
on and works with it from a laptop as if it were there. It builds on [the command-line tool](cli-design.md), through
which everything reads and writes a graph, and on [extensions](extensions-design.md), which say what runs beside it.

## Background and the problem

Today `grove`, its service, the extensions and Grove.app work on folders of the computer they run on. Their web servers
listen on 127.0.0.1 and answer nobody else, and the app opens no page from elsewhere. So a graph on another machine can
be used only by copying its folder, where edits of two sides conflict and every file is on both, or through SSH, which
some networks and hosts don't allow. A person should be able to keep their graphs
on a machine that is always on and work with them from a laptop, with the agents' workers on a third machine, where no
SSH tunnel is possible.

## The goal and the scope

`grove`, the app's bar, menu, pages and notifications work on a graph of another machine over HTTPS. The graph's files
change only where they are.

**In scope:** the commands on a graph's records and `capture`; the pages of extensions; how the extensions stand;
notices; access per device; the pages in the browser of a phone; Upheap for a worker on a third machine; a machine without macOS as the one with the graphs.

**Out of scope:** working without a connection; opening the files in Finder, Obsidian or an editor of the laptop;
several people; certificates and addresses, which are left to what is put in front; changing the other machine's
configuration.

**Accepted risks.**

1. A device's token reads and writes what the device was given, from anywhere that reaches the server. It is kept in the
   Keychain, sent only over HTTPS, limited to named graphs and pages, and taken back with one command.
2. A tunnel that ends HTTPS at its provider, as Cloudflare's does, lets that provider read what passes. Tailscale's and
   one's own proxy don't. The guide says which is which.
3. A browser that was let in reads and writes, for 90 days, what it was given, with whoever holds the phone. It is limited
   and taken back as a token is.

## How it's built

```
 laptop                                             the machine with the graphs
 Grove.app ─► grove ─► grove-remote ──── HTTPS ───► proxy ─► grove-share ─► grove ─► the graph
     │                     │                                      │
     └─ page (127.0.0.1) ──┘ passes requests on                   └─► the extensions' own servers (127.0.0.1)

 worker:  upheap ───────────────────── HTTPS ───► proxy ─► grove-upheap, with a token of Upheap's own
```

Two extensions, in one crate, `crates/remote`:

- **`grove share`**, where the graphs are: a server on 127.0.0.1, port 4873 or `[share] port`, that the service keeps.
  It works only through `$GROVE_BIN`.
- **`grove remote`**, on the laptop: the only thing that talks to it. Its `serve` brings the pages and the notices.

`grove` itself knows only that a graph is elsewhere, and hands the command to `grove-remote`. It has no network
code: what the two agree on is in `crates/elsewhere`.

As `share` is an extension, the rules there are hold as they are: a graph whose `allow` doesn't name `share` is on no
other machine, whatever a device was given.

**HTTPS is not ours.** The server speaks HTTP on 127.0.0.1, and something in front gives it an address and a
certificate: `tailscale serve`, a proxy with a domain, or an outbound tunnel. The client refuses `http://` to any
address but this computer's.

## Configuration

Where the graphs are, `[share]` turns it on. On the laptop:

```toml
[remote.servers]
home = "https://home.example.ts.net"

[[graphs]]
server = "home"
name = "Life"
```

`grove remote add` writes both. An entry with a `server` has no other keys: `extensions`, `allow`, `models` and the agent
are said where the graph is, and here they would promise what they don't do, so they are refused.

`--graph` takes `home:Life`, or the name when no other graph has it. `grove graphs` lists it with `root` `home:Life`,
which `--graph` takes as it takes any `root`, and with `server` and `remote_name`, its name there. One with the name of another
graph is named `Life (home)`. Listing asks nobody, so it says `usable` without knowing.

An extension on the laptop isn't told of a graph elsewhere and may not use it: extensions run where the graph is.

## Devices

```sh
grove share add laptop --graph Life --page browse --page classify    # prints the token, once
grove share list
grove share remove laptop
```

A token is 32 random bytes. `~/.local/state/typed-graph/devices.json`, mode 0600, holds its SHA-256, the device's name,
its graphs by their folders, and its pages. It is read at each request, so a device that is removed is out at once, and so
is a graph that is taken from the configuration or whose `allow` stops naming `share`.

Nothing is given by default. A page is given only if it keeps to the device's graphs, which its extension says with
`shareable` in its description; `share` refuses any other. `browse`, `classify` and `upheap` do. Upheap's is of one
graph, that of its tasks, so a device needs `--graph Tasks --page upheap`.

## The API

JSON, under `/v1`, each request with `Authorization: Bearer <token>`. Without a good one the answer is 401 and says
nothing more. No address holds a graph's or a record's name, since a proxy logs addresses: they are in bodies and headers.

| Request | Answer |
| --- | --- |
| `GET /v1/about` | `{"api": 1, "graphs": ["Life"], "pages": ["browse"]}` |
| `POST /v1/run` `{"graph", "command"}` | `{"code", "out", "err"}`, as `grove` ended there |
| `POST /v1/capture`, a tar | The same |
| `GET /v1/extensions?status=` | The rows of `grove extensions` for the device's pages, without what tells of another graph |
| `POST /v1/pages/{extension}/url` `{"path"}` | `{"path"}`: what its `url` printed, without the host |
| any `/v1/pages/{extension}/request` | What the page's server answers |
| `GET /v1/notices?after=` | `{"last", "notices"}`; waits up to 25 seconds for one |

**A command is data, not a command line.** `command` is one of `get`, `tree`, `describe`, `check`, `query`, `search`,
`apply`, `capture_text` and `classifier_status`, each with its own fields, and the server writes the arguments itself, each value
bound to its option or after `--`. So no request can name another graph or option, run an extension, ask an agent or
read a secret. `init`, `ask`, `serve`, `secret`, `extensions enable` and running any extension on a graph that is elsewhere are
refused as `unsupported`, by both sides.

**What comes back** is what `grove` printed there, and the exit code is the same, so a program can't tell the difference,
but for `file` in `get`, which is left out: it names a file of the other machine.

**A capture** is a tar with `request.json` and then the file or folder, in one stream, so a large one is never held in
memory. It is unpacked in a folder of its own, with nothing outside it and no device files, given to `grove capture`, and
deleted.

**No answer isn't a refusal.** When the connection breaks after an `apply` or a `capture` was sent, it may have been done.
The message says so. An `apply` tried again with its revisions is refused if it was.

## Pages

Grove.app opens only pages of this computer, and each page's server answers only to its own address. Both stay so.
`grove remote serve` listens on 127.0.0.1, on a port for each page a device was given, and passes each request on;
`grove share` passes it to the page's server.

- The laptop's end lets in only its own pages, by the same guard as the other servers, and gives the token to nobody.
- `Host` becomes the page's own at the other end. `Origin` and `Referer` are dropped.
- Cookies are the browser's for all ports of 127.0.0.1, so the page's are renamed on the way in and out, and no other
  cookie is passed on.
- The path travels in the header `Grove-Path`.
- `share` adds `Grove-Graphs`, the names of the device's graphs. `browse` and `classify` show no other when it is there,
  and Upheap's server answers nothing when its own graph isn't among them.
  What a client sends in it is dropped. Nobody gains by setting it: it can only take away.

The port on the laptop is made from the server's and the page's name, so an open page survives a restart; when it is taken, the next
free one is used, and the one in use is in `~/.local/state/typed-graph/remote/pages.json`.

**Names.** A page elsewhere is `classify@home`. `grove classify@home url` and `open` work as for any extension, and
`grove extensions` lists it, with `server`, so the app shows it in its menu, in its window and in Settings, without a
switch: it is turned on where it is. It can be muted here.

**When the other machine can't be reached,** its extensions stay listed, as they last were, as `unusable` with why.

## A phone's browser

`grove remote` can't run on a phone, so there `share` serves the pages to the browser itself: every request that isn't under
`/v1`. The browser is a device like the others, with its graphs and pages, added with `--address`.

- **Letting it in.** `grove share add --address` and `grove share link` print a link with a one-time code, good for 10
  minutes, whose hash is in `devices.json`. The link shows a page with a button, and the button spends the code, so a
  program that only looks at the link doesn't. The browser gets a new token in the cookie `__Host-grove-share` (`Secure`,
  `HttpOnly`, `SameSite=Strict`), good for 90 days, and any it had before ends. A new version or a restart of `share`
  doesn't end it, as its hash is kept. It is no token for `/v1`, and a computer's is no cookie.
- **One origin for each page.** Each page is a server and an origin of its own, as here. The port of the
  address that was asked for says which page it is, and is the port the page has here: what is in front passes all of them
  to `share`, with the `Host` as it was. So no port is configured, and nothing in front has to change when `share` does. The
  address the device was added with is Grove's own page, which shows them in frames
  ([One address](extensions-design.md#one-address)); `share` serves the same web app as `grove home`. Cookies are a host's and not a port's, so one sign-in does for all.
- **A page's own sign-in stays here.** `share` signs in with the page's one-time link, keeps the page's cookies in memory
  and adds them to what the browser asks. It does so anew when a page is opened and after a 401, since the pages forget
  their sessions when they start again. So the browser holds one secret, which one command ends.
- **Other sites.** The cookie isn't sent for them, and a request that the browser says came from another site is refused. One
  from another port of the host, or another host of the same domain, is let in only to open a page, in a tab or in a frame. Who may frame
  it, each page says for its own computer, and `share` puts the phone's address in place of that. A link
  on another website comes without the cookie, and gets a page that leads on to the same address. What writes needs the pages' own header
  too.
- **Without the cookie** there is an answer of 401 that names nothing, and the built scripts and styles of a page, which are
  the same for everyone: the frame Mermaid draws in asks for them without cookies. Only a plain file name directly in
  `/assets` counts as one, so no path leads out of it.

**Nothing a device makes outlives it.** Upheap makes no token for a request that comes through `share`, as the token would be
good after the device was taken out. A worker that is let in on a device is signed out with it.

## Notices

`grove notify` also leaves a copy of a notice in `~/.local/state/typed-graph/shared-notices/` while `[share]` is on, with
the graph it is about. A device gets it when it has that graph, or, for a notice without a graph, the page of the
extension it is from. So an extension that runs outside graphs names the graph with `--graph`, as Upheap does. A muted one is left for nobody. The service's own aren't shared. They are kept for a day, and the
last 100.

`reveal` names a file of the other machine, so it becomes `open`, in the reader, when the device has that page, and is dropped
otherwise. The laptop's `serve` hands each to `grove notify`, which takes `from`, such as `classify@home`, from the
extension `remote` alone. The first time, the laptop asks where to start, and gets what comes after.

## Upheap for workers

A worker runs Upheap's agents and isn't a device: it has no entry in `devices.json`. It uses `share`'s address with tokens
of Upheap's own ([architecture.md](../upheap/architecture.md#workers)).

- **`share` passes on** requests to `/api/v1/` that carry a worker's or a run's token, and the two with which a worker asks
  to be let in, all marked as from outside. A personal token isn't passed, so that address never takes one.
- **`/let-in-worker`** leads a browser that was let in to Upheap's page. Any other gets a page that leads to Upheap on this
  computer. The code is after the `#`, so no server or log sees it.
- **A run reads the graphs opened to workers** (`workers = true`) through `/v1/run`, with `get`, `tree`, `describe`,
  `check`, `query` and `search` alone. `share` asks Upheap at each request whether the run is live. Its `get` has the
  record's `text`, as the file is out of reach. On the worker, `GROVE_SERVER` and `GROVE_TOKEN` make `grove` ask that server
  and ignore the configuration.

The `upheap` command with a personal token doesn't go through `share`: what is in front gives Upheap's port an address of
its own.

- **A request from outside** is one that names another host than the server's own, or that has a header a proxy adds,
  such as `X-Forwarded-For`. It gets the API only, only with a token, which is checked before anything else is done for
  it. A cookie counts for nothing there, and there is no link that signs in to the web app. It needs no setting: the rule
  only takes away. A proxy that neither keeps the host nor adds such a header isn't told from this computer, which the
  guide warns of: what is asked through it still needs a token, a session or a link.
- **The tokens made on the Account page outlive a restart.** The database starts empty each time, so a worker would lose
  its token whenever the server restarts. Their hashes are in `~/.local/state/typed-graph/upheap-tokens.json`, mode 0600,
  and one that is revoked is taken out of it.
- **The web app** stays on 127.0.0.1, and on the laptop as `upheap@home`.

## Where there is no macOS

`grove secret` keeps secrets in the Keychain. Elsewhere they are files of mode 0600 in
`~/.config/typed-graph/secrets/`, a folder of mode 0700. The service is started by systemd with a unit the guide gives, and a
file whose picture only macOS can draw shows its name and size.

## When something fails

| What | Then |
| --- | --- |
| The machine is off, or there is no network | A command ends with 1 and says which server can't be reached. The app keeps the capture and offers to try again |
| It is asleep, or the connection hangs | The same: a command waits two minutes, and a page or a capture one minute after all was sent |
| An extension there is slow to say how it stands | The extensions are listed without it |
| The token was taken back | 3, `not_allowed`, with what to run |
| The graph isn't given to the device, or is gone | 4, `not_found`: the two aren't told apart |
| One side is older | `share` refuses a command it doesn't know as `unsupported`; an `api` other than 1 is refused by the client |
| The proxy answers in place of `share` | "what answers at … isn't grove share" |

## Stages

- [x] 1. Commands and capture: `share` with devices, `remote add`, `grove --graph home:Life …`.
- [x] 2. Pages, and extensions elsewhere in `grove extensions`.
- [x] 3. Notices.
- [x] 4. Grove.app: graphs and pages elsewhere in the bar, the menu and Settings.
- [x] 5. Upheap for a worker elsewhere, secrets without a Keychain.
- [x] 6. The pages in a phone's browser.

Each works without the next. The way back is to delete the entries: nothing a graph holds changes.

## Later

- A queue on the laptop for captures made without a connection, sent by themselves.
- Asking the graph's agent, and running an extension's other commands, from elsewhere.
- An app for the phone, over the same API, with notifications and captures.
