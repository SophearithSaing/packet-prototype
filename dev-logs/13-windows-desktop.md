# 13 — Windows desktop

Status: In progress

**Problem:** GPUI needs an icon in the Windows executable to display Packet's branding.

**Decision:** Embed eight sizes of the supplied app icon at resource ID 1.

**Problem:** Launching Packet on Windows also opens a console window.

**Decision:** Use the Windows GUI subsystem for release builds and keep the debug console for logs and panics.
