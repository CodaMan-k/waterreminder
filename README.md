# WaterReminder (Rust / Native macOS)

A lightweight, native macOS menu-bar water reminder and daily hydration tracker built in Rust (`objc2` + `AppKit` + `CoreGraphics`).

## Features
- Native macOS menu bar icon (`LSUIElement`, no Dock icon) with live progress (`cups/goal`, `ml`, `%`, or countdown to next reminder).
- Quick-add buttons directly from the menu bar (`+1 Bardak`, `+150 ml`, `+500 ml`, `Son ekleneni geri al`, `Bugünü sıfırla`).
- Non-focus-stealing floating reminder popup (`NSPanel`) or native macOS notification mode.
- Smart pause when idle/screen locked (`CoreGraphics`), configurable active hours per day, and snooze/pause controls.
- Embedded synthesized water chimes (`Damla`, `Çan`, `Yumuşak`) via `NSSound`.
- Persistent daily logs & streak tracking stored in `~/Library/Application Support/WaterReminderRust/data.json`.
- Single-instance CLI / Unix socket control.

## Building & Installing
```bash
cargo test
./scripts/bundle_macos.sh
cp -R dist/WaterReminder.app /Applications/
open /Applications/WaterReminder.app
```

## CLI Usage
```bash
/Applications/WaterReminder.app/Contents/MacOS/waterreminder              # Start or open Settings
/Applications/WaterReminder.app/Contents/MacOS/waterreminder settings     # Open Settings window
/Applications/WaterReminder.app/Contents/MacOS/waterreminder drink 250    # Log 250 ml water
/Applications/WaterReminder.app/Contents/MacOS/waterreminder undo         # Undo last drink
/Applications/WaterReminder.app/Contents/MacOS/waterreminder remind       # Show reminder now
/Applications/WaterReminder.app/Contents/MacOS/waterreminder enable       # Enable reminders
/Applications/WaterReminder.app/Contents/MacOS/waterreminder disable      # Disable reminders
/Applications/WaterReminder.app/Contents/MacOS/waterreminder status       # Print current hydration & timer status
/Applications/WaterReminder.app/Contents/MacOS/waterreminder quit         # Quit running instance
```
