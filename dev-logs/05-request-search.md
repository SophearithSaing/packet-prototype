# 05 — Explorer and request search

Status: In progress

**Problem:** The updated handoff renamed the symbol font and broke compilation.

**Decision:** Embed the new font from the handoff so the explorer and collection menus can use its added icons.

**Problem:** Finding a saved request in a collapsed folder requires knowing where it lives.

**Decision:** Search saved names and redacted path templates across collections, with separate actions to open a request or reveal it in the explorer.

**Problem:** Indexing full URLs could expose hosts, query values or credentials.

**Decision:** Extract paths directly from saved templates and mask likely credentials before matching or displaying them.

**Problem:** The shortcut for revealing a match normally sends the active request.

**Decision:** Give search its own keyboard focus and handle Enter and the reveal shortcut inside the dialog.

**Problem:** Revealing a different request can make it unclear which request is open.

**Decision:** Keep the teal bar on the active request and move a separate focus ring to the revealed row.
