# 12 — Capture response values

Status: Completed

**Problem:** A sign-in response can supply a credential needed by other requests.

**Decision:** Save one local mapping per request and resolve its destination by variable name and type in each environment.

**Problem:** A captured secret could remain visible in raw responses, copies or history.

**Decision:** Extract on the HTTP worker, mask the preview before returning it and omit capture rules and response bodies from history.

**Problem:** A late response can overwrite a newer value or land in the wrong environment.

**Decision:** Track sends per environment and variable, discard superseded writes and commit each remaining update through the workspace writer.

**Problem:** Users need to configure a mapping before a response exists and check which request last set the value.

**Decision:** Let users enter a path or header in Captures, select or create a variable and inspect its source and update time in Manage environments.

**Problem:** A server can repeat a token without its Bearer prefix in an error message or response header.

**Decision:** Mask the token with or without the prefix on both successful and failed responses.
