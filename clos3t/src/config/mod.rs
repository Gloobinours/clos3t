use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

pub mod cli;
pub mod loader;

pub use loader::load;

/// Application config
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    /// The address and port used by the HTTP server.
    pub listen_addr: SocketAddr,

    /// The directory to store the object data.
    pub data_dir: PathBuf,

    /// The maximum amount of simultaneous connections.
    pub max_connections: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000),
            data_dir: PathBuf::from("./clos3t-data"),
            max_connections: 100,
        }
    }
}
