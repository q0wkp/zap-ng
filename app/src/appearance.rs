// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: gave the text layout the fallback fonts of the terminal and UI fonts, the UI font in a family of its own; removed the Windows-only default UI font and loaded the bundled font directly; renamed the Warp and Zap names to ZapNG; reset the default icon on every channel, as Warp's Local channel, which skipped it, was removed; added the look of a window that opens before the settings do.

use settings::Setting as _;
use warpui::fonts::FamilyId;
use warpui::{
    AddSingletonModel, AppContext, AssetProvider, Entity, ModelContext, SingletonEntity, WindowId,
};

#[cfg(target_os = "macos")]
mod macos_app_icon {
    pub use objc2::rc::autoreleasepool;
    pub use objc2::{AnyThread, MainThreadMarker};
    pub use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
    pub use objc2_foundation::{NSBundle, NSString, ns_string};

    pub use crate::settings::app_icon::{AppIcon, AppIconSettings, AppIconSettingsChangedEvent};
}
use anyhow::anyhow;
#[cfg(target_os = "macos")]
use macos_app_icon::*;
use warp_core::ui::appearance::{Appearance, AppearanceEvent};
use warp_core::ui::theme::WarpTheme;

use crate::ASSETS;
use crate::settings::font::heading_font_size_multipliers_from_settings;
use crate::settings::{
    FontSettings, FontSettingsChangedEvent, MonospaceFontSize, Settings, ThemeSettings,
    UI_FONT_SIZE_MAX, UI_FONT_SIZE_MIN, active_theme_kind,
};
use crate::themes::theme::ThemeKind;

/// Manages the state of the app-wide Appearance settings, it is responsible
/// for 1) listening to settings changes and update the underlying Appearance
/// accordingly 2) hold transient theme states that are used when user is switching
/// between temporary theme overrides in the theme picker.
pub struct AppearanceManager {
    // The transient theme is a theme that is set by the user but not saved
    // as a setting. It is used when the user is actively choosing a theme.
    transient_theme: Option<WarpTheme>,

    #[cfg(target_os = "macos")]
    app_icon_at_startup: AppIcon,
}

impl AppearanceManager {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(&ThemeSettings::handle(ctx), move |me, _, _event, ctx| {
            me.refresh_theme_state(ctx);
        });

        #[cfg(target_os = "macos")]
        {
            ctx.subscribe_to_model(&AppIconSettings::handle(ctx), move |me, _, event, ctx| {
                match event {
                    AppIconSettingsChangedEvent::AppIconState { .. } => {
                        me.set_app_icon(ctx);
                    }
                    AppIconSettingsChangedEvent::ShowDockIconState { .. } => {
                        me.apply_dock_icon_visibility(ctx);
                    }
                }
            });
        }

        ctx.subscribe_to_model(
            &FontSettings::handle(ctx),
            move |_, _, event, ctx| match event {
                FontSettingsChangedEvent::MonospaceFontName { .. } => {
                    let (font_name, match_fonts) = {
                        let settings = FontSettings::as_ref(ctx);
                        let font_name = settings.monospace_font_name.value().clone();
                        let match_fonts = settings.match_ai_font_to_terminal_font.value();
                        (font_name, *match_fonts)
                    };

                    if let Some(new_family) = get_or_load_font_family(&font_name, ctx) {
                        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                            appearance.set_monospace_font_family(new_family, ctx);
                            if match_fonts {
                                appearance.set_ai_font_family(new_family, ctx);
                            }
                        });
                    }
                }
                FontSettingsChangedEvent::UiFallbackFontNames { .. } => {
                    apply_fallback_font_families(ctx);
                }
                FontSettingsChangedEvent::MonospaceFallbackFontNames { .. } => {
                    let new_families = load_terminal_fallback_font_families(ctx);
                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_terminal_fallback_font_families(new_families, ctx);
                    });
                }
                FontSettingsChangedEvent::MonospaceFontSize { .. } => {
                    let new_font_size = *FontSettings::as_ref(ctx).monospace_font_size.value();
                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_monospace_font_size(new_font_size, ctx)
                    });
                }

                FontSettingsChangedEvent::MonospaceFontWeight { .. } => {
                    let new_font_weight = *FontSettings::as_ref(ctx).monospace_font_weight.value();
                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_monospace_font_weight(new_font_weight, ctx)
                    });
                }
                FontSettingsChangedEvent::LineHeightRatio { .. } => {
                    let new_line_height_ratio =
                        *FontSettings::as_ref(ctx).line_height_ratio.value();

                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_line_height_ratio(new_line_height_ratio, ctx);
                    });
                }
                FontSettingsChangedEvent::AIFontName { .. } => {
                    let font_name = FontSettings::as_ref(ctx).ai_font_name.value().clone();
                    if let Some(new_family) = get_or_load_font_family(&font_name, ctx) {
                        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                            appearance.set_ai_font_family(new_family, ctx)
                        });
                    }
                }
                FontSettingsChangedEvent::MatchAIFontToTerminalFont { .. } => {
                    let settings = FontSettings::as_ref(ctx);
                    let match_ai_font_to_terminal_font =
                        *settings.match_ai_font_to_terminal_font.value();
                    if match_ai_font_to_terminal_font {
                        let font_name = settings.monospace_font_name.value().clone();

                        if let Some(new_family) = get_or_load_font_family(&font_name, ctx) {
                            Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                                appearance.set_ai_font_family(new_family, ctx)
                            });
                        }
                    }
                }
                FontSettingsChangedEvent::UiFontName { .. } => {
                    let font_name = FontSettings::as_ref(ctx).ui_font_name.value().clone();
                    let new_family = if font_name.is_empty() {
                        load_default_ui_font_family(ctx).ok()
                    } else {
                        get_or_load_font_family(&font_name, ctx)
                    };
                    if let Some(new_family) = new_family {
                        let new_family = ui_font_family_of(new_family, ctx);
                        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                            appearance.set_ui_font_family(new_family, ctx);
                        });
                    }
                }
                FontSettingsChangedEvent::UiFontSize { .. } => {
                    let new_font_size = *FontSettings::as_ref(ctx).ui_font_size.value();
                    let clamped = new_font_size.clamp(UI_FONT_SIZE_MIN, UI_FONT_SIZE_MAX);
                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_ui_font_size(clamped, ctx);
                    });
                }
                FontSettingsChangedEvent::MarkdownHeadingH1Scale { .. }
                | FontSettingsChangedEvent::MarkdownHeadingH2Scale { .. }
                | FontSettingsChangedEvent::MarkdownHeadingH3Scale { .. }
                | FontSettingsChangedEvent::MarkdownHeadingH4Scale { .. }
                | FontSettingsChangedEvent::MarkdownHeadingH5Scale { .. }
                | FontSettingsChangedEvent::MarkdownHeadingH6Scale { .. } => {
                    let new_multipliers =
                        heading_font_size_multipliers_from_settings(FontSettings::as_ref(ctx));
                    Appearance::handle(ctx).update(ctx, |appearance, ctx| {
                        appearance.set_heading_font_size_multipliers(new_multipliers, ctx);
                    });
                }
                _ => {}
            },
        );

        ctx.subscribe_to_model(&Appearance::handle(ctx), |_, _, event, ctx| {
            // The agent font's change comes as a monospace font change.
            if matches!(
                event,
                AppearanceEvent::MonospaceFontFamilyChanged { .. }
                    | AppearanceEvent::UiFontFamilyChanged { .. }
                    | AppearanceEvent::TerminalFallbackFontFamiliesChanged
            ) {
                apply_fallback_font_families(ctx);
            }
        });
        apply_fallback_font_families(ctx);

        Self {
            transient_theme: None,
            #[cfg(target_os = "macos")]
            app_icon_at_startup: *AppIconSettings::handle(ctx).as_ref(ctx).app_icon.value(),
        }
    }

    pub fn refresh_theme_state(&mut self, ctx: &mut ModelContext<Self>) {
        let new_theme = if let Some(transient_theme) = self.transient_theme.as_ref() {
            transient_theme.clone()
        } else {
            let theme_kind = active_theme_kind(ThemeSettings::as_ref(ctx), ctx);
            Settings::theme_for_theme_kind(&theme_kind, ctx)
        };

        #[cfg(target_family = "wasm")]
        emit_theme_background_event(&new_theme);

        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
            appearance.set_theme(new_theme, ctx);
        })
    }

    pub fn set_transient_theme(&mut self, theme: ThemeKind, ctx: &mut ModelContext<Self>) {
        self.transient_theme = Some(Settings::theme_for_theme_kind(&theme, ctx));
        self.refresh_theme_state(ctx);
    }

    /// Applies a per-window theme override, affecting only `window_id`. Windows
    /// without an override continue to follow the global theme (including
    /// system-theme follow via `refresh_theme_state`).
    pub fn set_window_theme(
        &mut self,
        window_id: WindowId,
        theme_kind: ThemeKind,
        ctx: &mut ModelContext<Self>,
    ) {
        let theme = Settings::theme_for_theme_kind(&theme_kind, ctx);
        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
            appearance.set_window_theme(window_id, theme, ctx);
        });
    }

    /// Clears a per-window theme override, returning `window_id` to the global
    /// theme. No-op if the window has no override.
    pub fn clear_window_theme(&mut self, window_id: WindowId, ctx: &mut ModelContext<Self>) {
        Appearance::handle(ctx).update(ctx, |appearance, ctx| {
            appearance.clear_window_theme(window_id, ctx);
        });
    }

    #[cfg(target_os = "macos")]
    pub fn app_icon_at_startup(&self) -> AppIcon {
        self.app_icon_at_startup
    }

    #[cfg(target_os = "macos")]
    pub fn apply_dock_icon_visibility(&self, app: &AppContext) {
        app.set_dock_icon_visible(*AppIconSettings::as_ref(app).show_dock_icon.value());
    }

    pub fn clear_transient_theme(&mut self, ctx: &mut ModelContext<Self>) {
        self.transient_theme = None;
        self.refresh_theme_state(ctx);
    }

    /// Updates the state of the app icon, i.e. "dock tile", in-memory.  Note that this is in
    /// addition to the update that happens in the docktile plugin.
    ///
    /// You can read Apple's limited documentation of the dock tile plugin API here:
    /// https://developer.apple.com/documentation/appkit/nsdocktileplugin?language=objc
    ///
    /// Also see the README.md file in app/DockTilePlugin for more information on how best to test
    /// changes to the dock tile plugin.
    #[cfg(target_os = "macos")]
    pub fn set_app_icon(&self, app: &AppContext) {
        let icon = *AppIconSettings::as_ref(app).app_icon.value();

        // This function is invoked from multiple call sites, including app
        // startup (before the AppKit event loop drains its ambient pool) and
        // settings/autoupdate callbacks whose thread of origin varies. Wrap
        // the body in a local pool so the autoreleased NSStrings (and any
        // other temporaries Cocoa hands back) are released when this returns.
        // `autoreleasepool` drains when the closure returns, covering every
        // exit path (including early returns and panics).
        autoreleasepool(|_| {
            // SAFETY: `set_app_icon` only runs on the main thread, since it
            // requires a `&AppContext`, which is only accessible there.
            let mtm = unsafe { MainThreadMarker::new_unchecked() };
            let ns_app = NSApplication::sharedApplication(mtm);
            let bundle = NSBundle::mainBundle();
            let bundle_path = bundle.bundlePath();
            let workspace = NSWorkspace::sharedWorkspace();

            // If the user has selected the default icon, reset to the icon that is statically
            // bundled in the app bundle. The bundled icon gets automatically "filtered" according
            // to the user's "Icon & Widget style" setting in the MacOS appearance settings (added
            // in MacOS Tahoe). We implement custom icons by overriding this at runtime. Those
            // icons do not adapt to the preferred style.
            //
            // This method only works if the dock tile plugin hasn't overridden the default icon
            // already, so skip this method if the app started up with a non-default icon, as
            // setting to "nil" would revert to the icon we started up with. We therefore need to
            // use an in-memory override to display the default icon. This has the drawback of
            // _not_ inheriting the preferred icon style, but that icon style _will_ apply on next
            // app restart.
            if icon == AppIcon::Default && self.app_icon_at_startup == AppIcon::Default {
                log::debug!("User has default icon selected, resetting to bundle default");
                // Reset to nil to use the bundle's default icon.
                // SAFETY: `setApplicationIconImage:` accepts `nil` to restore the bundled icon.
                unsafe { ns_app.setApplicationIconImage(None) };
                workspace.setIcon_forFile_options(
                    None,
                    &bundle_path,
                    NSWorkspaceIconCreationOptions::empty(),
                );
                workspace.noteFileSystemChanged_(&bundle_path);
                return;
            }

            let icon_name = AppIconSettings::get_base_icon_file_name(icon);

            log::debug!("Setting app icon in memory to: {icon_name}");
            // Locate the plugin bundle.
            let Some(plugins_path) = bundle.builtInPlugInsPath() else {
                log::warn!("Failed to get dock tile plugin bundle");
                return;
            };
            let plugin_name = ns_string!("ZapNGDockTilePlugin.docktileplugin");
            let plugin_path = plugins_path.stringByAppendingPathComponent(plugin_name);
            let Some(plugin_bundle) = NSBundle::bundleWithPath(&plugin_path) else {
                log::warn!("Failed to get dock tile plugin bundle");
                return;
            };

            // Read the images from the plugin bundle.
            let image_name = NSString::from_str(icon_name);
            let extension = ns_string!("png");
            let Some(image_path) =
                plugin_bundle.pathForResource_ofType(Some(&image_name), Some(extension))
            else {
                log::warn!("Failed to get image path for icon: {icon_name}");
                return;
            };

            // Create the image from the file.
            let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &image_path) else {
                log::warn!("Failed to create image for icon: {icon_name}");
                return;
            };

            // Override the bundled icon with this new image.
            // SAFETY: `setApplicationIconImage:` accepts a non-nil image.
            unsafe { ns_app.setApplicationIconImage(Some(&image)) };
            workspace.setIcon_forFile_options(
                Some(&image),
                &bundle_path,
                NSWorkspaceIconCreationOptions::empty(),
            );
            workspace.noteFileSystemChanged_(&bundle_path);

            // `image` is a `Retained<NSImage>` that releases the `+1` retain from
            // `[NSImage alloc]` when it drops at the end of this scope.
            // `setApplicationIconImage:` and `setIcon:forFile:options:` both retain the
            // image, so it remains alive as the active app/dock icon.
        });
    }
}

impl Entity for AppearanceManager {
    type Event = ();
}

impl SingletonEntity for AppearanceManager {}

fn load_default_monospace_font_family(ctx: &mut AppContext) -> anyhow::Result<FamilyId> {
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        let default_monospace_font_family = font_cache.load_family_from_bytes(
            "Hack",
            vec![
                ASSETS.get("bundled/fonts/hack/Hack-Italic.ttf")?.to_vec(),
                ASSETS.get("bundled/fonts/hack/Hack-Bold.ttf")?.to_vec(),
                ASSETS.get("bundled/fonts/hack/Hack-Regular.ttf")?.to_vec(),
                ASSETS
                    .get("bundled/fonts/hack/Hack-BoldItalic.ttf")?
                    .to_vec(),
            ],
        )?;
        let default_monospace_font =
            font_cache.select_font(default_monospace_font_family, Default::default());
        font_cache.glyph_typographic_bounds(
            default_monospace_font,
            MonospaceFontSize::default_value(),
            font_cache
                .glyph_for_char(default_monospace_font, 'm', false)
                .ok_or_else(|| anyhow!("monospace font has no 'm' glyph"))?
                .0,
        )?;
        Ok(default_monospace_font_family)
    })
}

fn load_default_ui_font_family(ctx: &mut AppContext) -> anyhow::Result<FamilyId> {
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        font_cache.load_family_from_bytes(
            "Roboto",
            vec![
                ASSETS
                    .get("bundled/fonts/roboto/Roboto-Italic.ttf")?
                    .to_vec(),
                ASSETS.get("bundled/fonts/roboto/Roboto-Bold.ttf")?.to_vec(),
                ASSETS
                    .get("bundled/fonts/roboto/Roboto-Regular.ttf")?
                    .to_vec(),
                ASSETS
                    .get("bundled/fonts/roboto/Roboto-Medium.ttf")?
                    .to_vec(),
                ASSETS
                    .get("bundled/fonts/roboto/RobotoFlex-Semibold.ttf")?
                    .to_vec(),
                ASSETS
                    .get("bundled/fonts/roboto/Roboto-BoldItalic.ttf")?
                    .to_vec(),
            ],
        )
    })
}

fn load_password_font_family(ctx: &mut AppContext) -> anyhow::Result<FamilyId> {
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        font_cache.load_family_from_bytes(
            "PasswordCircle",
            vec![ASSETS.get("bundled/fonts/password.ttf")?.to_vec()],
        )
    })
}

#[cfg(target_family = "wasm")]
/// On wasm we don't support loading fonts, so we just use the default.
fn get_or_load_font_family(_font_name: &str, _ctx: &mut AppContext) -> Option<FamilyId> {
    None
}

#[cfg(not(target_family = "wasm"))]
/// If we're running on a native platform (where we support font loading),
/// make sure we load the user's selected monospace font. We first check
/// the font cache in case we are using a pre-bundled font like Hack.
/// Then we fall back to loading a system font.
fn get_or_load_font_family(font_name: &str, ctx: &mut AppContext) -> Option<FamilyId> {
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        match font_cache.get_or_load_system_font(font_name) {
            Ok(family) => {
                let font_id = font_cache.select_font(family, warpui::fonts::Properties::default());

                // Validate that the font contains the `m` glyph since this is assumed in
                // various parts of the code. We already do this when surfacing fonts in the font
                // selector dropdown, but a user could have edited their settings manually (or
                // there could have been a bug in the font selection logic) and we don't want to
                // crash in that case.
                let glyph_id = font_cache
                    .glyph_for_char(font_id, 'm', false /* include_fallback_fonts */);
                if glyph_id.is_none() {
                    log::warn!(
                        "Failed to load font: {font_name} because it didn't contain the character m"
                    );
                    return None;
                }
                Some(family)
            }
            Err(err) => {
                log::warn!("Failed to load font: {font_name} due to error {err:?}");
                // Just return the default if we can't load the font so we don't crash.
                None
            }
        }
    })
}

/// The family the interface text is set in: an alias of the UI font's `family`, so that the
/// interface takes the UI fallback fonts and the terminal the terminal's, even when the two
/// fonts are the same font. Without an alias, `family` itself.
fn ui_font_family_of(family: FamilyId, ctx: &mut AppContext) -> FamilyId {
    warpui::fonts::Cache::handle(ctx)
        .update(ctx, |font_cache, _| font_cache.alias_family(family))
        .unwrap_or_else(|err| {
            log::warn!("Failed to give the UI font a family of its own: {err:?}");
            family
        })
}

/// Loads the terminal's fallback fonts named in the settings, in their order, skipping those
/// that are not installed. A fallback font needs no `m`: the cell size comes from the terminal
/// font.
fn load_terminal_fallback_font_families(ctx: &mut AppContext) -> Vec<FamilyId> {
    let names = FontSettings::as_ref(ctx)
        .monospace_fallback_font_names
        .value()
        .clone();
    load_fallback_font_families(names, ctx)
}

/// Gives the text layout the fallback fonts: the terminal's list to the terminal font and the
/// agent font (the input, the agent's replies), the interface's to the UI font. Called at
/// startup and whenever a font or a list changes.
fn apply_fallback_font_families(ctx: &mut AppContext) {
    let ui_names = FontSettings::as_ref(ctx)
        .ui_fallback_font_names
        .value()
        .clone();
    let ui_families = load_fallback_font_families(ui_names, ctx);
    let appearance = Appearance::as_ref(ctx);
    let terminal_list = appearance.terminal_fallback_font_families();
    let lists = crate::settings::zap_ng_fallback_fonts::fallback_lists_by_family(&[
        (appearance.monospace_font_family(), terminal_list),
        (appearance.ai_font_family(), terminal_list),
        (appearance.ui_font_family(), &ui_families),
    ]);
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        font_cache.set_family_fallbacks(lists);
    });
    ctx.invalidate_all_views();
}

fn load_fallback_font_families(names: Vec<String>, ctx: &mut AppContext) -> Vec<FamilyId> {
    if names.is_empty() {
        return Vec::new();
    }
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        crate::settings::zap_ng_fallback_fonts::resolve_fallback_families(&names, |name| {
            load_system_font_family(font_cache, name)
        })
    })
}

#[cfg(target_family = "wasm")]
fn load_system_font_family(
    _font_cache: &mut warpui::fonts::Cache,
    _name: &str,
) -> Option<FamilyId> {
    None
}

#[cfg(not(target_family = "wasm"))]
fn load_system_font_family(font_cache: &mut warpui::fonts::Cache, name: &str) -> Option<FamilyId> {
    font_cache.get_or_load_system_font(name).ok()
}

fn build_appearance(ctx: &mut AppContext) -> Appearance {
    let default_monospace_font_family = load_default_monospace_font_family(ctx)
        .expect("unable to load default monospace font family");
    let monospace_font_name = FontSettings::as_ref(ctx)
        .monospace_font_name
        .value()
        .clone();
    let am_font_name = FontSettings::as_ref(ctx).ai_font_name.value().clone();

    let monospace_font_family_from_settings = get_or_load_font_family(&monospace_font_name, ctx);
    let terminal_fallback_font_families = load_terminal_fallback_font_families(ctx);

    let ui_font_name = FontSettings::as_ref(ctx).ui_font_name.value().clone();
    let ui_font_size = *FontSettings::as_ref(ctx).ui_font_size.value();

    let ui_font_family = if ui_font_name.is_empty() {
        load_default_ui_font_family(ctx).expect("unable to load default ui font family")
    } else {
        get_or_load_font_family(&ui_font_name, ctx).unwrap_or_else(|| {
            load_default_ui_font_family(ctx).expect("unable to load default ui font family")
        })
    };
    let ui_font_family = ui_font_family_of(ui_font_family, ctx);

    let am_font_family_from_settings = get_or_load_font_family(&am_font_name, ctx);

    let password_font_family =
        load_password_font_family(ctx).expect("unable to load password font family");

    let monospace_font_size = *FontSettings::as_ref(ctx).monospace_font_size.value();

    let monospace_font_weight = *FontSettings::as_ref(ctx).monospace_font_weight.value();

    let line_height_ratio = *FontSettings::as_ref(ctx).line_height_ratio.value();

    let heading_multipliers =
        heading_font_size_multipliers_from_settings(FontSettings::as_ref(ctx));

    let theme_kind = active_theme_kind(ThemeSettings::as_ref(ctx), ctx);
    let theme = Settings::theme_for_theme_kind(&theme_kind, ctx);
    #[cfg(target_family = "wasm")]
    emit_theme_background_event(&theme);

    Appearance::new(
        theme,
        monospace_font_family_from_settings.unwrap_or(default_monospace_font_family),
        monospace_font_size,
        monospace_font_weight,
        ui_font_family,
        line_height_ratio,
        am_font_family_from_settings.unwrap_or(default_monospace_font_family),
        terminal_fallback_font_families,
        password_font_family,
        ui_font_size.clamp(UI_FONT_SIZE_MIN, UI_FONT_SIZE_MAX),
        heading_multipliers,
    )
}

/// Registers the look of a window that opens before the settings do: the user's theme and
/// interface font, as far as the settings files give them at this moment.
#[cfg(all(feature = "local_fs", not(target_family = "wasm")))]
pub(crate) fn register_appearance_in_files(ctx: &mut AppContext) {
    let look = crate::settings::look_in_files::LookInFiles::read(ctx.system_theme());
    let monospace =
        load_default_monospace_font_family(ctx).expect("unable to load default monospace font");
    let bundled_ui =
        load_default_ui_font_family(ctx).expect("unable to load default ui font family");
    let password = load_password_font_family(ctx).expect("unable to load password font family");
    let ui = look
        .ui_font_name
        .and_then(|name| get_or_load_font_family(&name, ctx))
        .unwrap_or(bundled_ui);
    let ui_fallbacks = load_fallback_font_families(look.ui_fallback_font_names, ctx);
    warpui::fonts::Cache::handle(ctx).update(ctx, |font_cache, _| {
        font_cache.set_family_fallbacks([(ui, ui_fallbacks)].into());
    });
    ctx.add_singleton_model(move |_| {
        Appearance::new(
            look.theme,
            monospace,
            MonospaceFontSize::default_value(),
            Default::default(),
            ui,
            warpui::elements::DEFAULT_UI_LINE_HEIGHT_RATIO,
            monospace,
            Vec::new(),
            password,
            look.ui_font_size,
            Default::default(),
        )
    });
}

#[cfg(target_family = "wasm")]
fn emit_theme_background_event(theme: &WarpTheme) {
    let bg = theme.background().into_solid();
    let color = format!("#{:02x}{:02x}{:02x}", bg.r, bg.g, bg.b);
    crate::platform::wasm::emit_event(WarpEvent::ThemeBackgroundChanged { color });
}

pub fn register(app: &mut impl AddSingletonModel) {
    app.add_singleton_model(|ctx| build_appearance(ctx));
    app.add_singleton_model(AppearanceManager::new);
}
