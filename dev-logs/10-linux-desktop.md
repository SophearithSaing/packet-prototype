# 10 — Linux desktop

Status: Completed

**Problem:** Launching Packet from the application menu must work even when the desktop session has a different search path from the terminal.

**Decision:** Use the installed executable’s absolute path and match the desktop entry and icon to Packet’s existing window ID.

**Problem:** Updating or uninstalling Packet could overwrite another program or remove a user's edits.

**Decision:** Record checksums for installed files and only replace or remove copies that still match.
