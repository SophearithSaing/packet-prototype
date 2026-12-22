# Environment manager

Open `environments` from `request` via an environment row or plus, from `auth` via Manage variables, or from `targets`, `empty` and `palette`. Arrow keys move through environments. The check identifies the single-send target. Editing another environment only changes the inspected row; use Set active in its menu to explicitly switch the target.

Use New environment, Rename, Duplicate and Delete from the rail and actions menu. Duplication copies names and non-secret values. Require unique environment names, warn about referenced variables before removal, and confirm deletion. Never copy credential values or cookie jars across environments.

Tab between cells, Enter edits, Escape reverts the current edit, and ⌘S saves the draft. Names must be nonempty and unique, without template delimiters. Text supports literal values. Secret uses an OS credential reference, masks the value by default and requires explicit reveal. Block saving a secret if the credential store is unavailable. Never write it to a plaintext fallback.

Mark unresolved references in the originating request. On save, revalidate open destinations, retain existing results as previous sends and return focus to the origin. Cancel or Escape from the dialog asks before discarding unsaved edits.
