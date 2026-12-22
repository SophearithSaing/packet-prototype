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

**Exit:** A keyboard-only walkthrough reaches all 12 screens. Shortcut changes update hints everywhere. History inspection and session restore never dispatch network traffic.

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
