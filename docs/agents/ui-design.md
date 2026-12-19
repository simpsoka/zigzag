# UI design for agents

How ZigZag's window looks and behaves, so a change fits in with what's
there. Read it before adding or changing anything people will see.

## The model: Illustrator's layout, a Mac app's look

- The window is laid out like Adobe Illustrator: tools down the left edge,
  a bar of options for the tool above the canvas, panels (docks) on the
  right, menus at the top, a status bar at the bottom. People who know
  Illustrator, Inkscape or VectorCraft should find things where they look
  for them.
- Tools behave the way they do in those programs: the Pen clicks corners
  and drags curves, Option and Shift do what they do there. Where
  embroidery programs have an established way (the Satin Column tool's
  clicks follow Wilcom and Hatch on Windows and Linux, Embrilliance on a
  Mac), follow it on that platform.
- The look is a Mac app's on every platform (`src/studio/theme.rs`): the
  system font, light and dark palettes that follow the system, an accent
  blue, rounded controls, right-aligned labels in forms, segmented
  controls. Use the helpers and the palette (`Pal`) there; don't pick
  colours or sizes by hand.
- Icons come from `src/studio/icons.rs`. Reuse one before drawing another.

## Making something new

- Put a feature where the same feature lives in Illustrator or in an
  embroidery program people know. Say in the pull request which program you
  followed.
- Put every action in a menu, so it can be found and given a key. Give it
  a default key only where the programs people know have one; Edit ›
  Keyboard Shortcuts lets people change keys (`src/studio/shortcuts.rs`).
- Every change to the design is one undo step, whether it comes from the
  mouse, a menu, a panel or an agent.
- The canvas shows what will be sewn. If a setting changes the stitches,
  the stitches on the canvas change as it's dragged, not only when it's let
  go.
- Show a problem where it is: on the canvas and in the Issues panel, with
  a fix when there is one, instead of a dialog that blocks the work.
- Dialogs are for choices that need an answer before going on (saving,
  overwriting). Everything else goes in a panel, the tool's option bar or
  the status bar.
- A thing that can be dragged must be easy to take hold of with a finger
  too: ZigZag runs on iPad and on touch screens. Give handles a larger
  reach for touch, as the satin direction lines and corner circles have.

## Text in the window

- Labels, buttons and menu items are short: the shortest natural word or
  phrase ("Round Corners…", "Reset"). Menu items that open a dialog end with
  an ellipsis.
- Hover text says, in one plain sentence, what the control does and what
  the person will see, and gives the key if it has one: "Play the
  stitch-out (Space)".
- Say what the person will see or get, not what the code does: "Stitches
  follow lettering sooner as you type", not "Faster lettering re-plan".
- Name things in an embroiderer's words, and explain a word a beginner
  wouldn't know the first time it appears.
- Every string goes through `tr()` and into every language
  ([po/README.md](../../po/README.md)). Leave room: German runs a third
  longer than English, and the tests fail on text that's cut off or drawn
  over other text.
- Use the `natural-writing` skill for anything longer than a label.

## Checking it

- Look at the change in light and dark appearance, and with the window in
  another language (`ZIGZAG_LANG=de`, or `ZIGZAG_LANG=qps` for text a third
  longer).
- `ZIGZAG_CAPTURE=<folder>` lets ⌃⌥⌘S save a screenshot of the window for
  the pull request.
