use super::*;

#[derive(Clone)]
pub struct DeviceState {
    pub android_avds: Vec<String>,
    pub android_avds_loaded: bool,
    pub selected_avd: String,
    pub mobile_build: MobileBuildState,
    /// Display name for the vphone guest, mirrored into the panel's slot so
    /// the shared text-capture mechanism can edit it.
    pub vphone_label: String,
    /// Pairing code typed/pasted into the iPhone Emulator attach field.
    pub vphone_pairing_draft: String,
    /// Last Computer Use probe result, shown in its panel. Cached because
    /// reading the display opens an input connection, which can raise an OS
    /// permission prompt — not something to do from a render tick.
    pub cua_probe: Option<String>,
}

impl HadesNativeState {
}
