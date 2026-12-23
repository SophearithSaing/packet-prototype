# Empty workspace

`empty` is the first launch state after local storage loads successfully with no requests or collections. Start with the explorer collapsed. Keep the toolbar, shortcuts and settings available. If local storage fails, show the error and Retry before offering creation. Do not overwrite an unreadable workspace.

New request (⌘N) opens `create` with no collection required. New collection (⇧⌘N) selects Collection in `create`. Manage environments (⇧⌘E) opens `environments`. The selector shows No environment until an explicit choice. ⌘K opens `palette` with creation and configuration actions. Cookies and Settings route to `cookies` and `settings`. Tab through actions and Enter to activate. Cancel returns focus to its source.

Open the first request in `request` with the URL focused and a blank response. Reveal the explorer when the first collection is created. If saved requests already exist and only the tabs are closed, show recent requests in place of this first-run message.

Import collection (⇧⌘I) opens `import-collection` for Postman or OpenAPI. Keep the workspace empty if the user cancels. Reveal the imported tree after a successful save.
