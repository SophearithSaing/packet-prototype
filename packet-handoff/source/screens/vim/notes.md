# Vim mode

This state of `request` shows the With coupon body in Normal mode. The block cursor is on the S in `SAVE20`, line 14, column 14. For example, type `ci"` to change the contents of the quoted string, type `SAVE10`, then press Escape. Keep the quotes, revalidate JSON and mark the old response as previous. Saving and sending remain separate actions.

## Scope and focus

Enable Vim mode in `settings` → Keyboard or through `palette`. Default off. The preference applies locally to editable JSON and text request bodies and the JSON claims in `jwt`. In the claims editor, place the mode label next to the JSON label. Keep the URL, secret, other form fields, search inputs and read-only responses on their existing bindings.

On entry, place the cursor at the buffer's saved position in Normal mode. On focus loss, cancel pending operators and prompts, finish any insertion and preserve text, cursor, scroll and undo history per buffer. Switching payloads with Option+1–9 must never transfer a pending command to a new buffer. Turning Vim off restores ordinary editing at the same position.

## Editor keymap

| Mode    | Keys and effect                                                                                                                                                                         |
| ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Normal  | `h j k l` move; `w b e` move by word; `0 $` go to line edges; `gg G` go to first or last line. Accept counts such as `3j`.                                                              |
| Normal  | `d c y` take a motion or text object; `dd yy` operate on a line. `p` pastes, `x` deletes a character, `u` undoes, Ctrl+R redoes and `.` repeats the last change.                        |
| Insert  | Enter with `i a o` or a change operation. Type normally, including composed text. Tab indents. Escape ends the insertion as a single undo step and returns to Normal.                   |
| Visual  | `v` selects characters, `V` selects lines. Move to extend. `y` copies or `d` cuts and returns to Normal; `c` changes the selection and enters Insert. Escape cancels selection.         |
| Search  | `/` or `?` opens a forward or backward search in this buffer. Enter finds the match; `n N` step through matches. Escape cancels and restores the cursor. Report missing matches inline. |
| Command | `:` opens a prompt. Enter runs `:w` to save the request or `:<line>` to jump to a line. Reject unknown commands and invalid lines inline. Escape dismisses.                             |

Show the active mode as text and announce transitions. Use a block for Normal, a thin caret for Insert, and a square selection with an active endpoint for Visual. Swap the footer hints as the mode changes. For search and commands, use the editor status row for the prompt, restore validation and position on exit, and keep errors visible until the next action. Do not put command history or yanked text in persistent storage.

## Packet shortcuts

Escape cancels a pending sequence before any other action. In idle Normal mode it stays in the buffer; F6 and Shift+F6 move between panes. ⌘/ opens `settings` filtered to Vim shortcuts. ⌘K and ⌘P open `palette` and `search`. Overlays own all keystrokes until dismissed.

Keep ⌘S, ⌘Enter and ⇧⌘Enter for save, send and `targets` review, with the usual validation and production safeguards. Suspend send shortcuts while a prompt is open. Neither Enter alone nor any Vim command dispatches a request. Apply the platform primary modifier to Packet shortcuts; Ctrl+R stays a literal Vim binding. Unsupported sequences clear the pending operation and leave the buffer unchanged.
