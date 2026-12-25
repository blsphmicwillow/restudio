//! User settings, kept in `config.toml`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context, Error, Result};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::store::write_atomic;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Renderer {
    /// Direct3D translated to Vulkan. Fastest on current graphics cards.
    #[default]
    Dxvk,
    /// DXVK for cards limited to Vulkan 1.1 or 1.2.
    DxvkSarek,
    /// Studio's own Vulkan support, with no Direct3D in between.
    Vulkan,
    /// Wine's own translation, for machines without Vulkan.
    Opengl,
}

impl Renderer {
    pub const ALL: [Self; 4] = [Self::Dxvk, Self::DxvkSarek, Self::Vulkan, Self::Opengl];
}

/// A colour written as `#7c3aed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Colour(pub [u8; 3]);

impl Colour {
    /// The blue of Studio's own buttons. As the accent it changes nothing.
    pub const ROBLOX: Self = Self([0x33, 0x5f, 0xff]);
    pub const PURPLE: Self = Self([0x7c, 0x3a, 0xed]);
}

impl FromStr for Colour {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        text.strip_prefix('#')
            .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .map(|v| Self([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
            .with_context(|| format!("{text:?} is not a colour like \"#7c3aed\""))
    }
}

impl TryFrom<String> for Colour {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02X}{g:02X}{b:02X}")
    }
}

impl From<Colour> for String {
    fn from(c: Colour) -> Self {
        c.to_string()
    }
}

/// The background of Studio's panels in its dark theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Panels {
    /// As Roblox made them.
    Grey,
    /// A little of the accent in the grey.
    #[default]
    Tinted,
    Black,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub renderer: Renderer,
    /// Takes the place of blue in Studio.
    pub accent: Colour,
    pub panels: Panels,
    /// A Wine folder to use in place of the one ReStudio manages.
    pub wine: Option<PathBuf>,
    /// A command that wraps Studio, such as `gamemoderun`.
    pub launcher: String,
    /// WebView2 version for Studio's built-in browser. Empty to go without.
    pub webview: String,
    /// Extra environment variables for Studio.
    pub env: BTreeMap<String, String>,
    /// Studio fast flags.
    pub fflags: BTreeMap<String, toml::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            renderer: Renderer::default(),
            accent: Colour::PURPLE,
            panels: Panels::default(),
            wine: None,
            launcher: String::new(),
            // The version the Vinegar project tests its Wine build against.
            webview: "159.0.4402.55".into(),
            env: BTreeMap::new(),
            fflags: BTreeMap::new(),
        }
    }
}

/// Roblox shows its new sign-in page, the one with our logo, to this percentage
/// of computers. The others get a web page that needs far more memory.
/// shortcut: Roblox renames this for each trial, see PCStudioApp's flag list
/// when the old page comes back.
const NEW_SIGN_IN: &str = "FIntStudioLoginPageRolloutPercent4";

impl Config {
    pub fn load(paths: &Paths) -> Result<Self> {
        match fs::read_to_string(paths.config_file()) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("{} has a mistake", paths.config_file().display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        write_atomic(
            &paths.config_file(),
            toml::to_string_pretty(self)?.as_bytes(),
        )
    }

    /// Fast flags to apply, with the renderer's own flags taking precedence.
    pub fn flags(&self) -> Result<serde_json::Value> {
        let mut flags = serde_json::to_value(&self.fflags)?;
        let map = flags.as_object_mut().context("fflags must be a table")?;
        map.entry(NEW_SIGN_IN).or_insert_with(|| 100.into());
        // The other choices are all Direct3D 11 as far as Studio is concerned.
        let wanted = match self.renderer {
            Renderer::Vulkan => "Vulkan",
            Renderer::Dxvk | Renderer::DxvkSarek | Renderer::Opengl => "D3D11",
        };
        for api in ["D3D11", "D3D11FL10", "Vulkan", "OpenGL"] {
            let on = api == wanted;
            map.insert(format!("FFlagDebugGraphicsPrefer{api}"), on.into());
            map.insert(format!("FFlagDebugGraphicsDisable{api}"), (!on).into());
        }
        Ok(flags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_saving_and_loading() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        assert_eq!(Config::load(&paths).unwrap(), Config::default());
        let mut c = Config {
            renderer: Renderer::DxvkSarek,
            launcher: "gamemoderun".into(),
            accent: Colour([1, 2, 255]),
            panels: Panels::Black,
            ..Default::default()
        };
        c.fflags.insert("DFIntX".into(), 5.into());
        c.save(&paths).unwrap();
        assert_eq!(Config::load(&paths).unwrap(), c);
    }

    #[test]
    fn a_misspelled_setting_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        write_atomic(&paths.config_file(), b"rendrer = \"dxvk\"").unwrap();
        assert!(format!("{:#}", Config::load(&paths).unwrap_err()).contains("rendrer"));
    }

    #[test]
    fn a_wrong_colour_is_reported() {
        for wrong in ["purple", "#12345", "#+12345", "7c3aed"] {
            let text = format!("accent = \"{wrong}\"");
            let error = toml::from_str::<Config>(&text).unwrap_err().to_string();
            assert!(error.contains("#7c3aed"), "{error}");
        }
    }

    #[test]
    fn flags_keep_their_types() {
        let c: Config = toml::from_str("[fflags]\nFFlagA = true\nDFIntB = 3").unwrap();
        let f = c.flags().unwrap();
        assert_eq!(
            (f["FFlagA"].as_bool(), f["DFIntB"].as_i64()),
            (Some(true), Some(3))
        );
        assert_eq!(f["FFlagDebugGraphicsPreferD3D11"], true);
        assert_eq!(f["FFlagDebugGraphicsPreferVulkan"], false);
    }

    #[test]
    fn the_new_sign_in_page_is_on_unless_the_user_says_otherwise() {
        assert_eq!(Config::default().flags().unwrap()[NEW_SIGN_IN], 100);
        let mut c = Config::default();
        c.fflags.insert(NEW_SIGN_IN.into(), 0.into());
        assert_eq!(c.flags().unwrap()[NEW_SIGN_IN], 0);
    }

    #[test]
    fn choosing_vulkan_turns_direct3d_off() {
        let c: Config = toml::from_str("renderer = \"vulkan\"").unwrap();
        let f = c.flags().unwrap();
        assert_eq!(f["FFlagDebugGraphicsPreferVulkan"], true);
        assert_eq!(f["FFlagDebugGraphicsDisableVulkan"], false);
        assert_eq!(f["FFlagDebugGraphicsDisableD3D11"], true);
    }
}
