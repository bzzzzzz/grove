# One place for all pages

`grove home` puts the pages of all extensions, such as the reader, the review and Upheap, under one address, with a bar on
top to switch between them. So one browser tab, one window or one icon on a phone is enough.

```sh
grove extensions enable home
grove home open                       # what was open last
grove home open --path /browse/g/Life # a page, and a path of it
```

The service has to be on (`grove serve on`). The page is at `http://127.0.0.1:4874/`, which you can bookmark: the browser
that opened it with `grove home open` is let in for 90 days. Another port goes in `~/.config/typed-graph/config.toml`:

```toml
[home]
port = 4874
```

After changing it, run `grove serve stop` and `grove serve start`, as the other pages have to know it too.

- **Which pages there are.** Every extension that is on and has a page is in the bar, also one you turn on later, and
  those of [another computer](remote.md), as `classify@home`.
- **Switching** leaves a page as it is: how far you scrolled and what is half written are there when you come back.
- **The address** follows you: `/browse/g/Life/Projects` is `/g/Life/Projects` in the reader. Back, reloading and
  bookmarks work, and ⌘-click on a name in the bar opens that page in a tab of its own.
- **The theme** is one for all: the button at the right goes from the device's to light and to dark. One picked inside a page
  holds for all too.

**Grove.app** opens everything in one window with this bar while `home` is on. Its menu and a click on a notification lead to
the right page there. While it is off, each page has a window of its own.

**On a phone** the address you gave it is this page, with nothing to turn on: see [From a phone](remote.md#from-a-phone).

The pages' own addresses, such as `http://127.0.0.1:4871/`, go on working.

## When something is wrong

| What you see | What to do |
|---|---|
| "This browser isn't let in" | Run `grove home open`, or open it from Grove's menu |
| A page "can't be opened" | It says why. `grove extensions` tells how each one stands; then press "Try again" |
| A page stays empty | It was made by an older version: run `grove serve stop` and `grove serve start` after an update |
| A page isn't in the bar | It is off: `grove extensions enable <name>` |
