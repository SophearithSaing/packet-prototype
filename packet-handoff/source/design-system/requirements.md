# Design-system expectations

The supplied values are a starter, not an approved design. Set `status` in `spec.json` and `project.json` to `draft` or `ready` when appropriate. Never imply that starter values were user-approved.

## Brand identity

Brand identity belongs to this design system, not to mock screens. **Do not create a brand screen, add a brand board to `project.screens`, or put identity documentation in app navigation.** Workbench provides **Design system → Brand identity** from structured data in `spec.json`; no custom specimen HTML is needed.

Preserve supplied/approved branding. For a new identity, create a distinctive mark and intentional wordmark matched to the product; prefer editable SVG, keep dependencies local, and provide appropriate background/monochrome variants and an app-icon adaptation when relevant. Artwork is not an implicit request for install configuration, dependencies or image generation.

Keep artwork and a usage guide together in `design-system/brand/`. The guide (`README.md`) covers concept, asset inventory, typography (including live/embedded/outlined text), clear space, minimum sizes, background/color restrictions, misuse and accessibility. Summarize the identity in the project README.

In `spec.json`, author `brandIdentity` with: `name`, `concept`, `documentation` (project-relative Markdown guide path), `wordmark` (`text`, `family` as a `--ds-` token, numeric `weight`), `assets` (each has `name`, `kind`, `path`, `background`, `foreground`, `usage`) and `guidelines` (strings). Asset kinds are `mark` (symbol + live wordmark), `lockup` (complete signature artwork), and `app-icon`. Background/foreground reference existing `--ds-` color tokens. See the root `AGENTS.md` for a complete JSON example.

All brand references must live under `design-system/` and be listed in `project.sources`. This keeps original artwork and guidance in source exports; Workbench also exports a brand specimen per registered mode under `design-system/brand-<mode>.png`, separate from screen images. Review with the user, check small-size legibility and contrast, and verify exports. Do not imply trademark clearance or approval. Untouched starters may omit `brandIdentity`; do not invent a sample brand.

## Colors

Define brand, surface, content, border, and semantic-feedback roles. Store values in `tokens.css`; `spec.json` describes names and intended usage without duplicating color values. Verify normal text at 4.5:1 contrast and large text at 3:1. Pair status colors with labels or icons. Document dark mode only if requested.

## Typography

For every role define family, size, weight, line height, tracking, and purpose. Test long text and supported languages. Supply local font files and CSS in the project's source list if using fonts beyond the bundled DM Sans and Lora families.

## Foundations

Document spacing scale, padding, borders, corner radius, elevation, safe areas, responsive behavior, and touch targets (at least 44 × 44 CSS pixels for touch interfaces). Use tokens consistently.

## Components

Create reusable CSS under a project-specific scope. Specify buttons, fields, navigation, cards, badges, feedback, and overlays as needed. Include focus, disabled, loading, selected, validation, and destructive states. The workbench's components page is a baseline specimen, not a substitute for app-specific component design. Register any custom components stylesheet under `project.styles` and include it in `sources`.

## Screens

Use HTML fragments, not full documents or scripts. Each screen has its own folder containing `screen.html`, `screen.css`, and `notes.md`. Scope all screen-specific styles to `[data-screen="SCREEN_ID"]`. Use `--ds-` variables. Workbench owns the outer viewport, navigation, labels, zoom, and exports. Never change workbench source to add a screen.

Notes should describe the user's goal, entry/exit points, control behavior, validation, and relationships to other screen IDs. Do not silently invent live behavior in a static mockup.
