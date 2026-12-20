---
paths:
  - "apps/**/src/**"
---

# Design: polished, never generated-looking

The bar is Steam's library and store page, Netflix's browse rows, and the calm density of a good desktop app. Learn their rules, not their logos or colours.

## Banned

Decorative gradients (a scrim over cover art is the only gradient). Emojis (use Lucide icons). Bouncing, floating, glowing, hover lift and scale on every card, entrance animations on load. Fake filler content (lorem ipsum, invented stats). All-caps tracked labels over every heading, arrows on every button.

## Tokens (`packages/ui/src/tokens.css`)

- Dark theme first. Cool neutrals, never pure black on large surfaces. One accent (verdigris) reserved for Play, Install, Download, focus rings and the selected state.
- Semantic success, warning, danger, info, always with an icon or label, never colour alone.
- Inter, self-hosted. 1.2 type scale, body `text-sm` (14 px). Two weights: regular and semibold. `tabular-nums` for sizes, speeds, playtime.
- Spacing on a 4 px grid: Tailwind steps 1, 2, 3, 4, 6, 8, 12, 16. Radius `sm`, `md`, `lg`; nested elements take the smaller one.
- Motion 100 to 250 ms (`--duration-*`), `ease-standard` only, `transform` and `opacity` only, reduced motion respected. Motion only where it explains.

## Layout

- Shell: left sidebar (Home, Discover, Library, Downloads, Requests when a Depot is linked, Settings), top bar with search (`Ctrl+K`), main region. Sidebar collapses to icons when narrow.
- Home and Discover: horizontal cover rows with a title and **See all**, scrolled by wheel, drag, arrow keys and controller.
- Library: 2:3 cover grid with filter bar (platform, store, installed, genre, tags, playtime, sort) and a list view. Filters live in the URL.
- Game page: one component for every entry point. Hero with logo, primary action, badges, then overview, stats, tags, requirements and dependencies, versions, community.
- Downloads: current download with live bandwidth graph, speed, ETA, size, pause, resume, cancel; reorderable queue; completed and failed; speed limit and schedule.
- Every view has loading (fixed-size skeletons), empty, error and success states.

## Copy and behaviour

Sentence case. Buttons are verbs (**Install**, **Play**, **Request game**). Errors say what happened and what to do, no apologies or exclamation marks. Escape closes the top layer, Back restores scroll, real links where it applies, a double click on **Install** never queues twice, search is instant with highlights, filters and sort are remembered.

## When a screen is done

Check it at 1280 x 800 and 1920 x 1080, keyboard only, dark theme, and with a controller for Big Picture. Then answer in one line each: the one memorable thing on the screen, and what you removed.
