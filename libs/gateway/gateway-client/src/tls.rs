//! `wss://` straight to the gateway, without the relay
//! hop. Built only with the `rustls-tls` feature: rustls with the ring
//! provider and the webpki roots (no platform TLS library, so an iOS FFI or a
//! Linux TUI links the same code). The handshake runs over whatever byte
//! stream the dialer opened, so a shell's own transport gets TLS too.

use std::sync::{Arc, OnceLock};

use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore};
use tokio_rustls::TlsConnector;

use crate::BoxedIo;

/// The TLS settings every `wss://` dial shares (built once).
fn tls_config() -> std::io::Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config.clone());
    }
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(std::io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(CONFIG.get_or_init(|| Arc::new(config)).clone())
}

/// The host a `wss://` URL names, without its port or IPv6 brackets.
pub(crate) fn url_host(url: &str) -> Option<&str> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("ws://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => {
            let (inside, after) = v6.split_once(']')?;
            if !after.is_empty() && !after.starts_with(':') {
                return None;
            }
            inside
        }
        None => authority.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

/// TLS over `stream` when the URL is `wss://`; any other URL passes through.
pub(crate) async fn wrap(url: &str, stream: BoxedIo) -> std::io::Result<BoxedIo> {
    if !url.starts_with("wss://") {
        return Ok(stream);
    }
    let host = url_host(url).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "wss url names no host")
    })?;
    let name = ServerName::try_from(host.to_owned())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    let tls = TlsConnector::from(tls_config()?)
        .connect(name, stream)
        .await?;
    Ok(Box::new(tls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_drops_the_port_and_the_brackets() {
        assert_eq!(
            url_host("wss://gateway.example:443/ws"),
            Some("gateway.example")
        );
        assert_eq!(url_host("wss://gateway.example"), Some("gateway.example"));
        assert_eq!(url_host("wss://[::1]:8443"), Some("::1"));
        assert_eq!(url_host("wss://:443"), None);
    }

    #[test]
    fn the_settings_build_with_the_webpki_roots() {
        let config = tls_config().unwrap();
        assert!(Arc::ptr_eq(&config, &tls_config().unwrap()), "built once");
    }
}
