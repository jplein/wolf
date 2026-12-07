//! The methods of [`FfiConfig`], the resolved user configuration.

use crate::discriminants::appearance;
use crate::{guarded, FfiConfig};
use wolf_core::Appearance;

impl FfiConfig {
    /// Projects a [`wolf_core::WolfConfig`] into the opaque bridge type.
    pub(crate) fn of(config: wolf_core::WolfConfig) -> Self {
        let appearance = match config.appearance {
            Appearance::Auto => appearance::AUTO,
            Appearance::Dark => appearance::DARK,
            Appearance::Light => appearance::LIGHT,
        };
        FfiConfig {
            font_family: config.font_family,
            font_size: config.font_size,
            line_height: config.line_height,
            appearance,
            macos_option_as_alt: config.macos_option_as_alt,
        }
    }

    /// The resolved font family name (e.g. `"iA Writer Mono S"`).
    #[must_use]
    pub fn font_family(&self) -> String {
        guarded(None, String::new(), || self.font_family.clone())
    }

    /// The resolved font size, in points.
    #[must_use]
    pub fn font_size(&self) -> f64 {
        guarded(None, 0.0, || self.font_size)
    }

    /// The resolved line-height, as a percentage of the font size (`130.0` == 130%).
    #[must_use]
    pub fn line_height(&self) -> f64 {
        guarded(None, 0.0, || self.line_height)
    }

    /// The resolved appearance mode as a discriminant (`appearance::AUTO` /
    /// `DARK` / `LIGHT`). Swift maps it via the `AppearanceMode` raw-value enum.
    #[must_use]
    pub fn appearance(&self) -> u8 {
        guarded(None, 0, || self.appearance)
    }

    /// On macOS, whether the Option key acts as Alt (`<M-…>` mappings) rather
    /// than composing accented characters. Defaults to `false` (option-as-option).
    #[must_use]
    pub fn macos_option_as_alt(&self) -> bool {
        guarded(None, false, || self.macos_option_as_alt)
    }
}
