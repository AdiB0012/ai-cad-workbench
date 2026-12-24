//! Local-only mode and the connection log as the window shows them (F-304,
//! NF-17). The guard itself is `acw-net`; the switch is kept in the app's
//! settings file.

use acw_net::{Connection, Net};
use serde::Serialize;

/// The privacy slice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PrivacyView {
    /// No network traffic except to this computer (F-304).
    pub local_only: bool,
    /// The connections the core asked for in this session, oldest first:
    /// the newest `acw_net::LOG_LIMIT`.
    pub connections: Vec<ConnectionView>,
    /// How many older connections the log dropped.
    pub dropped: u64,
    /// Why the settings file could not be read or written, until it can.
    pub settings_error: Option<String>,
}

/// One connection of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionView {
    pub at: String,
    pub purpose: String,
    pub host: String,
    pub port: u16,
    /// Whether the guard let it go.
    pub allowed: bool,
    pub local_only: bool,
    /// Whether it is under way; the status bar counts these.
    pub open: bool,
}

impl From<Connection> for ConnectionView {
    fn from(c: Connection) -> Self {
        Self {
            at: c.at,
            purpose: c.purpose,
            host: c.host,
            port: c.port,
            allowed: c.allowed,
            local_only: c.local_only,
            open: c.open,
        }
    }
}

/// The slice for `net`, or for local-only mode alone when the guard did not
/// start.
pub fn view(net: Option<&Net>, local_only: bool, settings_error: Option<&str>) -> PrivacyView {
    let log = net.map(Net::log).unwrap_or_default();
    PrivacyView {
        local_only: net.map_or(local_only, Net::local_only),
        connections: log.connections.into_iter().map(Into::into).collect(),
        dropped: log.dropped,
        settings_error: settings_error.map(str::to_string),
    }
}
