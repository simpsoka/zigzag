# ZigZag for coding agents

ZigZag is a machine embroidery editor written in Rust. It turns artwork
(SVG, images, text) into stitches and writes machine files (PES, DST, EXP,
JEF, VP3), or sends them straight to a machine. It runs as a desktop studio
(Mac, Windows, Linux), as a command-line tool, in the browser (WebAssembly)
and on iPad. Agents can also drive the studio through its built-in MCP
server.

This file is the starting point. Read it first, then the guide that fits
the task:

- [docs/agents/coding.md](docs/agents/coding.md): how to change the code,
  test it and send a pull request.
- [docs/agents/ui-design.md](docs/agents/ui-design.md): how the window
  looks and behaves, for any change people will see.
- [docs/agents/philosophy.md](docs/agents/philosophy.md): what ZigZag is for
  and the choices that follow from it.
- [docs/agents/commits-and-releases.md](docs/agents/commits-and-releases.md):
  conventional commits, a clean branch history, version numbers and the
  changelog.
- [po/README.md](po/README.md): marking interface text for translation.

Skills for specific tasks are in [`.agents/skills/`](.agents/skills/):

- `natural-writing`: writing prose, docs, commit messages, comments and
  code without the habits that mark text as machine-written.
- `translate-ui-text`: after adding or changing interface text, updating
  the translations so the tests pass.

## Build and test

```sh
cargo build --release                       # CLI (zigzag) and MCP bridge (zigzag-mcp)
cargo build --release --features gui,ble    # + the studio (zigzag-studio) and Bluetooth
cargo build --profile trial                 # as fast as release, rebuilds in seconds
cargo test                                  # the engine's tests
cargo test --features gui                   # also the studio's tests (UI, MCP, agents)
cargo test --features gui <name>            # only the tests whose name contains <name>
```

Linux needs the X11/Wayland and OpenGL development libraries for `gui`.
The studio's tests drive the real window with `egui_kittest`; they need no
display.

## Where things are

The code is in three layers, each building on the one before:

- **The engine** (`src/`, outside `editor/` and `studio/`): a library that
  imports artwork, turns it into stitches (`src/stitch/`), plans the sewing
  order, and reads and writes machine files (`src/formats/`). It builds
  with no window and for WebAssembly.
- **The editor** (`src/editor/`, `editor` feature): a document being
  edited, with its tools, selection and undo, still without a window. The
  tools agents call over MCP live here too.
- **The studio** (`src/studio/`, `gui` feature): the window, drawn with
  egui, and the MCP server.

Around the code: `po/` holds the translations, `docs/` explains file
formats and features, `wasm/` packages the engine for JavaScript,
`vendor/` holds code taken from other projects, `tools/` holds development
tools, and `packaging/` holds what builds the apps and installers.

Each module starts with a `//!` comment that says what it's for; read it
before changing the module. The README's **Development** section names the
main files, and its **Stitch types** and **Agents (MCP)** sections say what
each stitch type and each MCP tool does.

## Rules that matter most

- Keep a change small and about one thing. Read the code around it first
  and do it the way that code does.
- Don't run `cargo fmt` over the repository: the code isn't formatted by
  rustfmt, and doing so rewrites thousands of lines. Match the layout of the
  file you're in.
- Every change that alters behaviour gets a test, next to the code
  (`#[cfg(test)] mod tests`).
- Text people see in the window goes through `tr()` (see
  [po/README.md](po/README.md)), then every language gets it
  (`translate-ui-text` skill). What agents, the command line and files see
  stays English.
- A new tool or stitch type doesn't build until `src/studio/glossary.rs`
  describes it. A new or changed MCP tool goes in the README's **Agents
  (MCP)** list.
- Commit messages follow Conventional Commits (`feat(satin): …`), and a
  pull request holds only the finished change: no commits that add
  something and later take it out again. The changelog is built from those
  commits, so don't edit `CHANGELOG.md` by hand.
- Don't add a dependency without a good reason. When one changes, run
  `packaging/licenses/generate.sh` for `THIRD-PARTY-NOTICES.md`.
- Never commit signing keys, certificates or `.env` files.
