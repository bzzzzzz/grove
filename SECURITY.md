# Security

## Reporting a hole

Report it privately with **Report a vulnerability** on this repository's
[Security page](https://github.com/bzzzzzz/grove/security), not in an issue. Say what an attacker can do and how to see it
happen. This is one person's project, so there is no promised time for an answer. Only the newest commit on `main` gets
fixes.

## What is protected

- **The local servers** (the reader, the review, Upheap and `grove share`) listen on `127.0.0.1` only. The reader, the
  review and `grove remote` refuse requests that come from other web pages.
- **A graph on another computer** is reached only through `grove share`, with a token for each device, limited to the graphs
  and pages it was given, and taken back with one command. The server keeps a hash of the token.
- **Upheap, asked from outside,** answers only its API, and only with a token.
- **Secrets** are in the macOS Keychain. On other systems they are files that only your account can read.
- **Logs** hold no content of a graph.

## What isn't

- **Programs that run as you.** `allow` and `models` in the configuration stop mistakes, not a program that means harm: it
  can read the files itself. That goes for an agent with a shell too.
- **HTTPS.** `grove share` speaks plain HTTP on `127.0.0.1`. What you put in front, such as Tailscale, a proxy or a tunnel,
  gives it HTTPS, and whoever runs a tunnel can read what passes. `grove remote` refuses an address without HTTPS.
- **What a model is told.** With a hosted model, the files it classifies and the names around them go to its provider. A
  file's text may also try to steer it, so look over what it filed.
- **A stolen device token,** until you run `grove share remove`. It can do all that the device could.
