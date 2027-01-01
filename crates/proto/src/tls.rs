//! Client-side TLS connector and RPC dialer shared by `circus-agent` and
//! `circus-evaluator`.

use std::{sync::Arc, time::Duration};

use capnp_rpc::{RpcSystem, rpc_twoparty_capnp, twoparty};
use circus_config::RpcClientTlsConfig;
use misstep::{ResultExt as _, bail, report};
use rustls::{
  ClientConfig,
  RootCertStore,
  pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject},
};
use tokio::net::TcpStream;
pub use tokio_rustls::TlsConnector;
use tokio_util::compat::{
  TokioAsyncReadCompatExt as _,
  TokioAsyncWriteCompatExt as _,
};

#[derive(Debug, Clone)]
pub struct RpcEndpoint {
  pub host: String,
  pub port: u16,
  pub tls:  Option<RpcClientTlsConfig>,
}

impl RpcEndpoint {
  /// Dial a Cap'n Proto runner over TCP (and TLS when `tls` is set).
  ///
  /// # Errors
  ///
  /// Returns an error on connection, TLS configuration, or handshake failure.
  pub async fn dial(
    &self,
    connect_timeout: Option<Duration>,
  ) -> misstep::Result<RpcSystem<rpc_twoparty_capnp::Side>> {
    let Self { host, port, tls } = self;
    tracing::info!(host = %host, port, tls = tls.is_some(), "dialing runner");
    let connect = TcpStream::connect((host.as_str(), *port));
    let socket = match connect_timeout {
      Some(limit) => {
        tokio::time::timeout(limit, connect)
          .await
          .map_err(|_| report!("connect to runner {host}:{port} timed out"))?
      },
      None => connect.await,
    }
    .with_context(|| format!("connect to runner {host}:{port}"))?;
    let _ = socket.set_nodelay(true);

    let rpc = if let Some(tls) = tls {
      let connector = build_client_connector(tls)?;
      let server_name = ServerName::try_from(host.clone())
        .map_err(|e| report!("invalid server name {host}: {e}"))?;
      let handshake = connector.connect(server_name, socket);
      let stream = match connect_timeout {
        Some(limit) => {
          tokio::time::timeout(limit, handshake)
            .await
            .map_err(|_| report!("TLS handshake with runner timed out"))?
        },
        None => handshake.await,
      }
      .context("TLS handshake with runner")?;
      let (rh, wh) = tokio::io::split(stream);
      let net = twoparty::VatNetwork::new(
        rh.compat(),
        wh.compat_write(),
        rpc_twoparty_capnp::Side::Client,
        capnp::message::ReaderOptions::default(),
      );
      RpcSystem::new(Box::new(net), None)
    } else {
      let (rh, wh) = socket.into_split();
      let net = twoparty::VatNetwork::new(
        rh.compat(),
        wh.compat_write(),
        rpc_twoparty_capnp::Side::Client,
        capnp::message::ReaderOptions::default(),
      );
      RpcSystem::new(Box::new(net), None)
    };
    Ok(rpc)
  }
}

/// Build a connector that trusts `ca_file` or the OS root store for the server.
/// When `cert_file` and `key_file` are both set it also presents them as the
/// client identity for mTLS.
///
/// # Errors
///
/// Returns an error on partial client identity, missing files, malformed PEM,
/// or unsupported key types.
pub fn build_client_connector(
  cfg: &RpcClientTlsConfig,
) -> misstep::Result<TlsConnector> {
  let client_identity = match (&cfg.cert_file, &cfg.key_file) {
    (Some(cert_file), Some(key_file)) => Some((cert_file, key_file)),
    (None, None) => None,
    (Some(cert_file), None) => {
      bail!(
        "RPC TLS cert_file {} requires key_file",
        cert_file.display()
      );
    },
    (None, Some(key_file)) => {
      bail!("RPC TLS key_file {} requires cert_file", key_file.display());
    },
  };

  let mut roots = RootCertStore::empty();
  if let Some(ca_file) = &cfg.ca_file {
    let ca_bytes = std::fs::read(ca_file)
      .with_context(|| format!("read TLS ca_file {}", ca_file.display()))?;
    for cert in CertificateDer::pem_slice_iter(&ca_bytes) {
      roots.add(cert?)?;
    }
  } else {
    let native = rustls_native_certs::load_native_certs();
    for err in &native.errors {
      tracing::warn!(%err, "skipping unparseable system certificate");
    }
    if native.certs.is_empty() {
      bail!("no system CA certificates found; set tls.ca_file explicitly");
    }
    roots.add_parsable_certificates(native.certs);
  }

  let provider = rustls::crypto::aws_lc_rs::default_provider();
  let builder = ClientConfig::builder_with_provider(Arc::new(provider))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots);
  let client_cfg = if let Some((cert_file, key_file)) = client_identity {
    let cert_bytes = std::fs::read(cert_file)
      .with_context(|| format!("read TLS cert_file {}", cert_file.display()))?;
    let cert_chain = CertificateDer::pem_slice_iter(&cert_bytes)
      .collect::<Result<Vec<_>, _>>()?;
    let key_bytes = std::fs::read(key_file)
      .with_context(|| format!("read TLS key_file {}", key_file.display()))?;
    let key = PrivateKeyDer::from_pem_slice(&key_bytes).map_err(|e| {
      report!("no usable private key in {}: {e}", key_file.display())
    })?;
    builder.with_client_auth_cert(cert_chain, key)?
  } else {
    builder.with_no_client_auth()
  };
  Ok(TlsConnector::from(Arc::new(client_cfg)))
}
