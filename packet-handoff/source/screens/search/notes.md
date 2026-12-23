# Search requests

⌘P opens `search` from the workspace. Choose Search requests in `palette` or click Search requests in the collection explorer. Preserve the editor under the dialog. The palette handles commands; this view searches saved requests across collections, including collapsed folders. The empty query shows recent requests. History entries live in `history`.

Focus the query and filter as the user types. Match request names and path templates case-insensitively. Rank name matches first, use recency to break ties, and retain the selected request ID when a filter changes. Offer Best match, Name and Recently opened. The method and collection filters combine. Show the full folder trail on focus for truncated results. Search only local names and redacted paths, excluding query values, headers, environment values, bodies and tokens.

Up and Down move through matches without leaving the query. Tab reaches filters and the results. Enter opens or focuses the selected tab in `request`. ⌘Enter reveals the request in its folder without changing the active editor. Suspend the workspace send shortcut while search owns focus. Escape closes and restores focus. Opening or revealing never sends. If there are no matches, keep the query and offer Clear filters. If there are no saved requests, offer `create` and `import-collection`.
