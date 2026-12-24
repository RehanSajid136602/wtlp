# wtlp Companion Tray UI (Optional)

Lightweight Tauri v2 + React + Tailwind tray companion talking **strictly** to `\\.\pipe\wtlp`.
Closing the window leaves only the Rust `wtlp-service` daemon running.

## Commands (`pnpm` only)

```powershell
cd ui
pnpm install
pnpm dev      # Frontend dev server
pnpm build    # Type-check and build dist/
pnpm tauri dev
pnpm tauri build
```
