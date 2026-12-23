# 03 — Multiple environments

Status: In progress

**Problem:** Repeating a send could accidentally change production data.

**Decision:** Review targets before every run, leave Production unchecked, and require confirmation showing the number of requests.

**Problem:** Two environment names can point to the same endpoint.

**Decision:** Compare normalized URLs and ordered query fields before adding API keys, and block duplicate destinations.
