//! Bundled and user themes.

use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::{App, SharedString};

use crate::paths::DataPaths;
use notechest_editor::touch;

const BUNDLED: &str = include_str!("../../../assets/themes/notechest.json");
pub const DEFAULT_THEME: &str = "Midnight";

/// Start the component library with the bundled fonts.
///
/// They go first: the library looks for the monospace font of the system unless the theme
/// names another one, and GPUI panics when it finds neither that font nor one of its own
/// list of common ones (Android, or a Linux with few fonts).
pub fn start(cx: &mut App) {
    load_fonts(cx);
    let mut theme = Theme::default();
    theme.font_family = notechest_doc::fonts::TEXT_FAMILY.into();
    theme.mono_font_family = notechest_doc::fonts::MONO_FAMILY.into();
    cx.set_global(theme);
    // Our views are laid out from left to right in every language. By itself the library would
    // mirror its own parts when the system reads from right to left: the close button of a
    // dialog fell on its title.
    gpui_kit::base::LayoutDirection::Ltr.set_global(cx);
    gpui_kit::init(cx);
    // What the library puts in a theme of its own.
    let registry = ThemeRegistry::global(cx);
    let light = registry.default_light_theme().clone();
    let dark = registry.default_dark_theme().clone();
    Theme::update(cx, |t| {
        t.light_theme = light;
        t.dark_theme = dark;
    });
}

/// Register the bundled fonts with the text system.
fn load_fonts(cx: &mut App) {
    let fonts = notechest_doc::fonts::ALL
        .iter()
        .map(|b| std::borrow::Cow::Borrowed(*b))
        .collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        tracing::error!("bundled fonts: {e:#}");
    }
}

/// Register bundled themes and any `*.json` theme files in the user's theme folder.
pub fn init(paths: &DataPaths, cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    if let Err(e) = registry.load_themes_from_str(BUNDLED) {
        tracing::error!("bundled themes: {e:#}");
    }
    let dir = paths.themes();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Err(e) = ThemeRegistry::global_mut(cx).load_themes_from_str(&text)
            {
                tracing::warn!("theme {}: {e:#}", path.display());
            }
        }
    }
}

/// Theme names, bundled first then user themes, alphabetically.
pub fn names(cx: &App) -> Vec<SharedString> {
    let mut names: Vec<SharedString> = ThemeRegistry::global(cx).themes().keys().cloned().collect();
    names.sort();
    names
}

/// Apply a theme by name, falling back to the default.
pub fn apply(name: &str, cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let config = registry
        .themes()
        .get(name)
        .or_else(|| registry.themes().get(DEFAULT_THEME))
        .cloned();
    if let Some(config) = config {
        let mode = config.mode;
        // The bundled fonts, whatever the theme file says, so text looks the same on
        // every system. See `start` for what looking for another one can do.
        let mut config = (*config).clone();
        config.font_family = Some(notechest_doc::fonts::TEXT_FAMILY.into());
        config.mono_font_family = Some(notechest_doc::fonts::MONO_FAMILY.into());
        let config = std::rc::Rc::new(config);
        Theme::update(cx, |t| t.apply_config(&config));
        Theme::change(mode, None, cx);
        if let Some(host) = crate::host::get() {
            (host.dark)(mode.is_dark());
        }
        Theme::update(cx, |t| {
            // Scrollbars that only show while scrolling hide that a list or card goes on.
            t.scrollbar_mode = if touch::PHONE {
                ScrollbarMode::Scrolling
            } else {
                ScrollbarMode::Always
            };
        });
    }
}
