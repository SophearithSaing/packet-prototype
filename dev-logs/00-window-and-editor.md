# 00 — Window and editor

Status: Completed

**Problem:** This machine has the Linux runtime libraries but lacks several files needed to link GPUI.

**Decision:** Use local Cargo settings to find the installed libraries without changing the system.

**Problem:** Switching cases must keep the selection and undo history, even with a large response open.

**Decision:** Give every payload and response its own GPUI editor and test with a 20,000-line response.
