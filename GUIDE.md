# Packet reference

[Quick start](README.md) · [Build from source](#build-from-source) ·
[Use Packet](#use-packet) · [Import](#import-a-collection) · [Export](#export-a-collection) ·
[History](#navigate-and-inspect-history) · [Settings](#settings) · [Vim](#edit-with-vim-keys) ·
[Requests](#prepare-a-request) · [Captures](#capture-response-values) ·
[JWT](#generate-a-jwt) · [Compare environments](#compare-environments)

[Checks](#check-a-change) · [Packaging](#build-a-debian-package) ·
[Releases](#publish-a-github-release) · [Development plan](DEVELOPMENT_PLAN.md) ·
[Milestone logs](dev-logs/)

## Update or remove the Linux package

Install a newer `.deb` using the [same command](README.md#install-on-linux).
`sudo apt remove packet` removes the app and keeps your workspace.

If you previously ran `python3 linux/install.py`, your per-user launcher
takes precedence. After installing the package, run
`python3 linux/install.py --uninstall` in the checkout to switch to
`/usr/bin/packet`. Both installations use the same workspace.

## Build from source

Use a recent stable version of [Rust](https://rustup.rs/) (tested with 1.100.1 on Linux).
Run the commands from the repository root, alongside `Cargo.toml`. Keep
`packet-handoff/` in place because Packet embeds its assets at compile time.

### Linux (Ubuntu or Zorin OS)

Install the build dependencies:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
```

To install Packet for your account, run this from the repository root with
Python 3.8 or later, **without sudo**:

```sh
python3 linux/install.py
```

Search for **Packet** in the applications menu. Right-click its icon to pin
it to your dock. You can also launch it with `~/.local/bin/packet` or just
`packet` if `~/.local/bin` is on your `PATH`.

The installer builds the release executable and copies it to `~/.local/bin`.
It installs `applications/Packet.desktop`, `icons/hicolor/scalable/apps/Packet.svg`
and license files and checksums in `doc/packet/` under `$XDG_DATA_HOME`
(default `~/.local/share`). The launcher works outside the repository.

To update, rerun the install command and restart Packet. To uninstall:

```sh
python3 linux/install.py --uninstall
```

Use the same account and data directory for both commands. If the installer
finds a conflicting or modified file, it stops and shows the path. Move that
file aside before retrying. Removing Packet keeps your workspace, settings,
history and stored credentials.

To run directly from a checkout without installing:

```sh
cargo build --release --locked
./target/release/packet
```

### Windows (x64)

Install [Rust](https://rustup.rs/) with the stable x64 MSVC toolchain and
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with **Desktop development with C++** and the Windows SDK. Allow about 7 GB
of free space. On the Windows 11 x64 test PC, the first build took 27 minutes
with Rust 1.101.0 and Windows SDK 10.0.26100.

Close Packet and open PowerShell in the repository root. To install or update
for your account:

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1
```

Open **Packet** from the Start menu. The shortcut points to
`$HOME\.cargo\bin\packet.exe`, or `$env:CARGO_HOME\bin\packet.exe` if you
set `CARGO_HOME`. If an existing **Packet** shortcut opens a different
program, move it aside before retrying.

To remove the app and shortcut, close Packet and run this with the same
account and Cargo home. Your workspace and credentials are preserved.

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1 -Uninstall
```

To build and launch directly from the checkout:

```powershell
cargo build --release --locked
.\target\release\packet.exe
```

Windows release builds open without a console. Use a debug build to see logs
and panic messages in the terminal.

### Development

On either platform, use `cargo run --locked` to build and launch a debug build.

## Use Packet

Press Ctrl+N to create a named request. Use Ctrl+Tab to switch open requests.
Ctrl+S saves the current request and its payloads. Ctrl+W closes a tab and
Ctrl+Shift+T reopens a recent request. Use Command on macOS for these shortcuts
except Ctrl+Tab. Closing an edited tab or window prompts you to save or discard.

Use Ctrl+Shift+N to create a collection and Ctrl+Alt+N to add a folder.
Ctrl+N defaults to the selected location. Requests created in a collection
or folder are saved immediately; choose **Local draft** to keep edits in memory.
Ctrl+B toggles the explorer. Use the arrow keys to navigate and Enter to
open a request or expand a folder. Right-click a row or press Shift+F10 for
its menu. F2 renames the selection and Delete asks for confirmation.
F6 and Shift+F6 move between groups. With Vim mode off, Escape in a request
body focuses its payload tabs. Use Left/Right or Home/End in a tab strip and
Enter to edit.

The workspace is stored in `workspace.sqlite3` under the local application
data directory (`~/.local/share/packet` on Linux by default). Set `PACKET_DATA_DIR`
to use a separate directory. Saved URLs and bodies are plain text; keep secrets
out of them. Response bodies stay in memory. Restoring tabs never sends a request.

Choose a method, enter an HTTP or HTTPS URL, edit a body and press
Ctrl+Enter (Command+Enter on macOS) to send the active payload. Outside loopback
Packet requires verified HTTPS and confirmation. Production writes require
confirmation even on loopback. Packet skips proxies and automatic retries.
Redirects are off by default. The default timeout is 30 seconds and the response
preview limit is 2 MiB. Cancelling cannot undo a server change.

## Import a collection

Press **Ctrl+Shift+I** (Command+Shift+I on macOS), or choose **Import
collection** in the empty workspace, the explorer menu or the command palette.
Choose or drop one local UTF-8 file up to 8 MiB. Packet detects the format
from its contents:

- **Postman Collection v2.1 JSON** keeps folders, enabled parameters and
  headers, supported bodies and compatible auth references.
- **OpenAPI 3.0 or 3.1 JSON/YAML** groups requests by their first tag and
  creates payload tabs for named examples. Choose an absolute server URL
  from the document or set `base_url` in your environment. Packet defaults
  to `{{base_url}}` and skips server overrides and external references.

For Postman, Packet copies the effective **Bearer**, **Basic**, **API key**
or **JWT Bearer** settings onto each request. Request settings override
folder and collection defaults. Recreate referenced secrets in your
environment or enter omitted credentials in **Auth** (Alt+A).

JWT Bearer imports keep HS256, HS384 or HS512, the Base64 setting and
compatible claims. Packet adds no expiration to imported tokens. Use **Text**
variables for claims and a **Secret** for the signing key. If the preview
flags invalid or sensitive claims, re-enter the payload before signing.
Packet skips requests that require other algorithms, custom JWT headers,
query placement or a prefix other than `Bearer`.

Review the counts, skipped items and missing variables. Use Tab to move
between controls and the arrow keys to switch formats. Enter a unique name,
then press **Ctrl+Enter** (Command+Enter on macOS) to save and reveal the new
collection. Esc cancels. Each import creates a separate collection, with a
limit of 10,000 items and a 32 MiB conversion budget.

Import runs locally without sending requests, fetching references or
executing scripts. Packet skips source variable values and recognized
credentials. Remove secrets from the file first: arbitrary literals in
names, paths or payloads can still be saved as plain text. Check the
destination, variables and Auth settings before sending an imported request.

## Export a collection

Choose **Export collection** from a collection’s menu (Shift+F10) or the
command palette (Ctrl+K). If the collection has pending edits, choose
**Save changes** to include them or **Use saved versions** to leave those
edits open. Use **Requests** to select which saved requests to include.

Tab moves between controls. Use the arrow keys to change formats:

- **Postman Collection v2.1 JSON** preserves the folder tree. Export one
  request per payload tab or just the active payload of each request.
- **OpenAPI 3.0.3 or 3.1.0**, in YAML or JSON, turns folders into tags
  (deepest first) and payloads into named examples. Path variables become
  required parameters. Packet documents templated servers on the operation
  and validates the file offline. If routes conflict, uncheck entries
  marked **Conflict** under **Requests**, or edit the saved paths first.

**Preview file** shows the exact text Packet will write. Check the warnings
and review names, URLs and examples for private data before sharing. Packet
keeps variable placeholders and filters recognizable credentials. Arbitrary
secrets in literal text can remain. Stored credentials, environment values,
cookies, history and Packet settings stay out of the file.

Press **Ctrl+Enter** (Command+Enter on macOS) to open Save As. Packet asks
before replacing a file. Cancelling Save As or declining replacement keeps
your selections. After saving, choose **Reveal in folder** to locate the file.

## Navigate and inspect history

Ctrl+K opens the command palette. Search for a command, request, collection
path or environment by name. Use Up/Down and Enter to select a result or Esc
to return. Choosing an environment by name opens it for inspection. Choose
**Switch environment** to change the active target. **Send to multiple
environments** always opens review.

Ctrl+P opens **Search requests**. Press it in the palette to carry over
your query, or press `/` in the explorer. Start with recent requests or type
a saved name or path, even inside a collapsed folder. Tab to the collection,
method and sort controls. Use Up/Down to select a match. Enter opens its tab;
Ctrl+Enter reveals it in the explorer while keeping the current editor open.
Neither action sends a request. Esc returns to the previous control.

Search uses saved names and redacted path templates. It skips hosts, query
strings, headers, bodies and environment values. Packet masks likely tokens
in paths, but arbitrary literals can still appear. Keep secrets out of names
and URLs.

Ctrl+Shift+H opens History. Press `/` to search by request, payload or URL,
or use **Filter** to narrow by method, status and environment. Use Up/Down
to preview an entry. Enter opens its case in an unsaved tab. Check any
omitted values and verify the target before sending. Verification itself
sends nothing. Deleting or clearing history leaves saved requests intact.

History keeps up to 200 single-send records locally. It stores destination
paths, names, secret references and outcome metadata. It omits literal query
and header values and all bodies from disk. Only the latest 20 completions
can retain masked JSON previews in memory, up to 128 KiB per body. Packet
omits response previews for requests using credentials, cookies or body
substitutions. Comparisons stay separate from history.

## Settings

Ctrl+, opens Settings and Ctrl+/ opens the searchable shortcut list. Use
arrows to choose startup behavior or editor size, Space to toggle switches,
and Enter on a send binding to record a replacement. Ctrl+S saves changes.
Esc cancels recording or exits the sheet. **Restore defaults** stages changes
for review. On macOS use Command in place of Ctrl.

Network changes apply to future sends. Choose a timeout of 1–300 seconds.
Turning off outgoing cookies keeps the session jars. Optional redirects
follow up to five same-origin hops for GET or HEAD without request headers,
credentials, cookies or a body. A TLS exception requires confirmation for
one HTTPS loopback origin, expires when Packet exits and never applies to
Production. Redirects are disabled for requests using that exception.

## Edit with Vim keys

Vim mode is off by default. Turn it on in **Settings → Keyboard → Vim mode**
and save, or choose **Enable Vim mode** in the command palette (Ctrl+K).
Both controls share one local preference. It applies to editable JSON and
text bodies and JWT claims. URLs, form fields, secrets, search boxes and
read-only responses keep their usual bindings.

Start in Normal mode. For example, put the cursor on the `S` in `"SAVE20"`,
type `ci"`, enter `SAVE10`, then press Esc. The quotes stay in place.
Press `u` to undo the whole change or `.` inside another string to repeat it.

| Task | Keys |
| --- | --- |
| Move | `h j k l`, `w b e`, `0 $`, `gg G`. Prefix a motion with a count, such as `3j`. |
| Edit | `d`, `c` or `y` followed by a motion or text object, such as `dw` or `ciw`. `dd` cuts a line, `yy` copies it, `p` pastes and `x` deletes a character. |
| Insert | `i` inserts, `a` appends and `o` opens a line below. Tab indents. Esc returns to Normal. |
| Select | `v` selects characters and `V` selects lines. Move to extend, then `y` to copy, `d` to cut or `c` to change. |
| Undo, redo, repeat | `u`, Ctrl+R (also on macOS), `.` |
| Search this buffer | `/` forward or `?` backward, then Enter. Use `n` and `N` to step through matches. |
| Save or jump | `:w` saves the request. `:14` jumps to line 14. Press Enter to run the command. |

Esc cancels a pending command or prompt. F6 and Shift+F6 leave the editor.
Switching payloads with Alt+1–9 finishes any insertion and cancels unfinished
commands. Each buffer keeps its cursor, scroll position and undo history.
Search terms and yanked text stay in memory.

Press Ctrl+/ in a Vim editor to see its shortcuts. Use Command on macOS for
Packet shortcuts. Send and multi-environment review shortcuts are suspended
while a Vim prompt is open. Vim commands and plain Enter never send requests.

## Prepare a request

Alt+Q opens Params, Alt+R opens Headers, and Alt+D returns to Body. Query
values in the table are decoded. Keep repeated fields on separate rows.
For URL-encoded and multipart text fields, use one `name=value` per line.
The `<>` button copies a cURL skeleton with path, query, headers and body redacted.

Ctrl+E focuses the environment selector. Press Enter to open the list.
Ctrl+Shift+E opens Manage environments. Use Alt+N to add an environment,
Alt+V for a variable, Alt+A to set the active target, then Ctrl+S to save.
Inspecting a row leaves the active target unchanged. Use `{{name}}` in a
request to substitute a variable. Text values are stored in SQLite. Choose
Secret before entering credentials. Secret values require a working OS
credential store (Secret Service on Linux). There is no plaintext fallback.
Duplicating an environment leaves secret values and session cookies behind.
Changing the target cancels preparation. Requests already sent finish in
their original environment. Switch back to see that environment's response.

Alt+A opens Auth. Choose a secret variable or store a credential for the
current environment, then save the request. **Use as collection default**
sets the scheme for requests using Inherit. Query API keys and secret variables in the query trigger
a warning because server logs can record the URL.

Ctrl+Shift+J opens Cookies. Browse jars without changing the request target.
Alt+N adds a cookie; Ctrl+S saves it in memory. Leave expiry blank for the
session or enter a future Unix timestamp in seconds. Switch off outgoing
cookies in the Headers pane. Response → Cookies lists received headers,
including ones that do not qualify for storage.

Inspect a response with Alt+B (body), Alt+H (headers), or Alt+C (received
cookies). Alt+P switches pretty/raw JSON, Alt+F opens Find, Alt+W wraps lines,
and Alt+X expands the pane. Ctrl+Shift+C copies the raw text body or
the displayed fields. Captured secrets stay masked in both formats.
Alt+Esc cancels a pending send.

## Capture response values

1. Select an environment and open the request that returns the value.
2. Press **Alt+T** for **Captures**. Choose **JSON body** and enter a path
   like `data.access_token` or `items[0].id`, or choose **Header** and enter
   a header name. You can do this before sending the request.
3. Choose a variable or select **New variable**, name it and save the
   environment. New variables default to **Secret**. Use **Text** only
   for non-sensitive values such as order IDs.
4. Press **Ctrl+S** in the editor to save the mapping for all payloads.
   Send the request. A completed 2xx response updates the variable.
5. In another request, select **Auth → Bearer** and choose the secret
   `{{api_token}}`, or use a variable reference in a header. Packet resolves
   the value when you send that request.

Each destination needs its own variable with the same name and type.
Review shows pending writes. **Manage environments** shows the source and
update time. Failed captures keep the previous value and warn on reuse.
Empty, null, missing, ambiguous and structured values are skipped; `0` and
`false` are valid. A newer send or manual change takes precedence.

To remove the mapping, erase the field, choose **Clear selection** in the
variable menu and save. The variable stays in the environment. Capture
rules stay local and are omitted from collection exports and history.

## Generate a JWT

Press Alt+A and choose **JWT Bearer** to sign locally. For an existing token, choose
**Bearer**. Select a **Secret** variable such as `{{jwt_secret}}` or use
**Set secret…** to store a key for the current environment in the OS credential
store. Use a randomly generated key of at least 32 bytes for HS256, 48 for
HS384 or 64 for HS512. Packet uses the UTF-8 bytes of the entered text by
default. If your key is Base64 encoded, check **Secret is Base64 encoded**
before setting it. Packet checks the length after decoding.

Enter a JSON object in **JWT payload**. All HTTP body tabs share these claims.
**Format** indents only the claims. Inside the editor, Tab indents and, with
Vim mode off, Esc returns to the form. Ctrl+S saves the configuration.

```text
{
  "sub": "{{customer_id}}",
  "admin": {{is_admin}}
}
```

Use **Text** variables for claims. Packet escapes `customer_id` inside the
string and reads `is_admin` as one JSON value, so `false` becomes a boolean.
Keep secrets out of claims: Packet saves the template as plain text and
anyone with the token can read the signed values.

**Add expiration** defaults to 15 minutes from signing. Choose 5, 15, 30 or
60 minutes, or turn it off. A numeric `exp` claim switches to manual expiration
and supplies the exact time in Unix seconds.

The preview is masked. Reveal shows it for ten seconds. Copy puts only the
compact token on the clipboard. Neither action sends a request. On send,
Packet checks every selected environment before dispatch. A missing key or
invalid claim blocks the whole run. Packet signs separately for each target
and adds one `Authorization: Bearer …` header.

Signing keys and generated tokens stay out of history, logs, search and
exports. Collection exports use the Bearer placeholder `{{token}}` and omit
the claims and signing configuration.

## Compare environments

Use **Send to multiple…** or Ctrl+Shift+Enter (Command+Shift+Enter on macOS).
Choose two or three distinct destinations with the arrow keys and Space.
For example, use `{{host}}/orders` and give each environment a different
`host` value. Use **Edit environments…** to fix missing variables and
**Preview requests** to inspect substitutions with secrets masked.
The payload menu changes only this run. Tab to **Send N requests** to proceed.
Production always starts unchecked. Writes, Production, remote destinations
and credentials in the query require a second confirmation.

Alt+1–3 focuses a result. Ctrl+F searches that pane, Alt+X expands it and
Alt+Esc cancels only its pending request. Escape closes search, restores the
columns or returns to the original request. **Last run** reopens the most
recent comparison while its request tab stays open. **Run again** reviews
the previous template with fresh environment values and lets you load newer
edits explicitly. Comparisons stay in memory and leave single responses intact.

Use `cargo run --locked -- --demo` to open the offline order example. Switch
payloads with Alt+1–9 (Option on macOS), add with `+`, or duplicate with Ctrl+D
(Command+D on macOS) while editing a body. Rename the active payload with
F2 or the payload menu. Enter saves a name and Escape cancels the edit.
The offline example never reads or writes your workspace.

## Check a change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

On Linux, test installation, upgrades and removal in temporary directories:

```sh
python3 -B linux/test_install.py
```

The tests also validate the generated launcher when `desktop-file-validate`
is available (Ubuntu package `desktop-file-utils`).

### Build a Debian package

On Ubuntu 24.04 or Zorin OS 18 (amd64), install `dpkg-dev`, `binutils`
and `desktop-file-utils` alongside the Linux build dependencies. Run:

```sh
python3 linux/package.py
python3 linux/test_package.py
```

The package appears in `target/debian/`. The builder uses the Cargo
workspace version, the corresponding notes in `releases/vX.Y.Z.md` and
the native system libraries. Build on the oldest supported distribution
to keep the required glibc version compatible.

### Publish a GitHub release

Update the workspace version and `Cargo.lock`. Write `releases/vX.Y.Z.md`
with short bullet points under **Changes** and **Fixes**. Commit the changes,
run the checks above and test the package. With GitHub CLI authenticated,
tag that commit and publish it, replacing `vX.Y.Z` with the actual version:

```sh
git tag -a vX.Y.Z -m "Release Packet vX.Y.Z"
git push origin refs/tags/vX.Y.Z
python3 linux/package.py --publish
```

Publishing requires a clean checkout and a matching tag on GitHub. It
rebuilds and checks the package, then creates a release with the `.deb`
and the version's notes. A local build alone never creates a release.

### Credential store checks

To exercise the native credential store, run these checks separately. The
first creates and removes a disposable test credential. The second simulates
a missing Secret Service on Linux.

```sh
cargo test -p packet-services --locked native_vault_round_trip -- --ignored
DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null cargo test -p packet-services --locked unavailable_secret_service -- --ignored
```

## Assets

The executable embeds the [Packet mark](packet-handoff/source/design-system/brand/README.md),
[Inter](packet-handoff/source/design-system/fonts/Inter-OFL.txt),
[JetBrains Mono](packet-handoff/source/design-system/fonts/JetBrains-Mono-LICENSE.txt)
and [Material Symbols](packet-handoff/source/design-system/icons/LICENSE.txt).
Keep the handoff directory in place and include these licenses when distributing
the app. `crates/packet-app/assets/InterVariable.ttf` is the bundled Inter WOFF2
decompressed with FontTools for native font loading.
