# 13 — Windows desktop

Status: Completed

**Problem:** GPUI needs an icon in the Windows executable to display Packet's branding.

**Decision:** Embed eight sizes of the supplied app icon at resource ID 1.

**Problem:** Launching Packet on Windows also opens a console window.

**Decision:** Use the Windows GUI subsystem for release builds and keep the debug console for logs and panics.

**Problem:** Installing with Cargo alone leaves Packet out of the Start menu.

**Decision:** Install with Cargo for the current user and manage a matching shortcut without touching the workspace or credentials.
