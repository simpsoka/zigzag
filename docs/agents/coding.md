# Coding guidelines for agents

How to change ZigZag's code so the change fits in and is easy to review.
Start with [AGENTS.md](../../AGENTS.md) for the map of the repository.

## Before you change anything

- Find the code that does the nearest thing today and read it whole.
  Most features have a sibling: a new stitch type has the other stitch
  types in `src/stitch/`, a new panel row has the rows beside it in
  `src/studio/dock.rs`. Copy its shape.
- Read the module's opening `//!` comment. Many say what the module must
  keep true (the glossary and the guide, for example, are checked against
  the window by tests).
- Search for every place a thing is listed before adding to it. A new
  stitch type, for example, touches `params::Kind`, the planner, the
  glossary, the Stitch panel, the MCP tool schema and the README's
  **Stitch types** table.

## Writing the code

- Keep it simple. Solve the problem in front of you; don't add options,
  layers or generality nobody asked for.
- One change per pull request. A refactor that a feature needs goes in its
  own commit, before the feature.
- Match the file's layout. The repository isn't formatted by rustfmt, so
  never run `cargo fmt` on it: format only the lines you write, the way the
  lines around them are written.
- Name things in the words an embroiderer uses (`satin`, `underlay`,
  `trim`, `hoop`), as the rest of the code does.
- Comments say why, not what. A module starts with a `//!` comment that
  says what it is for. Write comments in plain sentences, like the ones
  already there.
- Every public item (`pub` function, method, struct, enum, trait, field
  and constant) gets a `///` doc comment: what it is or does, what each
  parameter means (with its unit), what it returns, and when it fails or
  panics. Add an example where the use isn't obvious. Give items you add
  or change a doc comment, even where the code around them has none.
- No `unwrap()` on anything a user's file or a machine can make fail:
  return an error with `anyhow` and say what went wrong in words.
- Lengths are millimetres unless the name says otherwise.
- Code under `src/studio/` builds only with the `gui` feature, and
  `src/editor/` only with `editor`. The engine (everything else in `src/`)
  must build without either, and for WebAssembly (`wasm/`).

## SOLID

Follow the SOLID principles, in Rust's terms. They serve the rule above
to keep it simple: apply them to the code you're writing, and don't
restructure working code around them unasked.

- **Single responsibility:** a module, type or function does one thing,
  and has one reason to change. Stitch generation doesn't know about the
  window; a file writer doesn't plan stitches. If describing a function
  needs "and", split it.
- **Open/closed:** add behaviour by adding code, not by editing what
  works. A new stitch type is a new variant and a new module in
  `src/stitch/`, with the planner calling it like the others, not a
  special case threaded through existing ones.
- **Liskov substitution:** every implementation of a trait keeps the
  promises the trait's docs make: it accepts the same input, returns the
  same kind of result and fails in the same way, so a caller never has to
  check which implementation it was given.
- **Interface segregation:** keep traits small and specific. A caller
  that only reads shouldn't have to implement writing. Prefer several
  small traits to one large one.
- **Dependency inversion:** the engine depends on data and traits, not on
  the window, the network or the file system. Pass in what a function
  needs (paths, settings, a writer) rather than reaching for it, so it can
  be tested and built for WebAssembly.

## Things that must stay in step

| When you change | Also change |
|---|---|
| Text shown in the window | mark it with `tr()`; update the translations (skill `translate-ui-text`) |
| A tool in the tool strip or a stitch type | `src/studio/glossary.rs` (the build fails until it's there), then `UPDATE_GLOSSARY=1 cargo test --features gui glossary` for `docs/glossary.json` |
| A menu command, panel or panel row an agent might explain | `src/studio/guide.rs` if the guide names it |
| An MCP tool or its arguments | the tool's schema in `src/studio/tools.rs` or `src/editor/tools/agent.rs`, and the README's **Agents (MCP)** list |
| A command-line option | the README's **CLI** section |
| A machine profile | `src/machine/profiles.json`; say in the pull request whether it was tested on the machine |
| A dependency | `packaging/licenses/generate.sh`, for `THIRD-PARTY-NOTICES.md` |
| A file format reader or writer | a test that reads back what was written |

Don't edit `CHANGELOG.md`, `packaging/releases/` or the version in
`Cargo.toml`: they're made at release time, the changelog from the commit
messages ([commits-and-releases.md](commits-and-releases.md)).

## Testing

- Add a test for what you changed, next to the code in a
  `#[cfg(test)] mod tests`. Test what a person would notice: the stitches
  that come out, the file that's written, what the window shows.
- Studio tests use `egui_kittest` to click and type into the real window,
  and run without a display.
- Run the tests close to your change while you work, for example
  `cargo test --features gui satin`. Before you push, run `cargo test` and
  `cargo test --features gui` in full.
- For satin lettering, `tools/census/try.sh` shows whether a change makes
  letters across many fonts better or worse. Use it for any change to
  `src/stitch/cat.rs`, `columns.rs` or `satin.rs`.
- Embroidery has to sew. If a change alters stitches or a machine file,
  say in the pull request whether it was sewn on a real machine, and which.

## Commits and pull requests

- Commit messages follow Conventional Commits, and a branch holds only
  the finished change: see [commits-and-releases.md](commits-and-releases.md).
- For anything larger than a fix, an issue first lets the approach be
  agreed before the work.
- A pull request says what it changes, how it was tested, and what it
  doesn't do yet. Add screenshots for anything you can see.
