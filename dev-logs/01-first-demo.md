# 01 — First demo

Status: In progress

**Problem:** Switching payloads could lose edits or show the wrong response.

**Decision:** Keep edits and cursor position per payload, and save its last response separately for each environment.

**Problem:** The first demo needs real HTTP without sending test data to a remote server.

**Decision:** Allow local HTTP only and disable proxies, redirects and automatic retries.

**Problem:** A reply can arrive after the user edits a payload or switches tabs.

**Decision:** Match each reply to its original send and mark it as previous if the inputs changed.

**Problem:** A broken file or a second window could overwrite saved requests.

**Decision:** Check the SQLite file version and saved revision before writing, and leave unreadable files alone.

**Problem:** A user can edit a request while it is being saved.

**Decision:** Mark only the saved revision as clean and keep the tab open if newer edits exist.

**Problem:** Deleting a collection can remove requests that are still being edited.

**Decision:** Require its request tabs to be closed and show how many items will be removed before confirming.

**Problem:** Formatting a response can change what gets copied.

**Decision:** Keep the original bytes for copying text and mask received cookies until the user reveals them.
