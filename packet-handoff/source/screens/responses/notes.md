# Environment responses

`responses` shows one independent result per environment. The saved Preview order example uses With coupon for all targets. Development returns a quote, Staging includes a low-stock warning and Production rejects the coupon. The displayed JSON, times and byte counts illustrate a completed run.

## Review before sending

1. Send to multiple… or ⇧⌘Enter in `request` opens `targets`. Show the method, payload name, environment names, resolved hosts, variables used and auth type. Default to the current non-production target only. Arrow keys move, Space checks a row, Escape cancels. Select two or three distinct targets for this layout. Production requires explicit selection. The global single-target environment never changes here.
2. Resolve each target using its own variables, credential references and cookie jar. Show missing values per row. Disable Run until every URL, header and required value is valid. Flag duplicate resolved destinations. Allow inspection of each final request with secrets hidden. Keep the chosen payload template fixed; indicate any substitutions that change payload bytes.
3. Show exactly how many sends will occur. Require explicit confirmation for a production target or a potentially mutating method, naming method and hosts. Confirmation defaults to Cancel. Do not run on opening, changing a selection or pressing a shortcut twice. Never automatically replay writes.
4. Snapshot the request and selected payload once. On confirmation, dispatch one independent request per environment concurrently. Isolate auth and cookie updates per environment, even for shared hosts. Keep results in selection order, regardless of completion order.

## Reading results

- Each column starts with its environment, resolved host, status, elapsed time and bytes. Show pending and Cancel per target. Leave successful panes usable if another fails. A transport failure shows its cause and elapsed time in place of the body. An HTTP error keeps the actual response. Cancellation cannot undo a server-side change.
- Each pane owns its Body, Headers and Cookies selection, Pretty/Raw mode, scroll position and search. Preserve the response's own field order. A user can inspect Staging headers while both other bodies remain visible. Display metadata for binary data. The summary counts HTTP and transport outcomes only; each environment can return its own data and schema.
- Option+1–3 focuses a pane. ⌘F searches within its active tab. Expand to inspect one response and Escape to restore all panes with their positions intact. Copy takes the selected environment's response text without line numbers. Mask sensitive headers and cookies.
- Edit targets, the environment selector and the payload selector return to review. Run again also reviews the displayed snapshot before dispatch. Keep prior results until confirmation. If a request has changed since this run, offer to load current edits explicitly.
- Escape dismisses the innermost overlay first. Back or Escape from results restores `request`. Confirm cancellation of pending work on exit. Do not merge these results into the editor's single-send history.
