# Authentication

Open `auth` from the request Auth tab. Focus the selected radio. Arrow keys choose a scheme, Tab enters its fields and ⌘S saves. Body returns to `request` with the same payload. Switching auth never sends. Keep the last result visible and label it as previous when the configuration changes.

Inherit displays the collection and its resolved scheme. No auth removes generated credentials. Bearer accepts a token or variable, Basic shows username and masked password, and API key shows name, protected value and Header or Query placement. Warn about query values in logs. The masked header preview is read-only. Edit generated headers here, with a link back from `fields`.

JWT opens `jwt` in this pane to generate a bearer token from a signing secret and JSON payload. Auth type switches back to the other schemes. Keep signing keys in the credential store and resolve each target independently.

Choose variable inserts a named reference. Manage variables opens `environments` and restores focus on return. Flag missing or empty secrets by environment before sending from `request` or `targets`. Reject conflicting Authorization headers. Store direct credentials in the OS credential store and never substitute their values into history, exports or command palette results.
