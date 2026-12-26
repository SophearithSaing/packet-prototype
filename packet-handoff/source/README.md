# Packet

Packet is a desktop HTTP client for developers and QA engineers who switch between saved requests, test data and deployments. These eighteen static mockups propose a GPUI desktop interface at 1440 × 900 logical pixels.

## Screen map

| Task                                        | Entry point                  | Design                                                  |
| ------------------------------------------- | ---------------------------- | ------------------------------------------------------- |
| Start without a collection                  | First launch                 | [Empty workspace](screens/empty/notes.md)               |
| Create a request, collection or folder      | ⌘N or plus                   | [Create new](screens/create/notes.md)                   |
| Import Postman or OpenAPI                   | ⇧⌘I or collection menu       | [Import collection](screens/import-collection/notes.md) |
| Export Postman or OpenAPI                   | Collection menu or palette   | [Export collection](screens/export-collection/notes.md) |
| Find a saved request by name or path        | ⌘P or explorer search        | [Search requests](screens/search/notes.md)              |
| Edit a case and send it                     | Collection or open tab       | [Request editor](screens/request/notes.md)              |
| Edit a body or JWT payload with Vim keys    | Settings → Keyboard or ⌘K    | [Vim mode](screens/vim/notes.md)                        |
| Change credentials                          | Auth tab                     | [Authentication](screens/auth/notes.md)                 |
| Sign a token from a secret and JSON claims  | Auth → JWT                   | [Generate JWT](screens/jwt/notes.md)                    |
| Save a response field to a variable         | Captures tab                 | [Capture response values](screens/captures/notes.md)    |
| Edit query and header rows                  | Params or Headers tab        | [Parameters and headers](screens/fields/notes.md)       |
| Inspect a previous send                     | History tab                  | [Request history](screens/history/notes.md)             |
| Search or run an action                     | ⌘K                           | [Command palette](screens/palette/notes.md)             |
| Pick several destinations                   | ⇧⌘Enter                      | [Environment picker](screens/targets/notes.md)          |
| Inspect independent results                 | Confirm the selected targets | [Environment responses](screens/responses/notes.md)     |
| Edit variables and secrets                  | ⇧⌘E or an environment row    | [Environment manager](screens/environments/notes.md)    |
| Inspect and edit stored cookies             | Toolbar Cookies              | [Cookie manager](screens/cookies/notes.md)              |
| Set preferences, shortcuts or network rules | ⌘, or toolbar Settings       | [Settings](screens/settings/notes.md)                   |

## Workflows

1. **Open** a request in `request` from a collection, request search, history or the command palette. Set the environment, edit the URL, params, headers or authentication, and inspect cookies for that target.
2. **Try another case.** Choose Body and add, duplicate or switch a named payload. A tab keeps its own body, media type, undo history, cursor and last response per environment. Other request settings are shared. Send only the active payload.
3. **Send to multiple environments.** Review the destinations, then send the selected payload once per target. `responses` shows each result in its own pane. Inspect bodies, headers and cookies independently. Return to the original editor without changing the single-send target.
4. **Move collections.** Import and export Postman Collection v2.1 JSON and OpenAPI 3.0/3.1 JSON or YAML. The preview reports unsupported items. OpenAPI can carry named body examples; Postman exports can split payloads into separate requests. Exclude credentials and generated tokens.
5. **Sign JWTs.** In `jwt`, configure an HMAC algorithm, a signing secret and a JSON claims object. The intended GPUI client signs locally for each destination. Keep JWT claims separate from the HTTP request body. The mockups use masked fixtures.
6. **Use Vim keys.** Enable Vim mode in Settings → Keyboard or the command palette. Start in Normal, press `i` to insert or `v` to select, and Escape to return to Normal. F6 changes panes. `:w` saves the request; ⌘Enter sends it.
7. **Reuse a response value.** In `captures`, enter `data.access_token`, choose the `api_token` secret and save the Sign in request. Each successful sign-in updates only the responding environment. Preview order already references `{{api_token}}` in `auth`.

See [editor behavior](screens/request/notes.md) and [environment responses](screens/responses/notes.md) for shortcuts, validation, failures and secret handling. Example responses are fixtures; these previews make no network calls.

## GPUI handoff

- Use one window with a root focus scope, a title toolbar, a replaceable center view and a shortcut strip. Keep platform title controls and drag insets in the native window chrome. The responses view takes the center width and preserves the editor entity. Give each result its own tab state, search and scroll handle keyed by environment ID.
- Nine overlays share a dimmed, inert copy of the request workspace in the static exports. In GPUI, render one editor behind the active dialog, suspend its shortcuts and focus the modal. Return to the originating control when dismissed. In nested flows, close the innermost dialog first. Only the counted Send action in target review can dispatch multiple requests.
- Give the collection tree, tab strips, URL field, body buffers and response panes their own focus handles. Bind actions in context; editors own ordinary typing and text navigation. Show the same bindings in menus and the command palette. Use the platform primary modifier (⌘ here, Ctrl on Windows/Linux); use Alt for Option. Restore the triggering control on Escape.
- Keep saved request, payload and environment IDs stable through renames. Dispatch I/O off the UI thread; associate completions with immutable snapshots and a run ID. Cancel stale tasks on close. Use virtualized tree rows and code lines, shared measured gutters and a separate selection layer. Keep the two buffers independently scrollable.
- Use resizable panes with 1 px separators and larger invisible grab areas. Below 1180 px collapse the sidebar first, then stack editors below 940 px. When three 420 px response panes cannot fit, scroll horizontally and bring the focused environment into view. Shortcut hints yield to content at larger system text sizes.
- Desktop target-size exception: compact tabs, toolbar icons and tree rows intentionally use 24–43 px targets for mouse and keyboard. Workbench flags these against its 44 px touch guideline. A touch layout would need larger targets and additional spacing.

## Proposed design system: graphite and teal

The interface should answer three questions at a glance:

- **What will run?** One graphite button identifies Send or Run again. The outlined Send to multiple… action opens the environment picker.
- **Where am I?** A short teal bar on the folder guide marks the active request. Search results use a straight left edge and a square selection fill. A separate 2 px focus ring follows the keyboard. Moving focus to the response leaves the selected payload visible.
- **What came back?** Show the environment, resolved host and HTTP status above each response. Green marks success and red marks failures. Keep syntax colors consistent across all panes.

Use neutral gray navigation, white code panes, 1 px dividers, 3–6 px control radii and 12 px dialog corners. Inter at 13–14 px keeps controls compact. JetBrains Mono at 14 px with 25 px line spacing leaves room to scan nested JSON. In the three-column view use 13.5/23 px. The spacing scale follows 4 px increments.

The folded teal P represents a packet split into layers. Pair the symbol with the live Inter 720 wordmark in the toolbar; use the graphite tile for the operating system. [Artwork and rules](design-system/brand/README.md). Inter, JetBrains Mono and a Google Material Symbols Outlined subset are bundled with their licenses.
