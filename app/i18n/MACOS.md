# 在 macOS 上新增语种

新增一个语种（例如 `zh-TW`）时，除了添加 `app/i18n/<语种代码>/` 目录，还要把语种代码加进以下三处的 `CFBundleLocalizations` 数组。macOS 只把数组里的语种当作应用支持的语言。

- `app/assets/resources/mac/CLI-Info.plist`：在 `<key>CFBundleLocalizations</key>` 下的 `<array>` 里加一行 `<string>zh-TW</string>`。
- `app/src/bin/zap_ng.rs`：在 `embed_plist::embed_info_plist_bytes!` 宏内的 plist 里加同样的一行。
- `script/update_plist`：在 `plutil -insert CFBundleLocalizations` 和 `plutil -replace CFBundleLocalizations` 两条命令的 `<array>` 里各加一项。
