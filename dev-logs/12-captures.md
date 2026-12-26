# 12 — Capture response values

Status: In progress

**Problem:** A sign-in response can supply a credential needed by other requests.

**Decision:** Save one local mapping per request and resolve its destination by variable name and type in each environment.

**Problem:** A captured secret could remain visible in raw responses, copies or history.

**Decision:** Extract on the HTTP worker, mask the preview before returning it and omit capture rules and response bodies from history.
