---
name: Trazium
description: Ink-and-copper ledger system — every surface reads as a record, not a dashboard.
colors:
  ink: "oklch(0.20 0.075 262)"
  ink-raised: "oklch(0.23 0.072 262)"
  ink-deep: "oklch(0.17 0.075 262)"
  rule: "oklch(0.30 0.05 262)"
  rule-strong: "oklch(0.36 0.05 262)"
  copper: "oklch(0.72 0.11 55)"
  copper-deep: "oklch(0.50 0.10 52)"
  copper-bright: "oklch(0.82 0.09 58)"
  verdigris: "oklch(0.72 0.09 165)"
  vermillion: "oklch(0.68 0.17 27)"
  vermillion-on-wash: "oklch(0.76 0.15 27)"
  bone: "oklch(0.95 0.005 100)"
  bone-dim: "oklch(0.74 0.03 255)"
  bone-faint: "oklch(0.64 0.03 255)"
typography:
  display:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "clamp(2.75rem, 6.5vw, 6rem)"
    fontWeight: 800
    lineHeight: 0.94
    letterSpacing: "-0.03em"
    fontVariation: "'wdth' 118"
  headline:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "clamp(1.75rem, 3.2vw, 2.75rem)"
    fontWeight: 700
    lineHeight: 1.08
    letterSpacing: "-0.02em"
    fontVariation: "'wdth' 110"
  title:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "1.0625rem"
    fontWeight: 600
    lineHeight: 1.3
    letterSpacing: "-0.005em"
  body:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "1.0625rem"
    fontWeight: 400
    lineHeight: 1.62
    letterSpacing: "0"
  control:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0"
  app-title:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "1.375rem"
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: "-0.015em"
  app-body:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0"
  app-micro:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "0"
  figure:
    fontFamily: "Spline Sans Mono, ui-monospace, monospace"
    fontSize: "2rem"
    fontWeight: 400
    lineHeight: 1
    fontFeature: "tabular-nums slashed-zero"
  wordmark:
    fontFamily: "Archivo, system-ui, sans-serif"
    fontSize: "0.9375rem"
    fontWeight: 800
    lineHeight: 1
    letterSpacing: "0.18em"
    fontVariation: "'wdth' 118"
  label:
    fontFamily: "'Spline Sans Mono', ui-monospace, monospace"
    fontSize: "0.6875rem"
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: "0.13em"
  data:
    fontFamily: "'Spline Sans Mono', ui-monospace, monospace"
    fontSize: "0.8125rem"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0"
    fontFeature: "'tnum' 1, 'zero' 1"
rounded:
  none: "0"
spacing:
  hair: "4px"
  xs: "8px"
  sm: "12px"
  md: "16px"
  lg: "24px"
  xl: "32px"
  "2xl": "48px"
  "3xl": "64px"
  "4xl": "96px"
  "5xl": "144px"
components:
  button-primary:
    backgroundColor: "{colors.copper}"
    textColor: "{colors.ink-deep}"
    rounded: "{rounded.none}"
    padding: "14px 28px"
    typography: "{typography.label}"
  button-primary-hover:
    backgroundColor: "{colors.copper-bright}"
    textColor: "{colors.ink-deep}"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.bone}"
    rounded: "{rounded.none}"
    padding: "14px 28px"
    typography: "{typography.label}"
  button-ghost-hover:
    backgroundColor: "transparent"
    textColor: "{colors.copper}"
  ledger-row:
    backgroundColor: "transparent"
    textColor: "{colors.bone}"
    rounded: "{rounded.none}"
    padding: "10px 16px"
    typography: "{typography.data}"
  ledger-row-divergent:
    backgroundColor: "oklch(0.68 0.17 27 / 0.09)"
    textColor: "{colors.vermillion}"
  ledger-head:
    backgroundColor: "transparent"
    textColor: "{colors.bone-faint}"
    rounded: "{rounded.none}"
    padding: "0 16px 8px"
    typography: "{typography.label}"
---

# Design System: Trazium

## Overview

**Creative North Star: "The Verified Record"**

Every Trazium surface is a document that has been checked, not a dashboard that reports. The material story is iron-gall ink and oxidized metal: a blue-black ground that behaves like a page held in low light, ruled in copper, with two patina colours doing the only job that matters — verdigris where a check passed, vermillion where it did not. Copper is the ruling hand: it draws the lines, numbers the entries, and marks what the reader must act on. It is a metal, not a highlight.

Authority here comes from ruled lines, tabular figures, and stamped verdicts — never from containers. There is no rounding anywhere in the system and no shadow anywhere in the system. A surface separates from its ground by a hairline rule or a half-step of tone, the way a printed register separates a column from its neighbour. Cards are not a structural device; the register is.

Density is deliberately uneven. Data passages are tight and monospaced with tabular figures, so hash columns align down the page and a mismatched value is visible before it is read. Prose passages are open and set at a reading measure. The contrast between the two — packed record, quiet commentary — is the system's rhythm, and flattening it into one uniform density is the most common way to lose the world.

**Key Characteristics:**
- Blue-black ink ground; copper rules; verdigris and vermillion as the only state colours
- Zero radius, zero shadow, everywhere, without exception
- Monospace with tabular figures carries all data; it is never a costume for "technical"
- Hairline rules do the work that borders and cards do elsewhere
- Verdicts are stamped, not animated in decoratively

## Colors

An oxidized-metal palette on iron-gall ink: one warm metal, two patinas, and a bone-white that reads as aged paper rather than white light.

### Primary
- **Annealed Copper** (`oklch(0.72 0.11 55)`): the ruling hand. Emphasis rules, entry numbers, the primary action, the active link, the seal. It is a material that owns whole regions — a full-width rule, a filled action, a numbered gutter — not an accent sprinkled over neutral ground.
- **Oxide Copper** (`oklch(0.50 0.10 52)`): the darker draw. Structural rules that must read as copper but sit behind content; the resting state of copper-on-copper edges.
- **Bright Copper** (`oklch(0.82 0.09 58)`): hover and the leading character of a live sequence. Never used for large fields.

### Secondary
- **Verdigris** (`oklch(0.72 0.09 165)`): a check that passed. Verified rows, `ok` verdicts, exit code 0. Never decorative, never a general-purpose green.

### Tertiary
- **Vermillion** (`oklch(0.68 0.17 27)`): a check that failed. The divergent row, the recomputed-hash mismatch, non-zero exit codes. This is the red ink of a ledger correction; it appears rarely and always means something is wrong.
- **Vermillion on Wash** (`oklch(0.76 0.15 27)`): the same ink, lightened for use *on* the 5% vermillion wash. Base vermillion on that wash measures 4.08:1; this reads 7.55:1. Any vermillion text sitting on a vermillion field uses this value, and neither is ever dimmed with opacity to soften it — a failed check is the one thing on the page that must not be faint.

### Neutral
- **Deep Ink** (`oklch(0.20 0.075 262)`): the page ground. The default surface for everything.
- **Raised Ink** (`oklch(0.23 0.072 262)`): a half-step lighter, used to lift a record block off the page without a border or a shadow.
- **Well** (`oklch(0.17 0.075 262)`): deeper than the ground; the footer and any recessed data well.
- **Rule** (`oklch(0.30 0.05 262)`): every hairline that is not copper. 1px, always.
- **Strong Rule** (`oklch(0.36 0.05 262)`): the same hairline at a half-step more presence, for the edge of a step that has run and for a hover that must answer without lifting.
- **Bone** (`oklch(0.95 0.005 100)`): primary text. A warm off-white at 0.5% chroma; pure white is never used.
- **Dim Bone** (`oklch(0.74 0.03 255)`): secondary prose and inactive data. Tinted toward the ground's blue, never gray.
- **Faint Bone** (`oklch(0.64 0.03 255)`): column headers, timestamps, and record metadata. The floor — nothing sits lighter than this on ink.

### Named Rules
**The Two Patinas Rule.** Verdigris and vermillion carry state and nothing else. If a green or red appears anywhere that is not reporting the result of a check, it is wrong.

**The Copper Is Metal Rule.** Copper appears as rules, fills, and numerals — surfaces and lines with real extent. A copper glow, a copper gradient, or copper text floating on nothing is decoration wearing the material's name.

## Typography

**Display Font:** Archivo (variable, `wght` 100–900 / `wdth` 62–125), with system-ui fallback
**Body Font:** Archivo, same family at `wdth` 100
**Label/Mono Font:** Spline Sans Mono, with ui-monospace fallback

**Character:** One grotesque superfamily doing three jobs through its width axis, plus its monospace sibling for everything measurable. Archivo expanded and heavy reads as a stamped official header; at normal width it is a plain, unfussy workhorse; condensed it becomes a form field label. Spline Sans Mono carries data with tabular figures and a slashed zero, so hash strings align into columns and a divergence is legible as a shape before it is read as a value.

### Hierarchy
- **Display** (800, `clamp(2.75rem, 6.5vw, 6rem)`, 0.94, `wdth` 118): the one question a surface exists to answer. One per page.
- **Headline** (700, `clamp(1.75rem, 3.2vw, 2.75rem)`, 1.08, `wdth` 110): section-level statements.
- **Title** (600, 1.0625rem, 1.3): entry titles and inline emphasis inside a record block.
- **Body** (400, 1.0625rem, 1.62): prose, held to a 68ch measure.
- **Control** (400, 1rem, 1.5): the value inside a text input, search field, select or textarea. It is deliberately larger than body on the marketing surfaces and larger than app body in the application, and it is the one step whose size is not an aesthetic decision: iOS zooms the viewport when a focused control is under 16px, and a form that jerks the page on focus is a worse defect than a half-step of type inconsistency.
- **Figure** (Spline Sans Mono 400, 2rem, 1, `tnum` + `zero`): a single quantity presented as the answer rather than as a cell — a price on the pricing page, a headline total. Mono because a figure that will be compared against another figure is columnar even when it is alone on the page. Its application counterpart is the metric value, one step down at 1.375rem.
- **Wordmark** (800, 0.9375rem, `+0.18em`, uppercase, `wdth` 118): the Trazium name in the navigation bar and footer. Its own step — label size cannot anchor the bar, and display size would compete with the surface's question. The same 0.9375rem measure, without the tracking or the weight, is also the small-body size for footers, legal fine print and tier detail: one step below body, never two.
- **Label** (Spline Sans Mono 500, 0.6875rem, `+0.13em`, uppercase): column headers, check names, record metadata, button text.
- **Data** (Spline Sans Mono 400, 0.8125rem, 1.5, `tnum` + `zero`): every hash, sequence number, event type, timestamp, and CLI line.

### Named Rules
### Application scale (Operate surfaces)

Marketing surfaces read at arm's length; the application is worked in for hours, at density, on a large screen. It therefore runs one scale tighter, using three roles that exist only there:

- **App title** (600, 1.375rem, 1.2): the name of the screen or the record being worked on. Replaces display entirely — an Operate surface has a subject, not a question. The same step carries a metric value in mono with tabular figures, and a pricing tier's name on the marketing surface — it is the system's subhead, wherever it appears.
- **App body** (400, 0.875rem, 1.5): all interface prose, field labels, descriptions and helper text.
- **App micro** (400, 0.75rem, 1.4): secondary metadata beside a control, and empty-state detail.

Display type never appears in the application. Headline appears only on a genuine empty state, where there is nothing to be dense about.

### Named Rules

**The Tabular Rule.** Any figure that appears in a column — sequence, hash, timestamp, token count — is set in Spline Sans Mono with `font-variant-numeric: tabular-nums slashed-zero`. Proportional figures in a ledger column are a defect.

**The Figure Beside The Bar Rule.** No quantity is readable only from a mark's length. Every bar, column and line carries its value as tabular type next to it, because a chart on a phone with no hover is otherwise a decoration of a number nobody can retrieve.

**The One Question Rule.** Display size is spent once per surface, on the question that surface answers. A second display-scale line means the first one was not the question.

## Layout

A 12-column grid on a 1240px container with 24px gutters, collapsing to a single column below 900px. Prose is constrained to a 68ch measure regardless of container width; record blocks and ledgers are free to run to the full container and, at the hero, to bleed to the viewport edge — the register is the widest thing on the page.

Vertical rhythm is a 4px base with steps at 8 / 12 / 16 / 24 / 32 / 48 / 64 / 96 / 144. Section separation uses the 96 and 144 steps; within a record block, rows sit at 10–12px. More space sits above a heading than below it, always, so a heading binds to the content it introduces.

Density alternates by design: a tight monospaced record passage is followed by an open prose passage at reading measure. Below 900px, ledger tables drop their low-priority columns rather than shrinking type or scrolling horizontally — the sequence, the event type, and the verdict survive at every width.

## Elevation & Depth

**There are no shadows in this system.** Depth is tonal and linear only: a half-step of ground tone (`oklch(0.23 0.072 262)` over `oklch(0.20 0.075 262)`, or `oklch(0.17 0.075 262)` beneath it) lifts or recesses a block, and a 1px hairline defines every edge. This is how a printed register works — a column is separated by a rule, not by a drop shadow.

### Named Rules
**The Flat Ledger Rule.** No `box-shadow`, no `filter: drop-shadow`, no glow, on any element, in any state. Hover changes colour and rule weight; it never lifts.

## Shapes

Zero radius, universally: buttons, inputs, record blocks, images, the lot. The only geometry in the system is the rectangle and the 1px rule. Rules come in three weights of meaning — hairline (`oklch(0.30 0.05 262)`, structural), copper (`oklch(0.50 0.10 52)`, sectional), and bright copper (`oklch(0.72 0.11 55)`, the active or verifying edge). A rule that is thicker than 1px is a fill, and it is treated as a fill.

Marks — the seal, the verdict stamp, the check glyph — are drawn as monospace glyphs or simple stroked SVG in the palette's own colours. No icon library, no rounded-square icon tiles.

## Components

### Buttons
- **Shape:** square corners (0 radius), always.
- **Primary:** copper fill (`oklch(0.72 0.11 55)`) with ink-deep text (`oklch(0.17 0.075 262)`), label typography, uppercase, `14px 28px`.
- **Hover / Focus:** fill lifts to bright copper (`oklch(0.82 0.09 58)`); focus-visible draws a 2px copper outline at a 2px offset. No transform, no shadow.
- **Ghost:** transparent with a 1px hairline rule and bone text; on hover the rule and the text both go copper.

### Cards / Containers
The system does not use cards. A grouped block is a **record block**: raised ground (`oklch(0.23 0.072 262)`), a 1px hairline on all sides, no radius, no shadow, and a monospace metadata line rule-separated from its contents. Nested record blocks are forbidden.

### Inputs / Fields
- **Style:** transparent ground with a 1px bottom rule only (`oklch(0.30 0.05 262)`), bone text, no radius — a line to write on, not a box to fill.
- **Focus:** the bottom rule goes copper and doubles in visual weight through colour, not thickness.
- **Error:** the rule and the message go vermillion; the message names both the problem and the recovery.

### Navigation
A single hairline-ruled bar: the wordmark set in wordmark typography beside its copper chain glyph, links in label typography, resting dim-bone and going copper on hover with a 1px copper underline. Active route carries the underline at rest. Below 900px the links stack into a ruled sheet; the primary action stays visible in the bar at every width.

### Ledger (signature component)
The system's defining element: an append-only event register rendered from a data array — never hand-written rows. Column headers in faint-bone label type; rows in data type with tabular figures; a 1px hairline between rows; hash columns truncated with a middle ellipsis so the head and tail stay comparable down the column. Three row states: **normal** (bone), **verified** (a verdigris verdict glyph in the verdict column), and **divergent** (vermillion text over a 7% vermillion wash, with the recomputed hash shown beneath the stored one). The divergent state is the point of the component; a ledger that can only render success is not this component.

### Charts (Operate surfaces)
Charts are ruled registers, not widgets — no chart library, so nothing arrives carrying its own radius, shadow or palette. Three forms, and only three: **columns** (a count per bucket, copper at 40% with the failed portion stacked in vermillion above it), a **line** (a continuous quantity — latency, spend — over three quartile hairlines), and a **share register** (one row per slice: label, figure in tabular mono, percentage, and a 4px bar beneath). Every chart sits in a hairline frame whose caption carries the title in label type and the qualifier in micro. The chart shows shape; the figure beside it carries the value.

### Run trace (signature component)
The run painted on the definition it executed. Layout comes from the definition and state from a separate array keyed by node id — the graph never rearranges because a run went differently. Step states are drawn on the node's border, never as a fill except for failure: **completed** takes the strong rule, **running** breathes between copper and oxide copper, **awaiting approval** is a dashed copper edge, **not taken** sits at 25% opacity, **failed** and **diverged** take a vermillion edge over a 12% vermillion field. Edges carry the reading: the path taken is solid copper, the edge in progress marches (5/4 dash), and branches never taken hold at 35% opacity — legible as roads not travelled rather than hidden.

### Stanza (signature component)
A verification-report entry: a monospace check name, a plain-language statement of what the check proves, the artifact it proves it with, and a stamped verdict. Stanzas are separated by copper rules, not boxed. Consecutive stanzas must differ in density and artifact type — a run of identically shaped stanzas is the card grid wearing a new name.

## Do's and Don'ts

### Do:
- **Do** render every ledger and record block from a data array, so states are real and a divergent row is a data value rather than markup.
- **Do** paint only what was fetched. Every surface reads through the API seam; a component receives its data as props and holds no fixture, no seeded example and no fallback that invents a value the backend did not send. An empty response renders the empty state, not a plausible one.
- **Do** set every columnar figure in Spline Sans Mono with `tabular-nums slashed-zero`.
- **Do** separate with 1px hairlines (`oklch(0.30 0.05 262)`) and half-steps of ground tone.
- **Do** spend display size exactly once per surface, on that surface's question.
- **Do** alternate tight record density with open prose at a 68ch measure.
- **Do** keep verdigris and vermillion exclusively for the result of a check.

### Don't:
- **Don't** use any border-radius or any shadow, in any state, anywhere.
- **Don't** use cards — or grids of equal icon-plus-heading-plus-text blocks — as page structure.
- **Don't** use gradients, glass, blur, or glow; copper is a metal, not a light source.
- **Don't** use pure white (`#FFFFFF`) or untinted gray for text; bone and its tints are the range.
- **Don't** let a rule exceed 1px — heavier means it is a fill and must be built as one.
- **Don't** hand-write ledger rows in markup, and don't ship a ledger that cannot express the divergent state.
- **Don't** let a component reach for data itself or carry demonstration values inline — the graph, the state and the figures all arrive from the seam, kept as separate inputs so a run can never redraw the definition it ran against.
