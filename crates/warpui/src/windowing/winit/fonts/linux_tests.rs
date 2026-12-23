use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use fontconfig::{FC_FAMILY, Pattern, sort_fonts};
use fontconfig_sys::statics::LIB;
use fontconfig_sys::{FcConfig, FcMatchPattern};

use super::super::ValidateFontSupportsEn;
use super::super::font_handle::FontData;
use super::FontconfigLoader;
use crate::fonts::Properties;

/// A family Fontconfig has no font of, as for the fonts that are bundled and loaded from memory.
const UNKNOWN_FAMILY: &str = "Family Fontconfig Does Not Know";

/// Held by every test here: Fontconfig's current configuration belongs to the whole process, and
/// one test replaces it.
static CURRENT_CONFIG: Mutex<()> = Mutex::new(());

fn lock_current_config() -> MutexGuard<'static, ()> {
    CURRENT_CONFIG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fallback_paths(loader: &FontconfigLoader, family_name: &str) -> Vec<PathBuf> {
    loader
        .fallback_fonts(family_name, Properties::default())
        .expect("fallback fonts")
        .into_iter()
        .filter_map(|font| match font.into_data() {
            FontData::Path { path, .. } => Some(path),
            FontData::Bytes(_) => None,
        })
        .collect()
}

#[test]
fn fallback_fonts_keep_the_font_substituted_for_an_unknown_family() {
    let _guard = lock_current_config();
    let loader = FontconfigLoader::new().expect("Fontconfig initializes");

    let mut pattern = Pattern::new(&loader.fc);
    pattern.add_string(FC_FAMILY, &CString::new(UNKNOWN_FAMILY).unwrap());
    // SAFETY: `pattern` owns a valid `FcPattern`, and a null config means the current one.
    unsafe {
        (LIB.FcConfigSubstitute)(std::ptr::null_mut(), pattern.as_mut_ptr(), FcMatchPattern);
        (LIB.FcDefaultSubstitute)(pattern.as_mut_ptr());
    }
    let sorted = sort_fonts(&pattern, true /* trim */);
    let Some(first) = sorted.iter().next() else {
        // No fonts installed: nothing to fall back to.
        return;
    };
    let substitute = first.filename().map(ToOwned::to_owned);
    if FontconfigLoader::parse_font(first, ValidateFontSupportsEn::No).is_err() {
        // A font the loader cannot use (a bitmap font) is left out whatever the order.
        return;
    }
    let substitute = substitute.expect("a parsed font has a file");

    let paths = fallback_paths(&loader, UNKNOWN_FAMILY);
    assert!(
        paths
            .iter()
            .any(|path| path.to_str() == Some(substitute.as_str())),
        "the font Fontconfig substitutes for an unknown family ({substitute}) is a fallback, got {paths:?}"
    );
}

/// Makes a configuration of its own Fontconfig's current one, and puts the earlier one back when
/// dropped.
struct CurrentConfig {
    earlier: *mut FcConfig,
}

impl CurrentConfig {
    fn load(file: &Path) -> Self {
        let file = CString::new(file.as_os_str().as_bytes()).unwrap();
        // SAFETY: a null config means the current one, which `FcConfigReference` keeps alive until
        // `drop` releases it. `FcConfigSetCurrent` takes a reference of its own to the new config,
        // so ours is released here.
        unsafe {
            let earlier = (LIB.FcConfigReference)(std::ptr::null_mut());
            let config = (LIB.FcConfigCreate)();
            let complain = 1;
            assert_eq!(
                (LIB.FcConfigParseAndLoad)(config, file.as_ptr().cast(), complain),
                1,
                "the test's configuration loads"
            );
            assert_eq!((LIB.FcConfigSetCurrent)(config), 1);
            (LIB.FcConfigDestroy)(config);
            Self { earlier }
        }
    }
}

impl Drop for CurrentConfig {
    fn drop(&mut self) {
        // SAFETY: `earlier` is the reference taken in `load`.
        unsafe {
            (LIB.FcConfigSetCurrent)(self.earlier);
            (LIB.FcConfigDestroy)(self.earlier);
        }
    }
}

#[test]
fn fallback_fonts_follow_the_rules_of_the_fontconfig_configuration() {
    let _guard = lock_current_config();
    let loader = FontconfigLoader::new().expect("Fontconfig initializes");

    // A configuration that knows only the bundled Hack and Roboto and has a `prefer` rule for
    // each: whichever of the two a bare pattern sorts first, one rule asks for the other.
    let bundled_fonts: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "..",
        "..",
        "app",
        "assets",
        "bundled",
        "fonts",
    ]
    .iter()
    .collect();
    let dir = tempfile::tempdir().expect("temporary directory");
    let config_file = dir.path().join("fonts.conf");
    std::fs::write(
        &config_file,
        format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir>{hack}</dir>
  <dir>{roboto}</dir>
  <cachedir>{cache}</cachedir>
  <alias>
    <family>Family That Prefers Hack</family>
    <prefer><family>Hack</family></prefer>
  </alias>
  <alias>
    <family>Family That Prefers Roboto</family>
    <prefer><family>Roboto</family></prefer>
  </alias>
</fontconfig>
"#,
            hack = bundled_fonts.join("hack").display(),
            roboto = bundled_fonts.join("roboto").display(),
            cache = dir.path().join("cache").display(),
        ),
    )
    .expect("write the configuration");
    let _config = CurrentConfig::load(&config_file);

    for (family_name, preferred) in [
        ("Family That Prefers Hack", "Hack-Regular.ttf"),
        ("Family That Prefers Roboto", "Roboto-Regular.ttf"),
    ] {
        let paths = fallback_paths(&loader, family_name);
        assert_eq!(
            paths.first().and_then(|path| path.file_name()),
            Some(preferred.as_ref()),
            "the first fallback of {family_name} is the font its rule prefers, got {paths:?}"
        );
    }
}
