# 04 — Navigation and settings

Status: In progress

**Problem:** After a shortcut changes, menus and the command palette could still show the old keys.

**Decision:** Use one shared list of shortcuts for keyboard actions, menus, hints and the command palette.

**Problem:** A server can echo credentials into a response.

**Decision:** Keep up to 200 redacted history records, omit bodies from disk and limit in-memory body previews to 128 KiB for the latest 20 completions.

**Problem:** A redirect or a reused connection could carry a security exception to another destination.

**Decision:** Follow only same-origin reads without supplied headers, credentials, cookies or bodies, and use a separate connection for each confirmed local TLS exception.

**Problem:** Saving a history draft before verifying its target could lose the warning on restart.

**Decision:** Save the pending check with the draft and block both send paths until the user confirms the target.
