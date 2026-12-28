# Packet — Rust + GPUI development plan

**First demo:** Open an empty workspace, create a POST request, switch between two named JSON payloads, send one to a local test server, and inspect the response. Switch back and confirm the other payload still has its own edits, cursor and result.

**Prototype milestone:** Send that same payload to two or three reviewed environments. Inspect each response independently, then return to the unchanged editor. This is the main workflow to prove before finishing history, search and preferences.

The [handoff](packet-handoff/README.md) is a draft. Use the [workflow and GPUI guidance](packet-handoff/source/README.md) and individual screen notes for behavior, [design specification](packet-handoff/source/design-system/spec.json) and shared CSS for measurements, and [screen index](packet-handoff/screens.json) for visual comparisons. Keep the original export intact. The Storefront API examples belong in test fixtures only.

## Proposed implementation

Start with a Rust 2024 Cargo workspace. Test Linux first on the available development host; keep platform-specific code behind adapters. These are engineering proposals, including the persistence and HTTP libraries.

| Crate             | Responsibility                                                                                                                              | Initial choices                                                                                     |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `packet-core`     | Request and payload models, validation, variable substitution, redaction, review and run state transitions. No GPUI or network dependency.  | Typed IDs, `serde`, `serde_json` with order preservation, `url`, `http`                             |
| `packet-services` | HTTP execution, scoped cookie jars, workspace migrations, history, settings and OS credentials. Implement replaceable interfaces for tests. | Tokio, `reqwest` with rustls, `cookie_store`, SQLite via `rusqlite`, `keyring` with native backends |
| `packet-app`      | Native window, GPUI entities, actions, inputs, theme, dialogs and service integration.                                                      | `gpui` and `gpui_platform` 0.3.0; evaluate `gpui-component` 1.1.0 for text editing                  |

### State ownership

- **Window:** `Workspace` owns the toolbar, shortcut strip, editor, optional history/results view and a stack of dialogs. Keep the editor entity alive while another view occupies the center. Each dialog remembers its invoking focus handle, blocks underlying actions and closes innermost first.
- **Request:** Stable IDs survive renames and reordering. A request owns method, URL template, ordered query/header rows and auth. Each payload owns its name, body and media type. Retain a buffer entity per open payload for undo, cursor, selection and scroll. Keep at least one payload.
- **Single send:** Key the last result by request, payload and environment, with a separate scope for literal URLs without an environment. Track input revisions so edits mark an existing result as previous. Associate each pending slot with a run ID; ignore late events for closed or superseded slots.
- **Multiple sends:** A run owns the reviewed template snapshot, ordered target IDs and one `ResponsePane` per environment. Each pane owns status, tab, search, wrapping, display mode and scroll. Keep this state separate from single-send results and history.
- **I/O:** Run HTTP futures on a shared Tokio runtime. Use a dedicated database worker and move blocking credential operations off the UI thread. Pass owned events back to GPUI through a channel; update live entities on the UI thread. Retain cancellation handles for each target. Bound response buffering and show any truncation or omission.

### Send rules shared by every entry point

1. **Prepare.** Freeze the selected case and shared inputs. Resolve variables, credentials and cookies per destination. Validate scheme, URL, headers, body format, conflicts and required values. Produce a masked preview and a private, short-lived transport representation. Invalidate review when relevant inputs change.
2. **Authorize.** Single sends to Production using unsafe methods require confirmation naming the method and destination. Multiple sends require two or three distinct valid destinations. Preselect only the current non-production environment. Always start Production unchecked, including on reruns. Warn for Production or unsafe methods, show affected hosts and payload substitutions, and default to Cancel. Only explicit activation of **Send N requests** can start a multi-send.
3. **Execute.** Consume the authorization once. Start one task per selected target concurrently. Disable automatic retries of writes. Control redirects explicitly so credentials, secret query values, cookies and secret-bearing bodies cannot leak across origins. Always verify Production TLS. Cancellation stops local work and cannot undo a server change.
4. **Inspect.** Preserve HTTP error bodies; distinguish cancellation, timeout, DNS and TLS failures. Keep original response bytes separate from formatted views. Mask sensitive data by default. Redact before logging, copying cURL, exporting or saving history. Never persist resolved credentials in workspace data. Block secret saves if the OS credential store is unavailable.

## Delivery sequence

Keep one file per milestone in [dev-logs/](dev-logs/). Use `NN-short-name.md`. Record each problem and decision in plain language, one sentence each. Update the status as work progresses.

### 0. Prove the native window and editor

- Create the workspace, pin the GPUI pair and commit `Cargo.lock`. Start with `gpui_platform::application()` and enable `wayland` and `x11` on `gpui_platform` for Linux. Verify the build and launch on a real display. This host has Rust 1.100.1; `pkg-config` could not locate xkbcommon, Wayland client, XCB, Fontconfig or Vulkan metadata. Check actual linker requirements before installing development packages.
- Load the [brand assets](packet-handoff/source/design-system/brand/README.md), Inter, JetBrains Mono and symbol subset locally with their licenses. Test Inter WOFF2 loading; use a licensed native TTF if needed. Implement the light theme from [Packet tokens](packet-handoff/source/design-system/tokens.css).
- Test a URL field, two editable buffers and a read-only response. Check IME composition, Unicode selection, clipboard, undo, indentation, measured gutters, independent scrolling and large documents. Verify the component library can satisfy these requirements before committing to it.

**Exit:** A native window renders a representative editor. Switching buffers preserves undo and selection. A large response scrolls without blocking typing.

### 1. Build the first demo

Screens: [Empty workspace](packet-handoff/source/screens/empty/notes.md) · [Create](packet-handoff/source/screens/create/notes.md) · [Request](packet-handoff/source/screens/request/notes.md)

- Load a versioned local workspace. Distinguish first launch, closed tabs with recent requests, and storage failure. On failure offer Retry and preserve unreadable data. Support local drafts, collections, nested folders, unique names, save and dirty-close prompts.
- Build the resizable explorer, request tabs, method/URL row, body tabs and split response inspector. Implement add, duplicate, rename, reorder and delete with safeguards. Start with JSON and text, formatting and line/column errors. Keep invalid JSON sendable via explicit text mode.
- Wire a loopback-only transport for this milestone. Implement Send/Cancel, “No response yet”, previous results, elapsed time, bytes, Body/Headers/Cookies, Pretty/Raw, Find, Copy, Wrap and Expand. Use deterministic fixtures for delayed responses, binary data, 200 and 422.

**Exit:** Complete the first demo by keyboard. Verify exactly one request with the active body reached the server. Saving, reopening, switching tabs and restoring the app produce zero sends.

### 2. Prepare real requests safely

Screens: [Params and headers](packet-handoff/source/screens/fields/notes.md) · [Auth](packet-handoff/source/screens/auth/notes.md) · [Environments](packet-handoff/source/screens/environments/notes.md) · [Cookies](packet-handoff/source/screens/cookies/notes.md)

- Synchronize URL and query rows, preserving order, repeated keys and disabled entries. Encode once after substitution. Reject invalid header names and line breaks. Include generated headers in counts. Add URL-encoded and multipart bodies and flag content-type conflicts.
- Support inherited, none, Bearer, Basic and API-key auth. Lock generated headers, detect Authorization conflicts and warn on query credentials. Separate inspecting an environment from setting it active. Duplication excludes secret values and jars.
- Manage cookie eligibility, expiry, public suffixes, Secure, SameSite and duplicate tuples. Explain exclusions. Isolate jars even for environments sharing a host. Keep received cookies separate from stored cookies. Implement redirect, TLS and production safeguards before enabling non-loopback requests.

**Exit:** Two local environments sharing a host cannot exchange credentials or cookies. Test missing variables, unavailable credential storage, cross-origin redirects and rejected production confirmation. Inspect stored records, errors and copied commands for test secrets.

### 3. Deliver the multi-environment prototype

Screens: [Target review](packet-handoff/source/screens/targets/notes.md) · [Environment responses](packet-handoff/source/screens/responses/notes.md)

- Open review from the editor or results. Provide per-row validation, masked previews and a nested environment repair flow. Revalidate after changes. Preserve prior results until confirmation. Run again reviews the displayed snapshot; loading current edits is explicit.
- Render columns in selection order regardless of completion order. Support independent cancellation, pane focus, search, expansion and outcome counts. Confirm cancellation before leaving pending work. Back restores the original request, payload, cursor, scroll, environment and single result.

**Exit:** With three local targets, complete one successfully, receive a 422 on another and cancel the third. Verify independent panes and unchanged single-send history. Opening review, pressing Enter on the list, repeating the shortcut, cancelling or choosing duplicate destinations must produce zero sends.

### 4. Finish navigation and preferences

Screens: [History](packet-handoff/source/screens/history/notes.md) · [Palette](packet-handoff/source/screens/palette/notes.md) · [Settings](packet-handoff/source/screens/settings/notes.md)

- Group redacted single-send snapshots by local day. Filter and inspect read-only entries. Open as an unsaved request, resolve secrets again and warn on missing targets. Confirm history deletion independently of saved requests.
- Search local labels and paths only. Route palette actions through the same contextual actions as menus and shortcuts. Explain unavailable actions. Multi-send always opens review.
- Save startup behavior, editor size, shortcut overrides and future network defaults. Reject conflicting bindings and timeouts outside 1–300 seconds. Limit any TLS exception to explicitly confirmed local development hosts for the session. Preserve edits on save failure.

**Exit:** A keyboard-only walkthrough reaches the original 12 screens. Shortcut changes update hints everywhere. History inspection and session restore never dispatch network traffic.

### 5. Update the explorer and add request search

Screens: [Request](packet-handoff/source/screens/request/notes.md) · [Search requests](packet-handoff/source/screens/search/notes.md) · [Palette](packet-handoff/source/screens/palette/notes.md)

- Restore the build with the updated Material Symbols font. Add the collection menu and mark the active request with a teal bar on the folder guide. Keep keyboard focus visually distinct.
- Open search with Primary+P, the explorer search control, `/` in the explorer or a query carried over from the palette. Show recent requests for an empty query. Search saved names and redacted path templates across collapsed folders. Exclude query values, headers, bodies, tokens and environment values.
- Rank name matches first and break ties by recency. Support sorting by name or recency, combined method and collection filters, and stable selection by request ID.

**Exit:** Build and launch on Linux. Find a request in a collapsed folder, open it with Enter and reveal it with Primary+Enter without replacing the active editor. Verify Escape restores focus, private fixture values never match and search actions send nothing.

### 6. Import collections

Screens: [Import collection](packet-handoff/source/screens/import-collection/notes.md) · [Empty workspace](packet-handoff/source/screens/empty/notes.md) · [Palette](packet-handoff/source/screens/palette/notes.md)

- Open import from the empty workspace, collection menu, palette or Primary+Shift+I. Accept one local file by picker or drop. Detect Postman Collection v2.1 JSON or OpenAPI 3.0/3.1 JSON or YAML off the UI thread.
- Preserve Postman folders, request fields and compatible auth references. Group OpenAPI operations by first tag, support server selection or `{{base_url}}`, and turn named body examples into payload tabs. Resolve only references within the document.
- Preview counts, skipped items and missing variables. Ignore embedded credentials and never execute scripts. Validate the collection name and usable requests before creating a new collection in one transaction.

**Exit:** Import fixtures for each format and reopen them after restart. Verify malformed input, duplicate names, cancellation and failed writes leave existing data intact. Check that import makes no network calls and stores no embedded credentials.

### 7. Export collections

Screens: [Export collection](packet-handoff/source/screens/export-collection/notes.md) · [Request](packet-handoff/source/screens/request/notes.md) · [Palette](packet-handoff/source/screens/palette/notes.md)

- Export a saved collection from its menu or the palette. Prompt before including unsaved edits. Preview the exact redacted file, flag possible inline secrets and explain unsupported settings.
- Preserve folders in Postman v2.1 JSON and offer one request per payload or just the active payload. For OpenAPI 3.0/3.1 JSON or YAML, map folders to tags and payloads to named examples. Resolve method/path conflicts and validate against the selected version before writing.
- Keep variable placeholders. Exclude credentials, tokens, cookies, history and environment values. Use native Save As, confirm replacement and preserve selections on failure or cancellation.

**Exit:** Validate and reimport representative exports in each format. Check the expected folder, operation and payload mappings, compare preview with file contents and verify private fixture values are absent. Cancelling replacement preserves the original file.

### 8. Generate JWTs per environment

Screens: [Authentication](packet-handoff/source/screens/auth/notes.md) · [Generate JWT](packet-handoff/source/screens/jwt/notes.md) · [Target review](packet-handoff/source/screens/targets/notes.md)

- Keep the JSON claims editor separate from HTTP bodies. Use an established JWT library for local HS256, HS384 and HS512 signing. Resolve signing keys from the OS credential store or secret variables and validate key length for the chosen algorithm.
- Resolve claims per environment. Default automatic expiration to 15 minutes from signing and respect explicit numeric `exp` values. Mask previews, support temporary reveal and explicit copy, and invalidate stale previews.
- Validate every selected target before dispatch. Sign separately for each destination and supply one Bearer header. Export JWT auth as bearer auth without signing material.

**Exit:** Verify signatures and expiration with test keys and a controlled clock. A missing key or invalid claims on one selected target block the whole run. Preview and copy send nothing. Check history, logs, search and exports for signing keys and generated tokens.

### 9. Add optional Vim editing

Screens: [Vim mode](packet-handoff/source/screens/vim/notes.md) · [Settings](packet-handoff/source/screens/settings/notes.md) · [Palette](packet-handoff/source/screens/palette/notes.md) · [Generate JWT](packet-handoff/source/screens/jwt/notes.md)

- Persist one preference shared by Settings and the palette, off by default. Apply it only to editable JSON and text bodies and JWT claims. Show the mode, cursor shape, contextual hints and searchable shortcuts.
- Implement the handoff keymap for Normal, Insert, Visual, search and command prompts. Support counts, motions, text objects, undo, redo and repeat. Keep command history and yanked text out of persistent storage.
- Cancel pending commands on focus changes and preserve each buffer's cursor, scroll and undo history. F6 leaves the editor. Suspend send shortcuts in prompts and retain existing safeguards for explicit sends.

**Exit:** Change a quoted value with `ci"`, undo it in one step, switch payloads mid-command and verify independent editor state. Test `:w`, search, focus changes and ordinary typing with Vim disabled. No Vim command sends a request. Complete a keyboard-only walkthrough of all 17 screens.

### 10. Install Packet on the Linux desktop

- Build the locked release executable and install it for the current user without sudo. Use the supplied launcher icon and match the desktop entry to the GPUI window on Wayland and X11.
- Support updates and removal without touching saved requests, settings, credentials or unrelated files.

**Exit:** Validate the desktop entry and icon, launch from the desktop outside the checkout, save and reopen a request, then verify that updating and uninstalling preserve the workspace.

### 11. Distribute a Linux package through GitHub Releases

- Build a versioned `amd64` Debian package for Ubuntu 24.04 and Zorin OS 18 with the release executable, launcher, icon, licenses and runtime dependencies.
- Attach the package to a matching GitHub release with short **Changes** and **Fixes** bullet lists. Keep publishing separate from local builds.

**Exit:** Check dependency resolution, installation, launch, upgrade and removal with an isolated workspace. Verify the release tag, notes and downloaded package against the local build.

### 12. Capture response values

Screen: [Captures](packet-handoff/source/screens/captures/notes.md)

- Save a JSON path or header mapping with the request and reuse the destination variable on a later send. Keep rules local and warn on export.
- Apply only completed 2xx results to the environment selected at dispatch. Mask credentials, record successful updates and warn when a refresh fails.

**Exit:** Verify setup without a response, save and removal, secret and text reuse, independent target writes, failed and superseded updates, restart and redaction.

### 13. Install Packet on Windows

- Embed the app icon and hide the console for release builds.
- Install from source for the current user with a Start menu shortcut. Keep the workspace and credentials when removing Packet.

**Exit:** Verify the icon and console behavior in a Windows 11 x64 release build, launch the offline demo, and check installation, update, removal and reinstallation.

## Verification throughout development

- **Layout:** Compare at 1440 × 900 logical pixels against the 3× exports. Start with a 56 px toolbar, 264 px explorer, 44 px request tabs and 36 px footer. Keep native title controls, 1 px dividers and wider resize hit areas. Collapse the explorer below 1180 px; stack editors below 940 px. Scroll results horizontally when 420 px per pane cannot fit. Test both sides of each breakpoint.
- **Rendering:** Use Inter 13–14 px and JetBrains Mono 14/25 px, or 13.5/23 px in three columns. Disable code ligatures, virtualize rows and code lines, and keep selection distinct from the 2 px teal focus ring. Test enlarged text, long URLs, missing glyphs and status labels without relying on color.
- **Input:** Use one action registry for keymaps, menus, palette and hints. Primary means Ctrl on Linux/Windows and Command on macOS. Test F6 group navigation, Tab within groups, editor-owned typing, Escape focus restoration, Primary+Enter for single send, Shift+Primary+Enter for review and contextual Alt+number navigation.
- **Automation:** Run formatting, Clippy and workspace tests in CI. Use pure Rust tests for validation and state transitions, local HTTP fixtures for wire behavior and races, temporary databases and fake credential stores for failure cases, and GPUI tests for focus and dispatch. Smoke-test real credential storage and windowing on each shipping OS.

## Decisions to settle before external use

| Decision                                              | Proposed starting point                                                                                                                                                                                                                  |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| How is Production identified, including literal URLs? | Store an explicit environment classification independent of its name. Treat unclassified destinations conservatively by confirming unsafe writes.                                                                                        |
| What makes two destinations duplicates?               | Compare normalized scheme, host, effective port, path and ordered query before injecting credentials. Reject identical endpoints even if environment IDs differ.                                                                         |
| What data survives restart?                           | Persist saved templates, settings and redacted single-send history. Keep cookie values and multi-run results in memory initially. Set response size, history retention and sensitive-body rules before enabling persistent body capture. |
| Which platforms ship first?                           | Validate Linux locally first. Confirm macOS and Windows release scope before packaging or promising native support.                                                                                                                      |
