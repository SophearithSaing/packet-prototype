# 08 — JWT authentication

Status: Planned

**Problem:** Environments can require different signing keys and claims for the same request.

**Decision:** Validate all selected destinations before sending and sign a fresh token locally for each one.
