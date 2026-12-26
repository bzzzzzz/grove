# Using your graphs from another computer

Your graphs can live on a computer that is always on, and you work with them from a laptop: `grove`, Grove.app's bar and
menu, the reader, the review and notifications all work as if the graph were there. The files stay where they are.

For a phone or a tablet, which open only the pages, see [below](#from-a-phone). Between computers there are two sides: `grove share` on the computer with the graphs (called `home` here), and `grove remote` on the laptop.
Both come with Grove.app. Without it, `cargo install --path crates/remote` installs them.

## 1. On the computer with the graphs

Turn sharing on, and keep the service running:

```sh
grove extensions enable share
grove serve on
```

This listens on `127.0.0.1:4873`, for this computer only. Give it an address with HTTPS, in one of these ways:

- **Tailscale**, when both computers can run it. Only your own devices reach it:

  ```sh
  tailscale serve --bg 4873
  ```

  It prints the address, such as `https://home.example.ts.net`.
- **A proxy with a domain**, when the computer can be reached from outside. With Caddy, this is the whole configuration:

  ```
  graphs.example.com {
      reverse_proxy 127.0.0.1:4873
  }
  ```
- **An outbound tunnel**, such as Cloudflare Tunnel, when nothing can reach the computer. Point it at
  `http://127.0.0.1:4873`. Whoever runs the tunnel can read what passes through it.

With a proxy or a tunnel the address is open to anyone, and only the token keeps them out. Don't put a password page of its
own in front: `grove remote` can't fill it in. Let a request take at least two minutes, and allow large uploads if you
capture large files.

Then let the laptop in, with what it may use:

```sh
grove share add laptop --graph Life --page browse --page classify
```

It prints a token, once. Nothing is given unless you name it:

- `--graph` is a graph it may read and change, by the name `grove graphs` shows.
- `--page` is an extension whose page it may open: the reader (`browse`), the review (`classify`) or `upheap`. They show
  only the graphs you named. Upheap opens only when the graph with its tasks is one of them, so add that graph to the
  configuration there, under `[[graphs]]`, and give both: `--graph Tasks --page upheap`.

A graph whose `allow` in the configuration doesn't name `share` can't be shared at all. That is how to keep one at home for
good.

`grove share list` shows the devices. `grove share remove laptop` takes the token back at once, which is what to do when
the laptop is lost. To give a device something else, remove it and add it again.

## 2. On the laptop

```sh
grove remote add home https://home.example.ts.net
```

Paste the token when it asks. It is kept in the Keychain. The graphs are added to your configuration, and `grove graphs`
lists them:

```sh
grove --graph Life tree              # when no graph here has the name
grove --graph home:Life tree         # always
```

The pages and notifications need the service here too (`grove serve on`). Then the menu of Grove.app has "Reader (home)" and
"Classifier (home)", and `grove browse@home open` opens the reader in the browser. Mute the notifications of one with
`grove extensions mute classify@home`, or in Settings.

`grove remote remove home` forgets the computer, its token and its graphs. Nothing changes there.

## From a phone

A phone or a tablet opens the reader, the review and Upheap in its own browser. It needs nothing but Tailscale, or another
way to reach `home`.

1. On `home`, turn sharing on as in [step 1](#1-on-the-computer-with-the-graphs), and find the address of `home`: with
   Tailscale, `tailscale serve --bg 4873` prints it.
2. Let the phone in, with that address and what it may use:

   ```sh
   grove share add phone --address https://home.example.ts.net --graph Life --page browse --page classify --page upheap
   ```

   It prints a link, its QR code, and the commands that give each page its port. Run those once. They are, with the usual
   ports:

   ```sh
   tailscale serve --bg --https=443 4873
   tailscale serve --bg --https=4871 4873
   tailscale serve --bg --https=4872 4873
   tailscale serve --bg --https=4870 4873
   ```

3. Scan the code with the phone's camera and press "Let this browser in". You get [one page](home.md) with a bar on top that
   switches between the reader, the review and Upheap.
4. To have it as an app, choose Share in Safari, then Add to Home Screen. One icon is enough for all of them.

The link works once, within 10 minutes, and lets in whoever opens it. The phone is let in for 90 days, and
`grove share link phone` prints a new link after that, or when the first was too old. `grove share remove phone` keeps it out
at once, which is what to do when it is lost. Both sign out the [workers](upheap/workers.md) that were let in from it. `grove share list` says which devices are let in.

- `grove share remove` is the only way out: signing out in Upheap lasts until the page is opened again.
- A token for Upheap can't be made on the phone, nor on a laptop through `grove remote`: it would be good after the device
  was removed. Make it on `home`.
- Only that browser is let in, and on an iPhone the pages added from it to the home screen. Another browser on the phone
  needs to be let in by itself, as a device with a name of its own.
- With a proxy in place of Tailscale, each of those ports has to lead to `127.0.0.1:4873` with HTTPS, under one host, and the
  proxy must pass on the `Host` it was asked for, with its port.
- Tailscale's HTTPS puts the computer's name in the public logs of certificates, as every certificate does.
- There are no notifications. For those there is [the Telegram bot](grove.md).

## What works, and what doesn't

- Reading, searching, `apply` and `capture` work, with the same answers.
- The classifier, its agent and every other extension run where the graph is. Turn them on and set them up there. So
  `grove ask`, `grove classify run` and `grove extensions enable` are refused for a graph elsewhere, and extensions on the
  laptop, such as the Telegram bot, can't use it.
- You can't open the files in Finder or Obsidian: they aren't on the laptop. A notification that leads to a file opens
  it in the reader.
- Without a connection nothing works on those graphs. Grove.app keeps a capture that couldn't be sent, and offers to try
  again.

## When something is wrong

| It says | Then |
| --- | --- |
| home can't be reached | The computer or what is in front of it is off, or this one has no network |
| what answers at … isn't grove share | The address is of something else, or a sign-in page is in front of it |
| home doesn't let this computer in | The token was taken back: add the device there again, and run `grove remote add` here |
| there is no graph … for this device | It wasn't given, its folder is gone, or its `allow` doesn't name `share` |
| This browser isn't let in | Its 90 days are over, or it was removed: `grove share link` on `home` |
| sharing is off on this computer | No link would work until it is on: `grove extensions enable share` on `home` |
| A white page, or none, on the phone | Nothing answers on `home`: see that `share` runs there, with `grove extensions`, and that Tailscale is connected on the phone |
| There is no page for this device at this address | It wasn't given, or it isn't running on `home` |
| It may have been done all the same | The connection broke after a change was sent. Look before you do it again |

`grove remote status` says how each computer stands.

## A worker on a third machine

A machine that runs agents (`upheap work run`) needs Upheap and nothing of your graphs, so it isn't a device here and
doesn't use `grove remote`. It uses the same address, `https://home.example.ts.net`, and you let it in from Upheap:
[workers.md](upheap/workers.md). To open a graph to its agents, for reading only, give its entry on `home` a line
`workers = true`.

## Upheap's own address

For the `upheap` command on a machine that isn't yours to add, with a [personal token](upheap/tokens.md), give Upheap's port
an address too, for example at another port of Tailscale:

```sh
tailscale serve --bg --https=8443 4870
```

Another proxy or tunnel must pass on the `Host` it was asked for, or add `X-Forwarded-For`: that is how Upheap knows that a
request comes from outside. A plain `proxy_pass` in nginx does neither, so add `proxy_set_header Host $host;`.

Through it there is only Upheap's API, and only with a token. Make one on Upheap's Account page, and on the machine set:

```sh
UPHEAP_SERVER=https://home.example.ts.net:8443
UPHEAP_TOKEN=uph_...
```

## A computer without macOS

The computer with the graphs can run Linux. This isn't tried yet. Two things differ:

- `grove serve on` uses macOS's launchd. With systemd, put this in `~/.config/systemd/user/grove.service`:

  ```ini
  [Service]
  ExecStart=%h/.cargo/bin/grove serve
  Restart=always

  [Install]
  WantedBy=default.target
  ```

  Then run `systemctl --user enable --now grove`, and `loginctl enable-linger` so that it runs when you aren't signed in.
- There is no Keychain, so secrets are files in `~/.config/typed-graph/secrets/`, which only your account can read.
