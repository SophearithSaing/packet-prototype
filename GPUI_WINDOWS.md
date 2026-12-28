# Building a GPUI app for Windows

This guide uses [Packet v0.2.0](https://github.com/SophearithSaing/packet-prototype/tree/v0.2.0)
as a reference. It covers GPUI 0.3.0 on Windows 11 x64. If your project uses
another GPUI version, check its Windows backend before copying the icon setup.

Two details matter when moving from `cargo run` to a desktop app: GPUI 0.3.0
looks for **icon resource ID 1** in the executable, and a Start menu shortcut
can launch the app from a directory outside your repository.

## 1. Set up the Windows toolchain

Install [Rust with rustup](https://rustup.rs/) and
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/).
Select **Desktop development with C++**, including the x64 MSVC compiler and
Windows SDK. Open a new PowerShell window and check the active toolchain:

```powershell
rustup show active-toolchain
rustc -Vv
cargo --version
```

Look for `host: x86_64-pc-windows-msvc`. To use stable MSVC for this project
without changing the default for your other projects, run these commands
from the repository root:

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup override set stable-x86_64-pc-windows-msvc
```

Packet's Windows test used Rust 1.101.0 and Windows SDK 10.0.26100. The
first build took 27 minutes on that PC. Allow about 7 GB of free space for
a project of similar size. These figures are planning estimates.

## 2. Choose compatible GPUI dependencies

Packet pins `gpui` and `gpui_platform` to the same version. If you already
have a working dependency set, keep it and adapt the examples below.

```toml
[dependencies]
gpui = "=0.3.0"
gpui_platform = { version = "=0.3.0", features = ["wayland", "x11"] }
```

`gpui_platform` selects the backend for the target. The `wayland` and `x11`
features support Linux and can stay enabled in a shared manifest. Packet
also uses `gpui-component` and `gpui-kit-assets` 1.1.0 for its UI.

Start the app through `gpui_platform::application()`. For an app using
Packet's component and asset crates, the startup sequence looks like this:

```rust
gpui_platform::application()
    .with_assets(gpui_kit_assets::Assets)
    .run(|cx| {
        gpui_component::init(cx);
        // Register your actions and open your first window here.
    });
```

See Packet's [Cargo.toml](https://github.com/SophearithSaing/packet-prototype/blob/v0.2.0/crates/packet-app/Cargo.toml)
and [main.rs](https://github.com/SophearithSaing/packet-prototype/blob/v0.2.0/crates/packet-app/src/main.rs)
for the complete setup.

## 3. Embed the window icon

In `gpui_platform_windows` 0.3.0, `load_icon()` calls `LoadImageW` with
resource ID `1`. If the lookup fails, GPUI can still open a window with a
default icon. Check the icon visually even if the build succeeds.

Put these files in the crate that builds the executable. In a Cargo
workspace this may be a subdirectory such as `crates/my-app/`.

```text
my-app/
├── Cargo.toml
├── build.rs
├── src/
│   └── main.rs
└── windows/
    ├── app.ico
    └── app.rc
```

Render your own artwork as a single multi-resolution ICO with transparency.
Include 16, 20, 24, 32, 40, 48, 64 and 256 px square images so Windows can
choose a suitable size at different display scales.

Add to **Cargo.toml**:

```toml
[build-dependencies]
embed-resource = "3"
```

Create **windows/app.rc**:

```rc
1 ICON "app.ico"
```

Add the following to **build.rs**. If you already have a build script,
merge the statements into its existing `main` function.

```rust
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=windows");
    embed_resource::compile(
        "windows/app.rc",
        embed_resource::ParamsIncludeDirs(["windows"]),
    )
    .manifest_required()
    .unwrap();
}
```

The include directory lets the resource compiler find `app.ico`. Cargo
reruns the script when the resource files change. `embed-resource` skips
resource compilation for non-Windows targets.

Reference: [Packet build script](https://github.com/SophearithSaing/packet-prototype/blob/v0.2.0/crates/packet-app/build.rs)
and [resource file](https://github.com/SophearithSaing/packet-prototype/blob/v0.2.0/crates/packet-app/windows/packet.rc).

## 4. Keep a debug console and hide the release console

Put this crate attribute at the top of **src/main.rs**, before any `mod`
or `use` declarations:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
```

With Cargo's default profiles, `cargo run` keeps the console for debugging
and release builds launch without a console window. If you use custom
profiles, the switch follows `debug_assertions`. Set up file logging or a
visible startup error dialog if you need diagnostics in the installed app.

## 5. Make the app work outside the checkout

- Embed fonts, icons and other required UI assets, or install them in a
  known location. A relative path such as `assets/font.ttf` depends on the
  directory the app was launched from.
- Use `PathBuf` and `.join()` for paths. Use an OS data directory, such as
  one returned by `dirs::data_local_dir()`, for saved user data.
- Keep OS-specific dependencies in Cargo target sections. For example,
  Packet selects the native Windows backend for `keyring`:

  ```toml
  [target.'cfg(windows)'.dependencies]
  keyring = { version = "3.6", features = ["windows-native"] }
  ```

- Test credential storage separately, including the unavailable-store case.
  Keep secrets out of plaintext files and diagnostic logs.
- Use Ctrl for primary shortcuts on Windows and Linux and Command on macOS.

## 6. Build and install for the current user

After adding dependencies, run `cargo build` once and review the updated
`Cargo.lock`. Commit the lockfile for your application. Then run:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

For a source-based installer, adapt
[Packet's PowerShell script](https://github.com/SophearithSaing/packet-prototype/blob/v0.2.0/windows/install.ps1).
Replace the crate path, Cargo package name, executable name, process name
and shortcut label. The package and binary names can differ: Packet uses
`packet-app` for `cargo uninstall` and `packet.exe` for the shortcut.

The script installs under the user's Cargo home and creates a shortcut in
the current user's Start menu. It checks for a running executable before
building, protects an existing shortcut that opens another program, and
keeps user data when uninstalling. Users need the build toolchain described
above because the script compiles the app locally.

After adapting and reviewing `windows/install.ps1`, run from the repository
root to install or update:

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1
```

To remove the app and shortcut:

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1 -Uninstall
```

## 7. Verify the installed app on Windows

- [ ] Build debug and release profiles and run formatting, Clippy and tests.
- [ ] Launch the release executable from Explorer and the Start menu. Check
      the window, taskbar and Explorer icons and confirm no console opens.
- [ ] Launch outside the repository and check fonts, icons and other assets.
- [ ] Check layout and icon sharpness at 100%, 125%, 150% and 200% scaling.
- [ ] Exercise keyboard navigation, clipboard operations and native file dialogs.
- [ ] Save data, close the app, reopen it and verify the saved state.
- [ ] Test the app's real network and credential-store workflows if applicable.
- [ ] Install, update, uninstall and reinstall. Confirm user data survives
      and unrelated shortcuts remain untouched.

**What Packet verified:** The Windows 11 x64 session covered the release
build, offline demo, icon, console behavior, install, update, removal,
reinstallation and formatting. It did not cover Windows tests or Clippy,
live HTTP requests, workspace persistence or Windows Credential Manager.
Those checks still need to run on the target machine.
