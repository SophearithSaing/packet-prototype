# Environment picker

`targets` opens from `request`, `palette` or `responses` for the selected request and payload. A fresh run starts with the current environment selected, except Production always requires an explicit check. This state shows the user has just checked Production. Never select it implicitly during a rerun.

Arrow keys move within the list and Space toggles a row. Tab reaches the payload menu, redacted previews, Cancel and the counted Send action. Escape returns to the origin without dispatching. A new payload revalidates all rows. Preview requests reveals each resolved URL, method, headers, variable sources and substituted body with secrets masked.

Enable Send for two or three unique, valid destinations. Flag duplicate destinations, unresolved variables, invalid fields or missing credentials on their rows. Link to `environments` for repairs. Selecting an unsafe method or Production shows a warning with method and destination. Require explicit activation of the counted Send button after review. Cancel is the default; neither Enter on the list nor repeating the launch shortcut confirms.

Freeze the selected case, launch one task per checked environment and show `responses`. Keep the single-send environment and editor unchanged.

When the user selects `jwt` authentication, label the auth column JWT, check each environment's signing key and claims before enabling Send, and sign locally per destination. Keep tokens hidden in Preview requests.
