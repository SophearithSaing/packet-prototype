# 07 — Collection export

Status: In progress

**Problem:** Postman and OpenAPI represent named payloads differently.

**Decision:** Preview the redacted file with separate Postman requests or named OpenAPI examples and explain any mapping losses.

**Problem:** Validation must work offline without consulting private workspace data.

**Decision:** Generate files from saved templates only and validate OpenAPI output against bundled version-specific schemas with network and file resolution disabled.

**Problem:** Exporting unsaved edits or replacing an existing file could lose work.

**Decision:** Ask whether to save edits, require confirmation for replacement and keep the preview and selections available on cancellation or failure.

**Problem:** Embedded credentials can appear in ordinary text, nested examples or the suggested file name.

**Decision:** Filter recognizable credentials before generating either format or suggesting a name, and ask users to review remaining literals.
