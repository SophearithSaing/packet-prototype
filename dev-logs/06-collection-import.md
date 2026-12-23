# 06 — Collection import

Status: Planned

**Problem:** Imported files can contain scripts, credentials and unsupported requests.

**Decision:** Preview supported requests and warnings before saving a new collection atomically, without running scripts or storing embedded credentials.
