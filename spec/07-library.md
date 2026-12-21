# 7. Standard library and tools

The prelude ([05-vocabulary.md](05-vocabulary.md)) is always there. The standard library's modules are used like any other module (§2.6), with `use`; they come with HUCO, so they need no package. The tools in the second half of this chapter come with the `huco` command.

## 7.1 `use json`

JSON values are a choice type:

```
a Json is one of:
    a JsonNull
    a JsonBoolean with truth (Boolean)
    a JsonNumber with amount (Decimal)
    a JsonText with words (Text)
    a JsonList with entries (list of Json)
    a JsonObject with members (map from Text to Json)
```

| Phrase | Kind | Meaning |
|---|---|---|
| `json from t (Text)` | value → Json | reads JSON text of up to 4 MiB; fails with the place it went wrong if it isn't JSON. Objects keep their members' order. |
| `json text of x (any T)` | value → Text | writes any value as compact JSON (below) |
| `member name (Text) of j (Json)` | value → Json | a member of an object; `JsonNull` if `j` has no such member or isn't an object |
| `text of json j (Json)` | value → Text | fails unless `j` is text |
| `number of json j (Json)` | value → Decimal | fails unless `j` is a number |
| `entries of json j (Json)` | value → list of Json | fails unless `j` is a list |
| `j (Json) is null` | predicate | |

Taking JSON apart is ordinary HUCO: `depending on j:` with `JsonObject with members m:` and the rest, or the phrases above, which are written in HUCO (`compiler/src/stdlib/json.huco`).

`json text of` writes:

| HUCO value | JSON |
|---|---|
| a `Json` | itself |
| Integer, Decimal, Single | a number; a Decimal that isn't finite becomes `null` |
| Text, Boolean | a string, `true` or `false` |
| `nothing` | `null` |
| list, set | an array |
| map | an object; keys are written as text |
| record | an object of its fields, in their order |
| choice option | an object whose first member is `"kind"`, the option's name, then its fields |

## 7.2 `use web`

A small HTTP/1.1 server and client. The program takes requests one at a time, in the order they arrive; the server reads them in the background, so a slow client holds up nobody else. Each reply closes its connection. Using these phrases, or the `json` ones, without `use web` (or `use json`) is error E0233.

```
a WebServer has:
    a port (Integer)
    a listener (Integer)

a Request has:
    a method (Text)                          -- "GET", "POST", …
    a path (Text)                            -- decoded: "/add one"
    a query (map from Text to Text)          -- ?a=1&b=two+words, decoded
    a headers (map from Text to Text)        -- names in lower case
    a body (Text)
    a connection (Integer)
```

| Phrase | Kind | Meaning |
|---|---|---|
| `web server on port p (Integer)` | value → WebServer | listens on this computer only (127.0.0.1). Port 0 takes any free port; the server's `port` says which. |
| `public web server on port p (Integer)` | value → WebServer | listens on every network the computer is on |
| `next request to s (WebServer)` | value → Request | waits for the next request |
| `reply to r (Request) with t (Text)` | statement | `200 OK`, plain text |
| `reply to r (Request) with status s (Integer) and t (Text)` | statement | any status from 200 to 599, plain text (none for 204 and 304) |
| `reply to r (Request) with json of x (any T)` | statement | `200 OK`, `json text of x` as `application/json` |
| `reply to r (Request) with page t (Text)` | statement | `200 OK`, HTML |
| `contents of url u (Text)` | value → Text | an HTTP(S) GET; fails if the server answers with an error status, or takes more than 30 seconds |
| `response to posting t (Text) to url u (Text)` | value → Text | an HTTP(S) POST; the body is sent as JSON if it is JSON, as text otherwise |

Replying to a request twice fails. Requests are read with limits: 64 KiB of headers, 16 MiB of body (sent with a `Content-Length`), and 30 seconds for the whole request. A request that breaks them, or isn't HTTP/1, is answered `400 Bad Request` without reaching the program. A request left without a reply for two minutes is closed; when 1024 are waiting for replies, new ones are answered `503 Service Unavailable`. A request's path and query are decoded, so they may contain `..` or `/`: a program that serves files must check them itself.

A whole service, with its to-do list in a module of its own, is in [`examples/todo-service/`](../examples/todo-service/).

## 7.3 Projects and packages

A project is a folder with a `huco.toml`:

```toml
[package]
name = "todo-service"
version = "0.1.0"

[dependencies]
shapes = { path = "../shapes" }
charts = { git = "https://example.com/charts.git", rev = "v1.2" }
```

| Command | What it does |
|---|---|
| `huco new NAME` | makes the folder `NAME` with a `huco.toml` and a `main.huco` |
| `huco add NAME --path FOLDER` | adds a package from a folder |
| `huco add NAME --git URL [--rev REV]` | adds a package from a git repository, at a branch, tag or commit |
| `huco fetch` | clones or updates the git packages into `.huco/packages/`, and records the exact commits in `huco.lock` |

Package names use letters, digits, `-` and `_`, and must be a HUCO name to be used with `use`. Git packages come only from `https://`, `ssh://`, `git://` or `user@host:path` addresses, and git runs with hooks and file-system monitors turned off. Path packages may be anywhere, so only fetch and build projects you trust, as with any language's packages. A package's entry file is `NAME.huco` or `main.huco`. `huco fetch` runs `git`, which must be installed; once a package is in `huco.lock`, `huco fetch` checks out the commit recorded there (until its URL changes), so every checkout of a project builds the same code. `.huco/` is for fetched code only; `huco new` puts it in `.gitignore`.

## 7.4 `huco format`

`huco format FILES…` rewrites files in the one standard layout, and `huco format --check FILES…` only lists those that aren't in it (and fails if any aren't). The layout:

- four spaces per block, worked out from the blocks the indentation already shows;
- a comment on a line of its own is indented like the code after it;
- one space between words outside text in quotes, except before a comment at the end of a line, where the gap is kept (comments are often lined up);
- no spaces at line ends; at most one blank line in a row, and none at the start or end; one newline at the end;
- line endings stay `\r\n` in a file that has them, otherwise `\n`.

A file with problems isn't formatted. After formatting, the file is parsed again and must give the same syntax tree; otherwise it is left as it was. Formatting twice changes nothing.

## 7.5 `huco lsp`

`huco lsp` is a language server: an editor starts it and talks to it with the Language Server Protocol over standard input and output. It checks each open file as `huco check` would, together with the modules it uses, and offers:

| Feature | What it gives |
|---|---|
| Problems | as you type, with the same messages and codes as `huco check`; problems inside used modules are shown once, at the first `use` line |
| Hover | the type of a variable or expression, or the phrase a call matched and what it gives |
| Completion | statement words, every phrase visible from the file (with `…` for its inputs), type names and variables |
| Go to definition | where a phrase or type is defined, in this file or a module |
| Formatting | `huco format`'s layout |

For example, in VS Code with a generic LSP client extension, set the server command to `huco lsp` for `.huco` files.
