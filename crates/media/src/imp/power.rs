//! Whether the Mac has power to spare.
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

/// It is hot, or saves energy: what is only done in case it is needed is left.
pub fn strained() -> bool {
    let p = NSProcessInfo::processInfo();
    let t = p.thermalState();
    t == NSProcessInfoThermalState::Serious || t == NSProcessInfoThermalState::Critical || p.isLowPowerModeEnabled()
}
