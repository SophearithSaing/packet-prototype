# 06 — Collection import

Status: In progress

**Problem:** Imported files can contain scripts, credentials and unsupported requests.

**Decision:** Preview supported requests and warnings before saving a new collection atomically, without running scripts or storing embedded credentials.

**Problem:** A collection can refer to secrets from another environment.

**Decision:** Keep variable references, discard source variable values and require target verification before sending imported requests.
