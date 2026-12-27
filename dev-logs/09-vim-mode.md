# 09 — Vim mode

Status: Completed

**Problem:** A pending Vim command could change the wrong payload after focus moves.

**Decision:** Limit Vim mode to editable text and JSON bodies and JWT claims, and cancel pending commands when focus changes.

**Problem:** Replacing a quoted value takes several keystrokes but should undo in one step.

**Decision:** Group the initial change and native text input in the editor’s undo history until Escape or focus loss.

**Problem:** Enabling Vim from the palette could save unrelated changes to an open request.

**Decision:** Save only the preference using the same workspace transaction as Settings, then apply it to all open editors.

**Problem:** Repeating an insertion lost edits made with Backspace or Delete across the starting position.

**Decision:** Record the replacement text and the number of characters removed on each side so repeat also works with multibyte text.

**Problem:** The editor’s blinking caret showed through the Vim block cursor.

**Decision:** Hide the caret only while drawing the focused editor’s Normal or Visual block, and keep the usual caret in Insert mode and prompts.
