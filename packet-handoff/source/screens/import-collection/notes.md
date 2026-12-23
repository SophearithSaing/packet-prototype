# Import collection

Open `import-collection` from `empty`, the Collections menu in `request`, or `palette` (⇧⌘I). Start with a file drop area and Choose file. Accept one local Postman Collection v2.1 JSON file or OpenAPI 3.0/3.1 JSON or YAML document. Detect the format from the contents and show the parsed preview illustrated here. Change file reopens the native file picker. Switching format clears mismatched file state.

- Preserve Postman folders, methods, path templates, enabled params, headers, compatible auth references and bodies. Each request starts with a named body tab. Never execute scripts or import embedded credential values. List skipped scripts, unsupported auth types and missing variables before confirmation.
- Map OpenAPI operations to requests. Use summary, operationId or method and path as the label. Group by first tag, put untagged requests at the root and preserve path parameters. Convert named request body examples into separate payload tabs. Let the user choose a server or map it to `{{base_url}}` in `environments`. Resolve local document references only; flag unresolved external references.
- Parse off the UI thread. While loading, show the file name and Cancel. For malformed files report the specific location and disable Import. Validate unique name, format, version and usable request count. Keep the dialog open if writing fails. Create a new collection atomically; never overwrite a collection or send a request on import.

Arrow keys select format. Tab moves between file, name and footer controls. ⌘Enter imports valid entries after preview, then reveals the new collection in `request`. Escape cancels and restores the origin. Use `export-collection` for the reverse flow.
