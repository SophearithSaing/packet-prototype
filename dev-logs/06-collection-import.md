# 06 — Collection import

Status: In progress

**Problem:** Imported files can contain scripts, credentials and unsupported requests.

**Decision:** Preview supported requests and warnings before saving a new collection atomically, without running scripts or storing embedded credentials.

**Problem:** A collection can refer to secrets from another environment.

**Decision:** Keep variable references, discard source variable values and require target verification before sending imported requests.

**Problem:** OpenAPI references can point to other files or remote hosts.

**Decision:** Follow only bounded chains of local document pointers and warn about skipped references.

**Problem:** A file can finish loading after the user has changed formats or cancelled.

**Decision:** Let the dialog own the loading task and discard pending results when the selection changes or the dialog closes.

**Problem:** A field can have an ordinary name even when its schema marks it as confidential.

**Decision:** Omit literal Postman secret fields and OpenAPI password and write-only values, including those described by local schema references.
