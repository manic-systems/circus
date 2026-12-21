//! Runner-side TLS. Builds a `tokio_rustls::TlsAcceptor` from the
//! configured server identity. When `client_ca_file` is set the acceptor
//! verifies any client cert an agent presents, and can require one when
//! `require_client_cert` is enabled. CN pinning runs after the handshake,
//! where it can compare the verified cert identity with the agent's registered
//! name.

use std::sync::Arc;

use circus_config::RpcTlsConfig;
use misstep::{ResultExt as _, report};
use rustls::{
  RootCertStore,
  ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
  server::WebPkiClientVerifier,
};
use tokio_rustls::TlsAcceptor;

/// Build an acceptor honoring `cfg`. Errors out on missing files or
/// malformed PEM; never panics.
///
/// # Errors
///
/// Returns any underlying IO or rustls error.
pub fn build_acceptor(cfg: &RpcTlsConfig) -> misstep::Result<TlsAcceptor> {
  let cert_bytes = std::fs::read(&cfg.cert_file)
    .with_context(|| format!("read cert {}", cfg.cert_file.display()))?;
  let cert_chain: Vec<_> =
    CertificateDer::pem_slice_iter(&cert_bytes).collect::<Result<_, _>>()?;

  let key_bytes = std::fs::read(&cfg.key_file)
    .with_context(|| format!("read key {}", cfg.key_file.display()))?;
  let key = PrivateKeyDer::from_pem_slice(&key_bytes).map_err(|e| {
    report!("no usable private key in {}: {e}", cfg.key_file.display())
  })?;

  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let server_cfg = if let Some(ca_path) = &cfg.client_ca_file {
    let ca_bytes = std::fs::read(ca_path)
      .with_context(|| format!("read client CA {}", ca_path.display()))?;
    let mut roots = RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(&ca_bytes) {
      roots.add(cert?)?;
    }
    let builder = WebPkiClientVerifier::builder_with_provider(
      Arc::new(roots),
      Arc::clone(&provider),
    );
    let verifier = if cfg.require_client_cert {
      builder.build()?
    } else {
      builder.allow_unauthenticated().build()?
    };
    ServerConfig::builder_with_provider(Arc::clone(&provider))
      .with_safe_default_protocol_versions()?
      .with_client_cert_verifier(verifier)
      .with_single_cert(cert_chain, key)?
  } else {
    ServerConfig::builder_with_provider(provider)
      .with_safe_default_protocol_versions()?
      .with_no_client_auth()
      .with_single_cert(cert_chain, key)?
  };

  Ok(TlsAcceptor::from(Arc::new(server_cfg)))
}
