# Request editor

`request` opens on a saved POST in Storefront API → Orders. The With coupon payload has a valid JSON body and its last Development response. This is a design fixture.

## Related views

The workspace starts at `empty` on first launch. Plus opens `create`; History opens `history`. Params and Headers share `fields`, Auth opens `auth`, and Body returns to `request`. The command bar opens `palette`. Environment rows open `environments` (⇧⌘E). Cookies opens `cookies` and the gear opens `settings`. Send to multiple… opens `targets` before `responses`.

## Keyboard and focus

- ⌘K opens a searchable palette of collections, requests, environments and actions. ↑/↓ select; Enter opens; Escape dismisses. ⌘/ lists shortcuts. F6 and Shift+F6 cycle explorer, requests, address, request pane and response. Tab moves between controls in the current group. Use Enter or Space to activate buttons.
- ⌘B toggles the explorer. ⌘P or Search requests opens `search` across saved collections; `/` is a local alias in the explorer. Arrows move and expand folders, Enter opens a request, F2 renames, and Shift+F10 opens the row menu. The collection menu offers `import-collection` (⇧⌘I) and `export-collection`. History restores the request snapshot without resending. The plus menu creates a collection, folder or request. Keep delete separate and confirm collection removal.
- ⌘N opens a request, ⌘W closes the active one, Ctrl+Tab cycles open requests, ⌘L selects the URL and ⌘S saves. Prompt to save dirty drafts on close. The split control toggles horizontal or stacked editors. The code action copies a redacted cURL command.
- With a tab strip focused, use Left/Right to switch and Home/End for the limits. Option+1 through 9 selects a payload from anywhere in this view. In the default code buffer, Tab indents; Escape moves focus to its tab strip. ⌘F searches the focused pane.
- For modal editing, enable Vim mode in `settings` → Keyboard or `palette`. See `vim` for the editor state, per-buffer shortcuts and Escape behavior. F6 always provides a way out of the editor.

## Building a request

The method menu includes GET, POST, PUT, PATCH, DELETE, HEAD and OPTIONS. Params and Headers use editable, reorderable key/value rows with enable switches. Keep query edits and the URL in sync, including duplicate keys. The number on Headers counts enabled entries.

Auth supports inheritance from collection, none, Bearer token, JWT (`jwt`), Basic and API key (header or query). Show only the fields needed for the chosen scheme. Mask credentials, keep secrets in the OS credential store, and detect conflicting manual Authorization headers. Never forward credentials on cross-origin redirects.

The toolbar selector (⌘E) changes the single-send environment. The checked row tracks this choice. Each sidebar environment opens its variable editor; the plus adds an environment. Resolve `{{base_url}}` and other named variables against the selected environment. Identify missing variables and invalid URLs before sending. Keep secret values masked in UI, history, logs and copied commands.

Cookies opens the environment's cookie jar scoped to the resolved host. View, add, edit and remove entries; validate domain, path, expiry and Secure constraints. Apply eligible cookies on send, process Set-Cookie in the same jar, and list received cookies in Response → Cookies. Allow sending without stored cookies.

## Testing cases

- Body → plus creates a blank case. The payload menu offers Duplicate (⌘D in Body), Rename, Reorder and Delete. Require unique nonempty labels and confirm deletion of edited content. Keep one tab minimum. Overflow tabs scroll into view on selection.
- Store JSON, text, URL-encoded fields or multipart form data and the corresponding content type per tab. Format indents valid JSON. Syntax errors replace “Valid JSON” with a line and column link. Support intentionally malformed bodies via text mode. Switching case never sends, discards edits or copies a previous case’s result into the new one.
- ⌘Enter sends the active payload to the named target. Check for production writes before dispatch. Show the resolved destination and require confirmation for unsafe methods there. Replace Send with Cancel while pending. Before a first send, show “No response yet” and the Send shortcut. Mark older results when inputs change. Preserve the body for HTTP errors; distinguish them from timeout, DNS and TLS failures. Offer manual retry.
- Response switches between body, headers and received cookies. Pretty/Raw, Find, Copy, Expand and Wrap lines only change inspection. Copy uses the original data. Highlighted fields and secret-bearing headers require an explicit reveal.
- Send to multiple… or ⇧⌘Enter opens target review for the current case. After confirmation, show `responses` with an independent pane for each environment. Returning restores the selection, cursor, scroll and single-target response.
