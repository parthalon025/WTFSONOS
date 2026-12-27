use std::net::SocketAddr;

use async_trait::async_trait;

use crate::error::Result;

/// Finds speakers. One answer is enough: a speaker lists all the others.
#[async_trait]
pub trait Discovery: Send + Sync {
    /// Addresses of speakers that may answer. Empty when none were found.
    async fn find(&self) -> Result<Vec<SocketAddr>>;
}

/// Always gives the same addresses. For tests, and for speakers added by hand.
#[derive(Debug, Clone, Default)]
pub struct StaticDiscovery(pub Vec<SocketAddr>);

#[async_trait]
impl Discovery for StaticDiscovery {
    async fn find(&self) -> Result<Vec<SocketAddr>> {
        Ok(self.0.clone())
    }
}
