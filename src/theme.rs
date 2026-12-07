use crate::config::AppConfig;
use gtk4::gdk;
use gtk4::{CssProvider, STYLE_PROVIDER_PRIORITY_APPLICATION, style_context_add_provider_for_display};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperPalette {
    pub bg: String,
    pub surface: String,
    pub on_surface: String,
    pub on_variant: String,
    pub primary: String,
    pub on_primary: String,
    pub container: String,
    pub on_container: String,
    pub outline: String,
}

fn candidate_palette_paths() -> Vec<PathBuf> {
    let cache = dirs::cache_dir().unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".cache")
    });
    let config = dirs::config_dir().unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".config")
    });

    vec![
        cache.join("ryoku").join("colors.json"),
        cache.join("matugen").join("colors.json"),
        config.join("matugen").join("colors.json"),
        cache.join("wal").join("colors.json"),
    ]
}

fn extract_hex(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if s.starts_with('#') => Some(s.clone()),
        Value::Object(map) => {
            for key in ["color", "dark", "default", "hex"] {
                if let Some(sub) = map.get(key)
                    && let Some(hex) = extract_hex(sub)
                {
                    return Some(hex);
                }
            }
            None
        }
        _ => None,
    }
}

fn pick_key(root: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = root.get(*key)
            && let Some(hex) = extract_hex(v)
        {
            return Some(hex);
        }
    }
    if let Some(colors) = root.get("colors") {
        if let Some(dark) = colors.get("dark") {
            for key in keys {
                if let Some(v) = dark.get(*key)
                    && let Some(hex) = extract_hex(v)
                {
                    return Some(hex);
                }
            }
        }
        for key in keys {
            if let Some(v) = colors.get(*key)
                && let Some(hex) = extract_hex(v)
            {
                return Some(hex);
            }
        }
    }
    None
}

pub fn parse_palette_json(raw: &str) -> Option<WallpaperPalette> {
    let root: Value = serde_json::from_str(raw).ok()?;

    // Pywal format: { "special": { "background": "...", "foreground": "..." }, "colors": { "color4": "..." } }
    if let Some(special) = root.get("special")
        && let Some(bg) = pick_key(special, &["background"])
        && let Some(fg) = pick_key(special, &["foreground"])
    {
        let colors = root.get("colors").unwrap_or(&root);
        let primary = pick_key(colors, &["color4", "color5", "color6"]).unwrap_or_else(|| fg.clone());
        let outline = pick_key(colors, &["color8", "color7"]).unwrap_or_else(|| "#47464f".to_string());
        return Some(WallpaperPalette {
            surface: bg.clone(),
            bg: bg.clone(),
            on_surface: fg.clone(),
            on_variant: outline.clone(),
            primary: primary.clone(),
            on_primary: bg,
            container: outline.clone(),
            on_container: fg,
            outline,
        });
    }

    // Matugen / flat or nested JSON
    let bg = pick_key(&root, &["background", "surface", "surface_dim"])?;
    let surface = pick_key(&root, &["surface", "background"]).unwrap_or_else(|| bg.clone());
    let on_surface = pick_key(&root, &["onSurface", "on_surface", "foreground", "on_background"])
        .unwrap_or_else(|| "#e5e1e9".to_string());
    let on_variant = pick_key(
        &root,
        &["onSurfaceVariant", "on_surface_variant", "outline"],
    )
    .unwrap_or_else(|| on_surface.clone());
    let primary = pick_key(&root, &["primary", "accent"])
        .unwrap_or_else(|| on_surface.clone());
    let on_primary = pick_key(&root, &["onPrimary", "on_primary"])
        .unwrap_or_else(|| bg.clone());
    let container = pick_key(&root, &["primaryContainer", "primary_container"])
        .unwrap_or_else(|| primary.clone());
    let on_container = pick_key(&root, &["onPrimaryContainer", "on_primary_container"])
        .unwrap_or_else(|| on_surface.clone());
    let outline = pick_key(&root, &["outlineVariant", "outline_variant", "outline"])
        .unwrap_or_else(|| "#47464f".to_string());

    Some(WallpaperPalette {
        bg,
        surface,
        on_surface,
        on_variant,
        primary,
        on_primary,
        container,
        on_container,
        outline,
    })
}

fn load_wallpaper_palette() -> Option<WallpaperPalette> {
    for path in candidate_palette_paths() {
        if let Ok(raw) = fs::read_to_string(&path)
            && let Some(pal) = parse_palette_json(&raw)
        {
            return Some(pal);
        }
    }
    None
}

pub fn create_provider() -> CssProvider {
    let provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        style_context_add_provider_for_display(
            &display,
            &provider,
            STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    provider
}

pub fn apply_theme(provider: &CssProvider, cfg: &AppConfig) {
    let mut css = String::from(
        r#"
.badge-pill {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    background-color: alpha(@accent_color, 0.16);
    color: @accent_color;
}
.index-pill {
    font-size: 11px;
    font-weight: 700;
    min-width: 22px;
    min-height: 22px;
    padding: 0 6px;
    border-radius: 6px;
    background-color: alpha(currentColor, 0.10);
}
.muted-badge {
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 999px;
    background-color: alpha(currentColor, 0.08);
    opacity: 0.8;
}
.compact-list row.activatable {
    min-height: 44px;
    padding-top: 2px;
    padding-bottom: 2px;
}
.mono-preview {
    font-family: monospace;
    font-size: 12px;
}
"#,
    );

    if cfg.appearance.follow_wallpaper_colors
        && let Some(p) = load_wallpaper_palette()
    {
        css.push_str(&format!(
            r#"
@define-color window_bg_color {bg};
@define-color window_fg_color {on_surface};
@define-color view_bg_color {surface};
@define-color view_fg_color {on_surface};
@define-color headerbar_bg_color {bg};
@define-color headerbar_fg_color {on_surface};
@define-color card_bg_color mix({surface}, {on_surface}, 0.045);
@define-color card_fg_color {on_surface};
@define-color dialog_bg_color {bg};
@define-color dialog_fg_color {on_surface};
@define-color popover_bg_color mix({surface}, {on_surface}, 0.06);
@define-color popover_fg_color {on_surface};
@define-color accent_bg_color {primary};
@define-color accent_fg_color {on_primary};
@define-color accent_color {primary};

.badge-pill {{
    background-color: {container};
    color: {on_container};
}}
.index-pill {{
    background-color: alpha({primary}, 0.16);
    color: {primary};
}}
.dim-label {{
    color: {on_variant};
}}
list.boxed-list {{
    border: 1px solid alpha({outline}, 0.55);
}}
"#,
            bg = p.bg,
            surface = p.surface,
            on_surface = p.on_surface,
            on_variant = p.on_variant,
            primary = p.primary,
            on_primary = p.on_primary,
            container = p.container,
            on_container = p.on_container,
            outline = p.outline,
        ));
    }

    provider.load_from_string(&css);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_matugen_nested_matugen_and_pywal() {
        let flat = r##"{"background":"#131318","onSurface":"#e5e1e9","primary":"#c3c1ff"}"##;
        let p1 = parse_palette_json(flat).unwrap();
        assert_eq!(p1.bg, "#131318");
        assert_eq!(p1.primary, "#c3c1ff");

        let nested = r##"{"colors":{"background":{"dark":{"color":"#101418"}},"on_surface":{"dark":{"color":"#dfe3e7"}},"primary":{"dark":{"color":"#90cdf4"}}}}"##;
        let p2 = parse_palette_json(nested).unwrap();
        assert_eq!(p2.bg, "#101418");
        assert_eq!(p2.on_surface, "#dfe3e7");
        assert_eq!(p2.primary, "#90cdf4");

        let pywal = r##"{"special":{"background":"#0f0f14","foreground":"#e0def4"},"colors":{"color4":"#9ccfd8","color8":"#6e6a86"}}"##;
        let p3 = parse_palette_json(pywal).unwrap();
        assert_eq!(p3.bg, "#0f0f14");
        assert_eq!(p3.on_surface, "#e0def4");
        assert_eq!(p3.primary, "#9ccfd8");
    }
}
