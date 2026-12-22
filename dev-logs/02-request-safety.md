# 02 — Request safety

Status: In progress

**Problem:** Two environments can share a host, so one could accidentally use the other's login.

**Decision:** Keep credentials and cookies separate for each environment, even when the host is the same.

**Problem:** Substituting a value into an encoded query can change its meaning or add another parameter.

**Decision:** Decode rows for editing, substitute each name and value separately, then encode them once.
