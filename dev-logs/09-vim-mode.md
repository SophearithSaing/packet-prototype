# 09 — Vim mode

Status: Planned

**Problem:** A pending Vim command could change the wrong payload after focus moves.

**Decision:** Limit Vim mode to editable text and JSON bodies and JWT claims, and cancel pending commands when focus changes.
