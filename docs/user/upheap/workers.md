# Workers on other machines

Running agents in a container, a cloud machine or a second computer: how a worker is let in, what it and its agents may
reach, and what the machine needs. For the loop itself, its flags and what a run does, see [agents.md](agents.md).

A worker is `upheap work run` on a machine that has no sign-in of yours to Upheap. It gets a token of its own, which only
takes work and reports on it. Each agent it starts gets another one, for its run alone.

## Before the first one

On the computer with your list, `home` here:

1. Turn sharing on and give it an address, as in [remote.md](../remote.md#1-on-the-computer-with-the-graphs). A worker uses
   that one address, for Upheap and for graphs. It isn't added with `grove share add`.
2. To let workers in from your phone, let its browser in with the page `upheap`
   ([remote.md](../remote.md#from-a-phone)).

On the worker's machine: `upheap`, Claude Code or GitHub Copilot CLI, and `gh`, each signed in as you. `grove` too, with
`grove-remote` beside it, if agents are to read [graphs](#graphs).

## Start one

```sh
UPHEAP_SERVER=https://home.example.ts.net upheap work run --tool claude --root ~/agent-runs
```

It checks the sign-ins of the machine, then shows a link and a code:

```
GitHub: signed in as ada.  Claude: signed in.
To let this worker in, open  https://home.example.ts.net/let-in-worker#KTRW-4821
or in Upheap open Agents, press Let a worker in, and type  KTRW-4821
```

Open the link on your phone or your computer, or type the code. The page says what the worker is called, when it asked and
which heaps it takes work from. Press **Let in** only when you just started it: the link by itself lets nobody in. The
worker goes on within a few seconds. A code lasts ten minutes, and the worker shows a new one after that.

- **Its name** is the machine's host name, or what `--name` says. The name keeps its heaps: a worker that was here before
  has those it had, and a new one takes from your Default heaps. Change them on the Agents page, not on the worker, which
  can't pick its own.
- **One worker for each name.** Letting in a second one signs the first out, and the page says so before you do.

## How long it lasts

The token is only in the worker's memory, so you let it in again each time it starts. While it runs it stays let in, for
months if need be, also when `home` restarts or is off for a while: the worker waits and goes on.

It is signed out when you stop it with Ctrl-C, when you press **Sign out** on the Agents page, when it wasn't heard from for
7 days, or when the phone or laptop you let it in from is taken out with `grove share remove`. Letting that phone in anew with
`grove share link` counts as taking it out. A worker that is signed out while an agent works stops the agent and exits 6.

## One that starts with nobody there

A container that restarts by itself can't wait for you. On `home`, open Agents, press **Make a token**, name the worker and
pick how long the token lasts. It is shown once. Give it to the container as a secret:

```sh
UPHEAP_SERVER=https://home.example.ts.net UPHEAP_TOKEN=upw_... upheap work run --tool claude --root /work
```

- Make it on `home` itself: a phone or a laptop can't make tokens.
- On Linux the worker hides the token from the agents it starts. For that, `upheap` has to be the container's own command,
  or be started with `exec`: a shell above it would still hold the token, and the worker then refuses to start.
- On a Mac every program can read the environment of the others, so such a token is refused there. Use the code.
- It ends on its date, or with Sign out.

A personal token (`uph_...`) isn't taken at this address, as it can do anything you can.

## What an agent may do

Its token stops working when its run ends. Until then it may:

| On | It may |
| --- | --- |
| Its own item, and what it makes from it | Read and write, [as any run](agents.md#what-a-run-may-do) |
| Other items in reach | Read, and comment on up to 5 of them |
| The contexts and links of its heap and those above | Read, and [suggest a change](agents.md#changes-agents-suggest) |
| Graphs you opened to workers | Read |
| GitHub | All that the `gh` of that machine may, as you |

*In reach* are the heap of its item, every heap above it, the heaps beside it, and all heaps under those:

```
Tasks                 yes: above
├─ Family             no: beside a heap above
│  └─ Presents        no
└─ Work               yes: above
   ├─ Website         the item is here
   │  └─ Launch       yes: under it
   └─ Tools           yes: beside it
      └─ CLI          yes: under one beside it
```

What is out of reach doesn't exist for it, except that a link name (`team/heap`) in use there can't be taken by a heap
that it makes, which tells it that the name is in use. A heap at the top of the list has every other top heap beside it, so an agent
there reads **the whole list**, and the page that lets a worker in warns of that. To keep heaps from a worker, let it take
work from heaps a level deeper.

This holds for what goes through Upheap. On the worker's machine the agent is a program of yours like any other: with
`--root` it can run any command, read every file and use every sign-in there. So use a machine or a container that holds
nothing else.

## GitHub

Agents use the `gh` of the machine, or `GH_TOKEN`, so what they do is done as you. You can't approve a pull request that is
your own, so where a rule asks for an approval somebody else has to give it. A classic token or `gh auth login` does all
that is needed. A fine-grained token limits agents to the repositories you pick, but it can't read checks, so a
pull request that an agent watches doesn't come back to it when a check fails.

When `gh` or the agent's tool is signed out, the worker takes no more work, and the Agents page says which. It goes on by
itself once you sign in again on the machine.

## Graphs

Agents of workers see no graph until you say so in the configuration on `home`, for each:

```toml
[[graphs]]
root = "~/Documents/Recipes"
workers = true
```

They can read all of that graph with `grove`, during their run, and change nothing in it. Open only what may be read by
the model that the agent uses, and by whoever can steer it. A graph with `models = "local"` can't be opened, nor one whose
`allow` leaves out `share`.

## When something is wrong

| It says | Then |
| --- | --- |
| this machine isn't signed in to … | Sign in there, with the command it names, and start it again |
| No worker waits with this code | The code is older than ten minutes, or mistyped: use the one the worker shows now |
| the server is busy | Five workers wait to be let in already: let them in, or try again in ten minutes |
| this worker was signed out | You signed it out, or another of its name was let in: start it again |
| Agents says that it runs another version | It works as long as the two understand each other. Update `upheap` there and start it again |
