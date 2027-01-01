# Working on ZigZag

ZigZag is for everyone who embroiders, from beginners to professionals. It
should be easy enough for someone's first design, and powerful enough for any
professional workflow.

This file covers what the code won't tell you: how we decide things, and what
trips people up. For setup, see [Development](docs/development.md). For sending
a change, see [Contributing](CONTRIBUTING.md).

## How we decide

- **Simple by default, powerful in depth.** Every feature should be easy to
  use with sensible defaults that produce excellent results. People who want
  more control should be able to dig deeper and adjust the details. Reveal
  complexity progressively, keeping everyday tasks simple while making
  advanced functionality discoverable. Simplify the interface without
  sacrificing capability.
- **Speed is a feature.** Consider performance from the start of every
  feature. Drawing, editing, moving around the canvas and changing settings
  should feel immediate, even on large designs. Keep the editor responsive
  while expensive work runs in the background. Treat slowdowns as
  regressions.
- **Question the workflow.** Start with what the person wants to make.
  Ask what each step does for them. If the only reason for a step is
  “that's how it's always been done,” try leaving it out.
- **Add power without adding clutter.** Try the task with today's tools.
  If it's already easy, we can pass on the request. If it's awkward, try a
  better default, a clearer label or a simpler gesture before adding a tool,
  panel or setting.
- **Make it general.** Look for the rule behind a problem with one machine,
  font or design. Apply it automatically when there's a good answer. Give
  people a choice when the right answer depends on what they're making.
- **Learn from familiar tools.** Look to Illustrator and
  [VectorCraft](https://github.com/storytold/vectorcraft) for drawing and
  editing, and Wilcom and Hatch for sewing. Understand why they work the way
  they do. Preserve familiar names and conventions where they help people,
  and look for opportunities to simplify or rethink the experience.
  Record ports in [vendor/UPSTREAM.md](vendor/UPSTREAM.md) in the same change.
- **AI can change the workflow.** The same goal may call for entirely
  different steps. Someone working by hand might reroute one visible
  connector at a time. An agent could find all the visible connectors in
  the design and show the proposed fixes together. The person chooses
  which to apply and can undo them.
- **Keep both ways open.** People should be able to design without an agent.
  Every action a person can take in the interface should also be available
  to an agent with the right permissions. Keep required confirmations and
  let the teacher show how to perform each action by hand.

## The interface

- Don't put explanatory sentences under controls. Use a clear label, and a
  hover tip if it needs one. A control has one tip at most, and it doesn't
  explain defaults or how to reset.
- Show the main choice first. Detailed settings go in the panel's advanced rows
  or a menu, where a professional can find them and a beginner can ignore them.
  The toolbar is for things people reach for constantly.
- Show secondary controls when they're useful, such as on hover or selection.
  For a slider with a default, use `theme::slider_home` instead of adding a
  reset button.
- Say each thing once. In a list, put what the rows share in one header.
- Keep a value next to the control that changes it. Show and accept lengths
  in the person's chosen units using `src/studio/units.rs`. Changing display
  units must leave the design unchanged.
- Keep things still. Panels shouldn't change height, jump or flicker as the
  selection changes, and nothing should move without a reason.
- Reuse the colors and controls in `src/studio/theme.rs`. Extend a shared
  control before building another version for one panel.
- Give the same action the same name, icon and behavior wherever it appears.
- Use the established spacing, padding, margins and control heights. Match
  the gaps between rows and between groups across panels.
- Line up labels, fields, sliders, toggles and buttons in consistent columns.
  Check the vertical alignment of text, icons and controls within each row.
- Reuse icons from `src/editor/icon.rs`. Match the apparent height, width,
  stroke weight and visual density of neighboring icons. Compare them side
  by side at their actual size. Different shapes may need slightly different
  dimensions to look the same size.
- In the menus, Object is for the shape and where it sits, and Stitch is for how
  it's sewn. Menu items have no icons.
- Keep icon rows, control labels, tabs and button text on one line. Let
  buttons grow to fit where there's room. If text would wrap, overlap or
  push other controls out of place, truncate it with an ellipsis (…).
  Show the full text on hover. Notes and longer explanations can wrap.
- Try the change in the running app in light and dark, in the compact layout
  and in a narrow panel. Check that larger text and longer translations
  preserve the layout. Show a focused screenshot for a new interaction.
- Keep capabilities consistent across desktop, web, iOS and Android. Follow
  each platform's conventions. When shared behavior changes, flag any gaps
  in the other apps.

## Stitches

What matters is how it sews, not only how it looks on screen.

- **Existing designs keep sewing the same.** A new option starts at whatever
  matches today's stitches. If the point of the change is to alter them, say so.
- **Write rules about shapes, not about one example.** Base a fix on a known
  technique, and check it on shapes you didn't tune it for. If you need a second
  rule to repair the first, rethink the first.
- **Favor clean stitching slightly over fewer trims.** Never save a trim by
  leaving thread in plain sight.
- **Try the shapes that break things:** bars under 2 mm wide, rings and shapes
  with holes, tight curves, lines that cross themselves, large fills, and
  several objects with **Group threads** on.
- **Test the shape, not its bounding box.** Two boxes can touch when the shapes
  don't, and a square that fits a round hoop's box can miss the hoop.
- **For satin lettering,** run `tools/census/try.sh` before and after, then look
  at the letters that changed. The numbers miss things you can see.
- **Don't lose people's work.** A command that replaces, joins or splits objects
  keeps their names, outlines, stops, sewing order and settings, or refuses and
  says why. If a setting can't be read or used, sew the object the ordinary way
  and report it in Issues.
- **Try the next edit.** After using a new command, try moving a point,
  changing the stitch type or splitting the result with the usual tools.
  Check undo and redo, saving and reopening, a group with its own settings,
  and pasting into another design.
- Say what you only previewed and what you sewed on a real machine.

## Speed

- Keep planning, decoding, files and the network off the UI thread.
- Avoid unnecessary allocations, recalculations and redraws, especially
  on every frame or pointer movement. Rebuild lists only when their contents
  change. In long lists, draw only what's on screen.
- Designs can have thousands of objects and tens of thousands of stitches.
  Avoid comparing every pair when only nearby objects matter.
- Measure the time from the person's action to the visible result. Try the
  same operation before and after in a `--release` build on a large design
  such as `examples/bench-grid.svg`. Report both times.
- Preserve accuracy, stitch quality and reliability when optimizing.
  Compare results on identical inputs. Traced paths, geometry, stitches
  and exported files should stay the same.
- A dependency adds to everyone's download. Say why it's worth it.

## Rust

Each of these comes from a bug we've had, or one caught in review.

- **Nothing someone opens, pastes or types should crash the app.** Return an
  error instead of using `unwrap()` or an unchecked index on it. Check that
  numbers are finite and a sensible size: a coordinate of `1e20` once took the
  app down. Unwrapping is fine in tests.
- **Save people's files with `zigzag::safe_write::write`.** `std::fs::write`
  empties the old file first, so a crash or a full disk loses both. If a save
  fails, tell the person. Don't drop the error with `let _ =`.
- **The same design always gives the same stitches.** Work out a cached value only
  from what's in its key, so it can't depend on what was planned before. To
  check, plan a design on its own and again after a different one.
- **It runs on Mac, Windows and Linux.** Build paths with `Path::join`, in tests
  too, and use a font from `fonts/` in tests, since installed fonts differ. Say
  which systems you tried.
- **Know who has the keyboard.** In egui, `egui_wants_keyboard_input()` is true
  when any control has focus, even a button. To ask whether someone is typing in
  a field, use `text_edit_focused()`.

## Code and tests

- Before writing new code, look for logic you can reuse or extend. Keep
  shared behavior in one place so fixes apply everywhere.
- **Don't run `cargo fmt` on the repository.** It isn't kept in rustfmt's
  layout, so that rewrites files you didn't touch. Match the code around yours.
- Plain `cargo test` skips the editor. For code changes, use
  `cargo test --features gui <name>` while you work. Before you finish, run
  `cargo test --features gui` or match [CI](.github/workflows/tests.yml) with
  `cargo test --locked --features gui,connect-direct,usb-link --no-fail-fast`.
- Build with `--profile trial` to try something in the app.
- A bug fix comes with a test that fails without it. Test the default settings
  too, not only the values that show off the change.
- Canvas tools live in `src/editor/tools/`, without a window. Read the top of
  `src/editor/mod.rs` before changing one.
- In a big file, put tests in their own `tests.rs`, as
  `src/studio/convert_review/` does. Give a new panel section its own function
  instead of growing a long one.
- Put large code moves and unrelated refactoring in separate pull requests.
  Small extractions that make the change easier to follow can stay with it.

Some things have to change together:

| When you change | Also update |
|---|---|
| Anything people will notice | A line in [CHANGELOG.md](CHANGELOG.md), and [docs/studio.md](docs/studio.md) or the README if they describe it |
| Text in the window | Wrap it in `tr()`, run `ZIGZAG_UPDATE_PO=1 cargo test --features gui --bin zigzag-studio language::`, then translate the new strings in every `po/*.po`. Keep labels short. See [po/README.md](po/README.md). |
| A tool or stitch type | `src/studio/glossary.rs`, then `UPDATE_GLOSSARY=1 cargo test --features gui glossary` |
| An agent tool or an object setting | Check the schema and permissions in `src/studio/tools.rs`. Update `src/studio/guide.rs` and [docs/agents.md](docs/agents.md). |
| A control used in a lesson | Give it a clear accessibility label. Check the teacher can find and use it in the affected [workflows](src/studio/guide/workflows.rs). |
| The stitch plan format or a machine file writer | Compare [native and WebAssembly output](packaging/web/package.sh) and flag the [cloud exporter checks](RELEASE.md) for release. |
| A setting saved in the SVG | The list at the top of `src/params.rs` |
| A machine | `src/machine/profiles.json`, with hoops as width × height, the source of the numbers, and `tested` only if you sewed on it |
| A dependency or the root `Cargo.lock` | Regenerate `THIRD-PARTY-NOTICES.md` with `packaging/licenses/generate.sh`. |

## Privacy and sample files

- This repository is public. Keep out keys, signing identities, personal paths,
  and designs you don't have permission to share.
- A design doesn't leave someone's computer unless they ask for it. If you add a
  new kind of content, check what happens to it in shares and cloud uploads.
- Use `examples/mosaic.svg` for screenshots, demos, docs and release smoke
  tests. Reserve `examples/badge.svg` for automated editing tests. Never
  restore the old crescent, sun or red arc artwork from history.

## If you're an agent

- Before editing, check the requested branch and worktree. Preserve any
  changes already there.
- Only push, open a pull request or post a comment when the person you're
  working for asks for that specific thing.
- Leave out changes the task didn't need, including fixes you noticed on the
  way. Mention those instead.
- Write commit titles as plain sentences about what changed for someone using
  ZigZag, like "Keep long setting labels inside the panel in wider fonts".
  Don't list yourself as an author or co-author.
