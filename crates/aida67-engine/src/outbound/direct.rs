//! Direct TCP outbound connector for bypassed domains and apps.

use std::time::Duration;

use crate::error::EngineError;
use crate::outbound::{connect_tcp, BoxStream, TargetAddr};

/// Opens a direct unproxied TCP connection to `target`.
pub async fn connect(target: &TargetAddr, limit: Duration) -> Result<BoxStream, EngineError> {
    let stream = connect_tcp(&target.host, target.port, limit).await?;
    Ok(Box::new(stream))
}
