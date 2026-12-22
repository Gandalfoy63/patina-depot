---
paths:
  - "apps/**/src/**"
---

# Design: polished, never generated-looking

The look is Steam's client (owner's choice, 2026-12-20): navy surfaces, a sky-blue accent, a green Play button, Steam's library layout and search. Netflix's browse rows for Home and Discover. Never Steam's logo, name or artwork.

## Banned

Decorative gradients. The only gradient is a scrim over game art: cover and hero scrims, and the ambient backdrop of blurred game art behind the shell. Emojis (use Lucide icons). Floating, glowing, hover lift and scale on every card. Fake filler content (lorem ipsum, invented stats). All-caps tracked labels over every heading, arrows on every button.

## Tokens (`packages/ui/src/tokens.css`)

- Dark theme first. Navy neutrals, never pure black on large surfaces. Sky-blue accent for focus rings, the selected state, links and search highlights. Play green (`primary` buttons) only for Play, Install and Download.
- Semantic success, warning, danger, info, always with an icon or label, never colour alone.
- Inter, self-hosted. 1.2 type scale, body `text-sm` (14 px). Two weights: regular and semibold. `tabular-nums` for sizes, speeds, playtime.
- Spacing on a 4 px grid: Tailwind steps 1, 2, 3, 4, 6, 8, 12, 16. Radius `sm`, `md`, `lg`; nested elements take the smaller one.
- Motion 100 to 250 ms (`--duration-*`), `ease-standard` only, `transform` and `opacity` only, reduced motion respected. Motion only where it explains.
- Everything arrives smoothly (owner's choice, 2026-12-22), through the shared vocabulary in `packages/ui/src/motion.css` (`data-page`, `list-in`, `pop-in`, `sheet-in`, `panel-in`, `fade-in`) and `installImageFade`. Use those before writing keyframes. Entrances may take up to 400 ms because they never block input; answers to a press stay under 250 ms. Never animate the items of a virtualized list on mount.
- One exception (owner's choice, 2026-12-22): the logo's intro (`packages/ui/src/brand/logo.css`), about 1.6 s, plays when `<Logo />` appears and on click. Still transform and opacity only, and reduced motion shows the last frame. Renders for every logo type come from `pnpm brand:intro` into `brand/intro/`.
- Second exception (owner's choice, 2026-12-22): the onboarding scenes (`apps/launcher/src/screens/onboarding/`) and the launch scene (app start and entering Big Picture, `apps/launcher/src/launch/`) are choreographed: longer moves, idle drift on the Depot features, cover trails. Transform and opacity only, never blocking input for long, the launch scene skipped by any key, click or button, and all of it off with Settings, Appearance, "Reduce motion" (`data-motion="reduce"` on `<html>`) or the system setting.

## Layout

- Shell: left sidebar (Home, Discover, Library, Downloads, Requests when a Depot is linked, Settings), top bar with search (`Ctrl+K`, Steam-style results with capsule art), main region over the ambient backdrop. Sidebar collapses to icons when narrow.
- Library and game pages share Steam's library layout: a filterable game list on the left.
- Settings: a sidebar of sections, each with an icon.
- Store and platform names show their logo (Simple Icons, monochrome in the text colour); brands without one get a Lucide icon.
- Home and Discover: horizontal cover rows with a title and **See all**, scrolled by wheel, drag, arrow keys and controller.
- Library: 2:3 cover grid with filter bar (platform, store, installed, genre, tags, playtime, sort) and a list view. Filters live in the URL.
- Game page: one component for every entry point. Hero with logo, then Steam's action bar (Play, last played, playtime, badges), then overview, stats, tags, requirements and dependencies, versions, community.
- Downloads: current download with live bandwidth graph, speed, ETA, size, pause, resume, cancel; reorderable queue; completed and failed; speed limit and schedule.
- Every view has loading (fixed-size skeletons), empty, error and success states.

## Copy and behaviour

Sentence case. Buttons are verbs (**Install**, **Play**, **Request game**). Errors say what happened and what to do, no apologies or exclamation marks. Escape closes the top layer, Back restores scroll, real links where it applies, a double click on **Install** never queues twice, search is instant with highlights, filters and sort are remembered.

## When a screen is done

Check it at 1280 x 800 and 1920 x 1080, keyboard only, dark theme, and with a controller for Big Picture. Then answer in one line each: the one memorable thing on the screen, and what you removed.
