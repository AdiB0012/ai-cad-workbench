# App icons

`app-icon.svg` is the source. Every other file here is generated from it by the Tauri CLI:

```bash
npm --prefix ui run tauri icon ../crates/acw-app/icons/app-icon.svg -o ../crates/acw-app/icons
```

The command also writes Android, iOS and Windows Store icons. Delete those: the app ships on Windows and Linux in R1 and on macOS in R2 (spec section 3), so only the PNG files, `icon.ico` and `icon.icns` are kept.
