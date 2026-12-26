//! The devices that `grove share` names with each request it passes on, by the ID it gives each. A page that lets
//! something in for longer than the request can so end it with the device that did.
//!
//! A server takes these headers from a request of this computer alone, or from one whose sender proved who they are, and
//! uses them only to take something away.

/// The device that the request comes from.
pub const DEVICE_HEADER: &str = "grove-device";

/// The devices there are, with commas between.
pub const DEVICES_HEADER: &str = "grove-devices";
