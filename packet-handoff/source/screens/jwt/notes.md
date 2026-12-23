# Generate a JWT

Choose JWT in `auth` to open `jwt` in the request pane. Keep the current HTTP body and response in place. The JWT payload is the set of claims used to sign the token; it is independent of the named HTTP body tabs in `request`. The request shares its authentication configuration across those tabs. To supply an existing JWT, choose Bearer token in the Auth type menu.

## Signing

- Enter a masked signing secret directly or choose a Secret variable such as `{{jwt_secret}}` from `environments`. Store direct secrets by reference in the system credential store. The initial design supports HS256, HS384 and HS512 with UTF-8 secret input. Require a suitable high-entropy key of at least the respective hash output size. Never offer unsigned tokens.
- Accept a JSON object. Format indents the claims only. Resolve variable references as typed JSON values or escape them appropriately inside strings. The example resolves `sub` from `customer_id`. Never put the signing secret into claims. Signed claims can be read by anyone holding the token.
- Add expiration sets `exp` in UTC epoch seconds from the instant of signing. Default to 15 minutes. When the user supplies `exp`, switch to manual expiration and validate its numeric value. Preserve user-provided claims. Never override a conflicting claim silently.
- Use an established JWT library locally. Refresh the masked preview after valid changes. Reveal is temporary; Copy explicitly copies just the compact token. Neither sends a request. On Send, resolve the current configuration again, sign and supply exactly one `Authorization: Bearer …` header. The `fields` pane displays the masked generated header.
- For `targets`, validate each selected environment before dispatch. Resolve its own key and claims and sign separately for each destination. Block the run on missing secrets or invalid claims. Discard stale previews after edits or a target switch. Never save generated tokens to history, logs, search indexes or collection exports.

## Keyboard and recovery

Tab moves between groups. Inside JSON, Tab indents and Escape returns to field navigation by default. With `vim` enabled, the claims editor uses modal bindings; Escape returns to Normal and F6 leaves the editor. The secret field keeps ordinary masked text entry. ⌘S saves the configuration, ⌘Enter sends and ⇧⌘Enter opens `targets`. Mark invalid JSON by line and column, place key errors beside Signing secret and clear the generated output until valid. Preserve unsent edits on credential-store failure. The example is a static masked preview and contains no actual token.
