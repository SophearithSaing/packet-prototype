# 11 — Linux releases

Status: In progress

**Problem:** A system package and a local installation could ship different desktop files or miss required libraries.

**Decision:** Share the desktop assets between installers, derive linked library requirements from the executable and declare libraries loaded at runtime separately.

**Problem:** A release could attach a package from a different commit or show notes for the wrong version.

**Decision:** Publish only from a clean checkout matching the GitHub tag and use the same versioned notes for the package and release.
