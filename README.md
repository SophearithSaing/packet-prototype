# Packet

A keyboard-first desktop HTTP client. Send requests, switch between payloads and compare responses across environments.

## Install on Linux

For Ubuntu 24.04 or Zorin OS 18 (x86-64), [download the latest `.deb`](https://github.com/SophearithSaing/packet-prototype/releases/latest).
From the download folder, install the version you downloaded:

```sh
sudo apt install ./packet_0.2.0_amd64.deb
```

## Install on Windows (x64)

Install [Rust](https://rustup.rs/) (stable x64 MSVC) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** and the Windows SDK.
Allow about 7 GB of free space. To install or update, close Packet and run this in PowerShell from the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1
```

To remove Packet and keep your workspace and credentials:

```powershell
powershell -ExecutionPolicy Bypass -File windows\install.ps1 -Uninstall
```

## Run

Open **Packet** from the Windows Start menu or Linux applications menu, or run `packet` in a terminal.
Try `packet --demo` for an offline example that leaves your workspace untouched.

## Send your first request

1. Press `Ctrl+N`, name the request, choose a method and enter the URL.
2. Select **Create request**. Add headers, authentication or a body as needed.
3. Press `Ctrl+Enter` to send. Review the status, headers and response body.
4. Press `Ctrl+S` to save the request and its payloads.

Saved URLs and bodies are plain text. Store credentials as **Secret** variables.

## Keyboard shortcuts

Press **`Ctrl+/`** to search all shortcuts.

| Action | Shortcut |
| --- | --- |
| Command palette | `Ctrl+K` |
| Find a saved request | `Ctrl+P` |
| New request / collection | `Ctrl+N` / `Ctrl+Shift+N` |
| Focus the URL | `Ctrl+L` |
| [Capture response values](GUIDE.md#capture-response-values) | `Alt+T` |
| Save request | `Ctrl+S` |
| Send / cancel | `Ctrl+Enter` / `Alt+Esc` |
| Review multiple environments | `Ctrl+Shift+Enter` |
| Duplicate / switch payload | `Ctrl+D` / `Alt+1`–`Alt+9` |
| Next request / close tab | `Ctrl+Tab` / `Ctrl+W` |
| Move between panes | `F6` / `Shift+F6` |
| Manage environments | `Ctrl+Shift+E` |
| History | `Ctrl+Shift+H` |
| Settings | `Ctrl+,` |

[Full guide](GUIDE.md#use-packet) · [Vim keys](GUIDE.md#edit-with-vim-keys) · [Build from source](GUIDE.md#build-from-source)
