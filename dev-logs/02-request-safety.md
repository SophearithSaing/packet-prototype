# 02 — Request safety

Status: Planned

**Problem:** Two environments can share a host, so one could accidentally use the other's login.

**Decision:** Keep credentials and cookies separate for each environment, even when the host is the same.
