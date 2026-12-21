# Security

## Reporting a vulnerability

Please report security problems privately, through GitHub: on this repository's **Security** tab, choose **Report a vulnerability**. Don't open a public issue for them.

Include what you found, how to reproduce it, and what an attacker could do with it. You'll get an answer within a week. Fixes go into the next release, and the report is credited in the changelog unless you'd rather it wasn't.

## Supported versions

HUCO is in alpha: only the latest release gets security fixes.

## What HUCO protects against, and what it doesn't

- **Programs from the network.** The `web` module's server reads requests from anyone who can reach it. It limits request size and time, reads each connection separately so a slow client can't stall the rest, and answers malformed requests itself. A request's decoded path may contain `..`: programs that serve files must check paths themselves. The server has no HTTPS; put it behind a proxy for that. `web server on port` listens on this computer only; `public web server on port` on every network.
- **Packages.** `huco fetch` clones git packages over `https://`, `ssh://` or `git://` only, with git hooks and file-system monitors turned off, and pins them in `huco.lock`. A package is code you choose to run, like in any language: fetch and build only projects and packages you trust.
- **HUCO programs themselves** run with your permissions: they can read and write files, and use the network. Run programs you don't trust the way you'd run any program you don't trust.
