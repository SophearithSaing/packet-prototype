# Cookie manager

Open `cookies` from the toolbar in `request`, `palette` or a focused pane in `responses`. Scope the jar to that environment and select the resolved host. The selector browses another isolated jar without changing the editor environment. Filter by name or domain, navigate with arrows, and press Enter to edit. Show Add cookie when empty.

The tree lists stored cookies, including ones from earlier requests. The response Cookies tab only lists cookies received in that response. Evaluate host, path, expiry and Secure constraints against the active URL. Show the reason when excluded. Never include a cookie from another environment.

Mask values on entry and remask on blur. Tab moves through fields and Space toggles flags. Require a valid cookie name and domain, a slash-prefixed path and a valid expiry or session. SameSite=None requires Secure. Block invalid public suffixes and reject conflicting name/domain/path tuples. Show validation at the affected field. Confirm deletion and keep previous data if the update fails.

⌘S saves to this jar. Cancel and Escape return to the launching view after resolving unsaved edits. The Network controls in `settings` can suspend automatic cookie sending.
