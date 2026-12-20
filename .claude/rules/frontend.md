---
paths:
  - "apps/**/src/**"
---

# Frontend (launcher UI and Depot admin UI)

- TypeScript `strict`, no `any`. Data from Tauri commands and the Depot API is validated with Zod or typed from `crates/core` through `ts-rs`.
- One component library shared by every app: `packages/ui`. Primitives first (button, input, card, dialog, tooltip, skeleton, empty state), then screens built from them. Search `packages/ui` before writing a component.
- Styling through the tokens in `packages/ui/src/tokens.css` only. No raw hex, no arbitrary colour values, no Tailwind default palette (it is removed).
- Tauri and Depot data through TanStack Query, never ad hoc fetches in `useEffect`.
- Virtualized lists and grids for the library and Discover rows. Images lazy-loaded with a fixed aspect ratio so nothing jumps.
- Semantic HTML, keyboard reachable, visible focus. Big Picture reuses every component with a controller: no mouse-only interaction.
- Every UI string goes through Fluent (`.ftl`), English and French. No hard-coded strings.
- Never add an npm package from memory: check the registry (publisher, downloads, last release) first.
