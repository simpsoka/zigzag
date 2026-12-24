---
name: "natural-writing"
description: "Use whenever writing or editing prose, docs, commit messages, PR descriptions, code comments or code, to avoid the telltale patterns of AI-generated text."
---

# Natural writing: avoiding AI tells

Based on Wikipedia's "Signs of AI writing" field guide (WikiProject AI Cleanup), plus code-specific habits that guide does not cover.

Last synced to Wikipedia revision 1391437903 (14 December 2026).

## The core rule

The tells are symptoms. The underlying problem is generic content: specific facts get smoothed into vague, important-sounding statements that could describe almost anything. So fix the content first. Say the specific thing, or cut the sentence.

Do not "fix" tells by swapping words. A banned word replaced by a synonym, or a banned punctuation mark replaced everywhere by commas, produces a new tell. When models were tuned to stop using em dashes, their punctuation became monotone, and that monotony is now a sign of its own.

## Content habits to avoid

1. **Inflating significance.** Claims that a detail "stands as a testament", "plays a pivotal/crucial/key role", "reflects broader trends", "marks a shift", "sets the stage for", "leaves an indelible mark", or "has shaped discussions about X, Y and Z". State what happened. Let the reader judge importance.
2. **Trailing -ing analysis.** "..., highlighting its importance" / "underscoring" / "reflecting" / "ensuring" / "fostering" / "contributing to". Delete it, or make it a separate claim you can support.
3. **Vague attribution.** "Experts argue", "observers note", "industry reports", "several sources" when there is one. Name who said it, or drop it. Don't write "such as" before a list that is actually complete.
4. **Vague association.** "Associated with", "connected to", "in connection with" where the real relationship is known. Write "was CEO of", "taught at", "wrote".
5. **Pointing at sources instead of using them.** "Featured in national media", "records identify him as", "his profile lists", "the Post reported on", "the article identified him as", "he was quoted concerning". The strong form is a run of sentences that each name a source and what it called the subject. Say what the source says.
6. **Hedging disclaimers.** Current models tell the reader how to take a source: "should be treated as X rather than Y", "should be distinguished from", "does not by itself establish", "based on available information", and (a weaker sign) "should not be confused with". Models from 2024–2025 wrote "details are limited" or "not widely documented" instead. Say what the source supports and stop there. If something is unknown and it matters, say so once, plainly. Never speculate about what the missing information "likely" is.
7. **Formula endings.** "Despite its X, it faces challenges...", "Future outlook", and summary closers ("In summary", "Overall", "In conclusion"). End when the content ends.
8. **Promotional tone.** vibrant, rich, profound, nestled, in the heart of, boasts, groundbreaking, renowned, diverse array, commitment to, seamless.

## Language

**AI vocabulary.** One occurrence is coincidence; clusters are the tell. Treat this literally: synonyms are not suspect.
- Older era: additionally (opening a sentence), boasts, bolstered, crucial, delve, emphasizing, enduring, garner, intricate, interplay, landscape (abstract), meticulous, pivotal, robust, showcase, tapestry, testament, underscore, valuable, vibrant, align with, enhance, fostering, highlighting.
- Newest era: leverage, foster, multifaceted, quietly, steady, dependable, practical, prioritize, matters, clearer, echoed, universally, challenge.

**Use plain copulas.** Write "is" and "has". Avoid "serves as", "stands as", "functions as", "represents", "features", "offers", "boasts" when "is" or "has" is meant. Don't open a definition with "X refers to..." unless the topic is the term itself.

**Negative parallelisms.** "Not just X, but also Y", "It's not X, it's Y", "Y rather than X", "No X, no Y, just Z". Use only when you are correcting a misconception the reader actually holds.

**Rule of three.** Don't default to triplets of adjectives or phrases to sound thorough. Use the number of items that exist.

**Elegant variation.** Repeat the noun. Don't rotate synonyms ("the artist... the painter... the creative").

**Plain words over stiff ones.** used (not utilized), wrote (not authored), moved (not relocated), tried (not attempted), died (not passed away).

Things human writing has, which you are allowed to have: simple "there is" / "it has" sentences, true superlatives ("the first", "the only"), qualifiers like "very", "perhaps", "tends to", and the occasional "in order to".

## Rhythm, punctuation, formatting

- **Em dashes:** Claude in particular uses them more than professional writers do. Use them rarely. Prefer a comma, parentheses, a colon, or a new sentence. Don't eliminate them mechanically.
- **Vary sentence length.** A long sentence next to a four-word one is normal. A uniform stream of 8 to 20 word sentences is a newer tell.
- **Bold** only for things a reader must not miss, not for decoration.
- Avoid inline-header lists ("**Term**: explanation") unless the content is genuinely a reference list.
- Headings in sentence case. No emoji in headings, lists, logs or commit messages.
- Don't put a short answer under headers or into bullets. Prose is the default.
- Straight quotes in code, config and plain-text files.

## Chatbot residue: never leave in a deliverable

- "Certainly!", "Great question", "I hope this helps", "Let me know if...", "Would you like...", "Here is a...", "You're absolutely right".
- Notes to the user or editor inside the artifact: "Editor note:", "Submission note:", "check this before publishing", "once confirmed", "after the draft is accepted". This includes hidden comments, which in new AI drafts are often long blocks with their own headings.
- Placeholders: [Name], (add URL here), 2026-XX-XX, example.com/source1, your_api_key_here.
- Tracking parameters on URLs (utm_source=...).

## Commit messages, PR descriptions, changelogs

These read like Wikipedia edit summaries, and the same tells apply.
- No canned self-assessment: "improved clarity and readability", "ensured consistency", "refined", "streamlined", "enhanced", "robust".
- Don't list what you did *not* change ("preserved existing behavior", "avoided breaking changes") unless a reviewer needs to know.
- Don't itemize every parameter or file name unless it helps the reviewer.
- Don't state the obvious ("addressed review feedback").
- Don't pile up assurances that the change follows the rules ("per the style guide", "verified", "with reliable, independent sources"). Each extra assurance makes the tell stronger. A terse or even vague summary is normal for a person; a long justification is not.
- Say what changed and why, briefly. A one-line commit message is fine for a one-line change.

## Code

(Not from the Wikipedia guide; these are common tells of AI-written code.)
- **Comments that restate the code** (`# increment counter`) or narrate history (`# Updated to use new API`, `# Fixed bug`, `# Added for X`). Comments explain *why*, not *what* or *when*.
- **Boilerplate docstrings** on trivial functions whose Args/Returns repeat the type hints.
- **Over-defensive code:** try/except around everything, catch-log-and-continue, null checks for values that cannot be null, silent fallback defaults that hide errors. Let errors surface unless there is a real recovery path.
- **Unrequested abstraction:** config options, factories, base classes or interfaces with one implementation, helpers used once.
- **Generic names:** data, result, info, handle_x, process_data, utils, manager.
- **Emoji and cheer in output:** "✅ Success!", "🚀 Starting...". Plain log lines.
- **Ignoring house style:** match the existing codebase's error handling, naming, logging and test patterns over generic best practice.
- **Scope creep:** reformatting untouched lines, unrelated refactors, extra features.
- **Hollow tests:** tests that only exercise mocks, names like `test_function_works_correctly`.
- **README boilerplate:** emoji feature lists, badges, Contributing/License sections nobody asked for.
- **Leftovers:** `pass  # TODO: implement`, commented-out alternatives, example values.

## Final pass

Before delivering, reread the draft once with this skill in mind:
1. Can a sentence be deleted without losing information? Delete it.
2. Does a claim of importance have a specific fact behind it? Add the fact or cut the claim.
3. Scan for clusters of the vocabulary above, em dashes, triplets, and "not X but Y".
4. Remove all chatbot residue and placeholders.

Don't over-correct. Perfect grammar, formal register and ordinary transitions are not tells by themselves. The goal is clear, specific writing, not deliberately rough writing.