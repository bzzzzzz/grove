# Upheap's docs

Who each folder is for, what each doc holds, and when to update it. The rules the docs follow are in
[CLAUDE.md](../../../upheap/CLAUDE.md#docs).

| Folder                  | For                                                              | Start at                          |
| ----------------------- | ---------------------------------------------------------------- | --------------------------------- |
| [user/](../../user/upheap/README.md) | Someone using Upheap from the command line, alone or with agents | The guide, which links every page |
| `dev/upheap/`           | Someone changing Upheap's code                                   | The table below                   |

| Doc                                                        | What it holds                                                                                                                                                                                                                                                   | Update it when                                                                               |
| ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| [engineering-principles.md](engineering-principles.md) | How we write code: the shared rules from the maintainer's engineering base, and this project's own. Must follow                                                                                                                                                 | A rule changes, code and a rule disagree and the rule was the wrong one, or the base changes |
| [product.md](product.md)                               | What the product does and why: distribution, accounts, teams, heaps, items and their kinds, questions, working with agents, review, ranking, the list, tags, what's never deleted, the audit log. The core commitments, built or not                            | A promise to a user changes, not when the code catches up with it                            |
| [architecture.md](architecture.md)                     | How it's built and why: principles, stack, data model conventions, handles, ranking, API conventions, authentication, access control and held items, the audit log, configuration, the CLI, testing. Mechanisms and reasons, never lists of what the code holds | A mechanism or a reason changes                                                              |
| [decisions.md](decisions.md)                           | The few choices that are costly to reverse: context, decision, what it replaced, consequences                                                                                                                                                                   | A choice passes its bar, or one is superseded. Append; don't rewrite                         |
| [ux.md](ux.md)                                         | The web app's agreed design: principles, core flows, toolkit, layout at each width, each screen's behaviour, the rules that settle questions, and why. Not the copy, sizes, routes or keys the code holds                                                       | A principle, a layout or a behaviour changes                                                 |
| [upheap/web/e2e/CLAUDE.md](../../../upheap/web/e2e/CLAUDE.md)               | The rules the Playwright tests follow so they don't race the app: what to wait for after a save, what not to assert, how to reproduce a flake                                                                                                                   | A flake teaches a rule, or the tests' setup changes                                          |

Designs of unbuilt work are in [../work/](../work/README.md), with the repository's others, and its tracker. Everything
here is permanent.
