# Dock tile plugin

A macOS dock tile plugin ([`NSDockTilePlugIn`](https://developer.apple.com/documentation/appkit/nsdocktileplugin?language=objc)) that keeps the app icon chosen in ZapNG (`appearance.icon.app_icon`) on the Dock tile while ZapNG is not running.

It watches the `AppIcon` key in the user defaults of the application named by `MainAppBundleIdentifier` in its own `Info.plist`, and draws the PNG of that name from `Resources/`. When the key is unset, empty or `Default`, it leaves the tile to macOS.

## Build

Building the app on macOS builds the plugin: `app/build.rs` runs `make` in this directory. `script/macos/bundle` then copies it to `Contents/PlugIns/ZapNGDockTilePlugin.docktileplugin` in the app bundle, names it in the app's `Info.plist` (`NSDockTilePlugIn`) and writes the app's bundle ID into the plugin's `Info.plist` (`MainAppBundleIdentifier`).

To build it alone, as a universal binary for arm64 and x86_64:

```
MACOSX_DEPLOYMENT_TARGET=10.14 make
```

## Testing a change

macOS keeps the plugin it has loaded. After a rebuild:

1. Remove ZapNG's icon from the Dock.
2. Run `killall Dock && killall SystemUIServer`.

Each time it is loaded, the plugin logs to a new file, `/tmp/zap_ng_docktile_<TIMESTAMP>.log`.
