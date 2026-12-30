//! The few values that belong to whoever publishes Overgrove. None of them is a secret.

/// Microsoft "Application (client) ID". While this is empty, sign-in, offline accounts and capes stay locked.
pub const MICROSOFT_APP: &str = match option_env!("OVERGROVE_MICROSOFT_APP") { Some(v) => v, None => "" };
/// Discord application ID, for the "Playing" status.
pub const DISCORD_APP: &str = "1586774654935105689";
/// "owner/name" on GitHub. While this is empty, there are no updates, and bug reports are copied instead of opened.
pub const REPOSITORY: &str = match option_env!("OVERGROVE_REPOSITORY") { Some(v) => v, None => "zourfr/overgrove" };
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
