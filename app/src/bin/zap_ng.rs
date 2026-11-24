// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the Windows console-subsystem attribute and GPU-selection statics; renamed the Warp and Zap names to ZapNG.

use anyhow::Result;
use zap_ng_core::channel::{Channel, ChannelConfig, ChannelState};
use zap_ng_core::features::DEBUG_FLAGS;
use zap_ng_core::AppId;

// ZapNG OSS 构建的入口,简单包一层 zap_ng::run()。
fn main() -> Result<()> {
    let mut state = ChannelState::new(
        Channel::Oss,
        ChannelConfig {
            app_id: AppId::new("dev", "q0wkp", "zapng"),
            logfile_name: "zap-ng.log".into(),
            autoupdate_config: None,
            mcp_static_config: None,
        },
    );
    if cfg!(debug_assertions) {
        state = state.with_additional_features(DEBUG_FLAGS);
    }
    // 始终启用 IME marked-text 渲染:若不在此处显式开启,ZapNG 会把 preedit / 输入合成更新
    // 整体丢弃,只剩 OS 的候选窗可见。
    #[cfg(target_os = "macos")]
    {
        use zap_ng_core::features::FeatureFlag;
        state = state.with_additional_features(&[FeatureFlag::ImeMarkedText]);
    }
    ChannelState::set(state);

    zap_ng::run()
}

// If we're not using an external plist, embed the following as the Info.plist.
#[cfg(all(not(feature = "extern_plist"), target_os = "macos"))]
embed_plist::embed_info_plist_bytes!(r#"
    <?xml version="1.0" encoding="UTF-8"?>
    <!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
    <plist version="1.0">
    <dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>English</string>
    <key>CFBundleDisplayName</key>
    <string>ZapNG</string>
    <key>CFBundleExecutable</key>
    <string>zap-ng</string>
    <key>CFBundleIdentifier</key>
    <string>dev.q0wkp.zapng</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleLocalizations</key>
    <array>
    <string>en</string>
    <string>ja</string>
    <string>zh-CN</string>
    </array>
    <key>CFBundleName</key>
    <string>ZapNG</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>UIDesignRequiresCompatibility</key>
    <true/>
    <key>CFBundleURLTypes</key>
    <array><dict><key>CFBundleURLName</key><string>Custom App</string><key>CFBundleURLSchemes</key><array><string>zap-ng</string></array></dict></array>
    <key>NSHumanReadableCopyright</key>
    <string>© 2026, ZapNG</string>
    </dict>
    </plist>
"#.as_bytes());
