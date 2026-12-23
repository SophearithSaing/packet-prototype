# 03 — Multiple environments

Status: In progress

**Problem:** Repeating a send could accidentally change production data.

**Decision:** Review targets before every run, leave Production unchecked, and require confirmation showing the number of requests.

**Problem:** Two environment names can point to the same endpoint.

**Decision:** Compare normalized URLs and ordered query fields before adding API keys, and block duplicate destinations.

**Problem:** A slow response can arrive after another target finishes or a new run starts.

**Decision:** Give each run an ID and keep each target’s task and response in its original column.

**Problem:** The Linux confirmation prompt clipped the destination list and missed keyboard input.

**Decision:** Show the destinations in a scrollable dialog with keyboard focus on Cancel.

**Problem:** Masking a numeric secret made valid JSON fail review.

**Decision:** Validate the resolved payload and use the masked copy only for display.
