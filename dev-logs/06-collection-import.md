# 06 — Collection import

Status: In progress

**Problem:** Imported files can contain scripts, credentials and unsupported requests.

**Decision:** Preview supported requests and warnings before saving a new collection atomically, without running scripts or storing embedded credentials.

**Problem:** A collection can refer to secrets from another environment.

**Decision:** Keep variable references, discard source variable values and require target verification before sending imported requests.

**Problem:** OpenAPI references can point to other files or remote hosts.

**Decision:** Follow only bounded chains of local document pointers and warn about skipped references.
