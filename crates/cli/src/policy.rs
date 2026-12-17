/// Whether a command must run online or may access local state directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPolicy {
    OnlineOnly,
    OnlinePreferred,
    OfflineAllowed,
}
