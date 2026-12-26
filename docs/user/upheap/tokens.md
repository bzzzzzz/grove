# Machines without a browser

Signing the CLI in with a personal token, where there is no keychain to keep the local server's token, or the server
is another machine's.

To run agents there, don't use such a token: a [worker](workers.md) has one of its own that can do much less.

A cloud session, a container or CI has no keychain. Make a token for it on the
web app's Account page, under Command line: **Make a token**, pick how long it lasts, and copy it, since it is shown
once. It works until it expires or you revoke it, also after the server restarts. Then give the machine the server, the token and the heap to work in, since it has no config file with a
default heap:

```sh
UPHEAP_SERVER=https://upheap.example.com UPHEAP_TOKEN=uph_... UPHEAP_HEAP=sam/tasks \
  upheap item add "Rotate the staging certs"
```

The token goes only to the server `UPHEAP_SERVER` (or the config file) names. A `--server` naming any other server
is refused with exit 2 before a request is made, so a command can't hand the token to a server it doesn't belong to.
To use a token with another server, set `UPHEAP_SERVER` to it.

A token can do anything you can, until it expires or you revoke it on the same page. When the server refuses the token, the command exits 6 and says whether it was
revoked, has expired or isn't one the server knows.

## A server on another machine

The server listens on its own machine only, so something in front has to give it an address: `tailscale serve`, a proxy
or a tunnel, as in [the guide to other machines](../remote.md#upheaps-own-address). Through that address there
is only the API, and only with a token. The web app opens on the server's own machine, through
`grove remote`, or in [a phone's browser](../remote.md#from-a-phone) that was let in.
