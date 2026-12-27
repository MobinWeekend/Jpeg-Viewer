//! The colored circles on Home.

use super::*;

/// One Home circle: System first, then each header.
pub struct HomeIndicator {
    pub name: String,
    pub color: String,
    /// Drawn as a ring instead of a disc.
    pub hollow: bool,
    /// Tooltip wording.
    pub state: &'static str,
}

pub fn home_indicators() -> Vec<HomeIndicator> {
    home_indicators_for(config())
}

/// Every circle, System included, is hollow exactly while it is hiding.
pub(super) fn home_indicators_for(config: &Config) -> Vec<HomeIndicator> {
    let on = config.enabled && config.exclusions_enabled;
    let uses_system = |config: &Config| {
        [
            Switch::DotHidden,
            Switch::OsHidden,
            Switch::WindowsSystem,
            Switch::HiddenFiles,
            Switch::Nomedia,
        ]
        .into_iter()
        .any(|switch| switch.applies_here() && switch.get(config))
    };
    let state = |hiding: bool| if hiding { "hidden" } else { "shown" };
    let hiding = config.enabled && uses_system(config);
    std::iter::once(HomeIndicator {
        name: "System".to_owned(),
        color: "#8a8a8a".to_owned(),
        hollow: hiding,
        state: state(hiding),
    })
    .chain(config.headers.iter().map(|h| HomeIndicator {
        name: h.name.clone(),
        color: h.display_color().to_owned(),
        hollow: on && h.enabled,
        state: state(on && h.enabled),
    }))
    .collect()
}

pub fn home_indicator_enabled() -> bool {
    config().home_indicator
}

pub fn set_home_indicator(on: bool) -> Result<(), String> {
    save_flag(None, "home_indicator", on)
}
