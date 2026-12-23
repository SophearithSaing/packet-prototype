# 02 — Request safety

Status: Completed

**Problem:** Two environments can share a host, so one could accidentally use the other's login.

**Decision:** Keep credentials and cookies separate for each environment, even when the host is the same.

**Problem:** Substituting a value into an encoded query can change its meaning or add another parameter.

**Decision:** Decode rows for editing, substitute each name and value separately, then encode them once.

**Problem:** Saving a request could leave a password or session cookie in the workspace file.

**Decision:** Save secret references only, use the operating system’s credential store for their values and keep cookie jars in memory.

**Problem:** A remote destination or redirect could receive credentials without the user’s approval.

**Decision:** Require verified HTTPS outside loopback, confirm remote sends and production writes, and return redirects without following them.

**Problem:** Another request can change the session while a confirmation is open.

**Decision:** Capture eligible cookies during preparation and stop the send if they change before dispatch.

**Problem:** After switching environments, keyboard focus stayed on the selector and the send shortcut stopped working.

**Decision:** Return focus to the request URL when the switch finishes if the user is still on the selector.
