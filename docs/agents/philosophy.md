# What ZigZag is for

The ideas behind ZigZag, so a change goes the way the project is going.
When two ways to do something both work, pick the one that fits these.

## Designs that sew well

ZigZag exists to make embroidery that comes out right on the fabric, not
only on the screen. Stitch choices follow how experienced digitizers work
and what Ink/Stitch and Wilcom Hatch do (the README's parity tables say
where ZigZag stands). A change to stitches is judged by what it sews like:
coverage, puckering, thread showing where it shouldn't, how often the
machine stops to cut the thread. The checks in `src/checks.rs` and the
letter census in `tools/census/` exist to measure that.

## Easy for a beginner, complete for an expert

- Good results without touching a setting: fabric presets, automatic
  underlay, spacing and routing. Settings are there for whoever wants
  them, never required.
- The window explains itself: hover text, Issues with fixes, lessons, and
  an agent that can answer "how do I do that myself?".
- Text is plain words a beginner can follow. Embroidery words are used
  where they're the right word, and explained.

## Familiar, not invented

People come from Illustrator, Inkscape and embroidery programs. Their
tools, keys and habits work in ZigZag the way they expect. A new way of
doing something has to be clearly better to be worth learning.

## Agents are first-class

The aim is that anything a person can do in the window, an agent can do
over MCP, on the same document, as one undo step the person can see and
take back. When you add a feature, ask how an agent would use it, and add it to the agent's
tools and the guide (`src/studio/guide.rs`) as well as to the window.

## Your designs are yours

ZigZag works without an account and without the internet. It sends no
usage statistics or crash reports, and keeps designs on the person's
computer unless they share them. Don't add anything that sends data
anywhere without the person asking for it.

## Open formats, many machines

ZigZag reads and writes the common machine formats and talks to machines
directly (Bluetooth, Wireless LAN, USB). Designs are saved as SVG, with
the stitch settings inside, so they open in other drawing programs. Prefer
open, documented formats, and keep what ZigZag writes readable by other
programs.

## Fast on any computer

It's written in Rust so it stays quick on large designs and older
computers, on Mac, Windows, Linux, iPad and the web. A change shouldn't
make dragging, typing or planning stitches feel slower.
