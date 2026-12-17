# Tauri + React + Typescript

This template should help get you started developing with Tauri, React and Typescript in Vite.

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)

## Stack Manifest (`manifest.json`)

1. Upload the three ZIPs (Apache VS17 Win64, PHP VS17 x64 Thread Safe, and MySQL Windows x64) to a GitHub Release.
2. Compute SHA-256 hashes on Windows PowerShell:

```powershell
Get-FileHash -Algorithm SHA256 .\*.zip
```

3. Paste the direct release URLs, versions, and SHA-256 hashes into `manifest.json` and push to `main`.
