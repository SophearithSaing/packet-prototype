# 08 — JWT authentication

Status: Completed

**Problem:** Environments can require different signing keys and claims for the same request.

**Decision:** Validate all selected destinations before sending and sign a fresh token locally for each one.

**Problem:** Time spent reviewing a request could consume the token’s lifetime.

**Decision:** Freeze validated signing inputs during preparation and calculate automatic expiration when the user authorizes the send.

**Problem:** JWT claims are readable, and a preview can outlive the inputs used to sign it.

**Decision:** Accept only Text variables in claims, clear the preview on edits or target changes and limit reveal to ten seconds.

**Problem:** Users coming from Postman can confuse local signing with sending an existing token.

**Decision:** Label local signing **JWT Bearer** and keep **Bearer** for existing tokens.

**Problem:** Postman can decode Base64 signing secrets, and using the encoded text changes the signature.

**Decision:** Store the encoding choice with the request and validate the decoded key before signing.
