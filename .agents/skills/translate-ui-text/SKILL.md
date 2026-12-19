---
name: translate-ui-text
description: Use after adding or changing text shown in ZigZag's window, to mark it for translation, regenerate po/zigzag.pot and fill in every language so the translation tests pass.
---

# Translating interface text

ZigZag's window is translated the gettext way: the English text is the key,
and each language is a `.po` file in `po/`. The full rules are in
[po/README.md](../../../po/README.md); read it first.

## 1. Mark the text

```rust
use zigzag::{i18n::tr, tr, trn};

ui.label(tr("Show advanced settings"));
ui.label(tr!("Saved {name}", name = file));
ui.label(trn!("{n} stitch", "{n} stitches", n = count));
trc("stitch", "Run")   // one English word with two meanings
```

- Values go in by name. Format numbers first (`fmt_num(x)`).
- A label in a table that is also used as a key is translated where it's
  shown, and the table is added to `template()` in
  `src/studio/language.rs`.
- Don't translate what agents, the command line or files see, ids,
  settings keys, or product and brand names.

## 2. Collect the strings

```sh
ZIGZAG_UPDATE_PO=1 cargo test --features gui --bin zigzag-studio language::
```

This rewrites `po/zigzag.pot` (never edit it by hand), adds the new
strings, empty, to every `.po` file, and lowers `po/english-only.txt`.

## 3. Translate every language

Fill in each new empty `msgstr` in every `po/*.po` file. For each language:

- Use the words the file already uses for embroidery terms (search the
  file for "stitch", "satin", "hoop" and so on). German has a word table in
  `po/README.md`.
- Labels, buttons and menu items: the shortest natural word in that
  language, as Apple and Adobe use there. Sentences can be full.
- Keep every `{name}` placeholder, unchanged.
- Follow the file's existing form of address (for German, informal "du")
  and its quote marks and ellipsis style.
- A string that changed but kept its old translation is marked
  `#, fuzzy`: translate it again and remove the mark.

Say in the pull request that the translations were drafted by an agent and
need checking by someone who speaks the language.

## 4. Test

```sh
cargo test --features gui --bin zigzag-studio language::
```

The tests fail until every language has every string. They also draw each
panel in every language, and in a made-up one a third longer
(`ZIGZAG_LANG=qps`), and fail on text that's cut off or drawn over other
text. If text doesn't fit, shorten it, or for a fixed-width place use
`egui::Label::new(text).truncate()`, which shows the whole text on hover.
