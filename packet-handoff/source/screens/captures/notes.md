# Capture response values — proposal

The Captures tab in `request` maps `data.access_token` from Sign in to the existing `api_token` secret. A response is optional during setup. The response pane keeps its usual read-only view with masked credentials.

## Configure and reuse

1. Choose **JSON body** and type a path from the response root, such as `data.access_token` or `items[0].id`. For **Header**, enter the header name. Match header names case-insensitively and flag ambiguous repeats.
2. Choose an environment variable or use **New variable**. Default credentials to Secret and prevent downgrading existing secrets. Ordinary IDs such as `order_id` can use Text.
3. Tab moves between controls. Escape closes the active menu. Use the request's Save action or ⌘S to save the mapping across payloads. Clear both fields to remove the mapping while retaining the variable. Flag incomplete mappings on save. Saving leaves the current variable value untouched until the next successful send.
4. In `auth` → Bearer token, reference `{{api_token}}`. Packet adds the Bearer prefix once. A custom header in `fields` can use a reference directly. Resolve at the next send. Do not enqueue, replay or chain requests.

## Update rules

- Run saved rules on completed 2xx responses only. For `targets`, evaluate each result separately against the environment ID captured at dispatch, even if the toolbar selection changes. Show pending writes by name during review. Never fall back to a different environment. Require explicit creation for a missing destination in another environment.
- Record the source request and update time in `environments`. Keep successful updates silent. Do not display raw credentials in previews, history, logs, clipboard actions or exports. Store secrets in the system credential store.
- For a failed request, invalid JSON, missing path, null, empty string, non-scalar, ambiguous value or storage error, retain the previous value and explain why the update was skipped. Accept `0` and `false`. Warn on the next use if a token refresh failed. Reject stale completions if a newer send or manual edit has superseded the value.
- Store only the rule with the request. Keep capture rules local in this proposal; warn about omitted rules on collection export. Do not activate imported scripts or silently enable variable writes from an imported request.
