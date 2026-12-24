#![allow(unused_imports)]

use std::time::Duration;

use snapfire_fsr_service::{TransportError, TransportOptions};

#[cfg(feature = "grpc")]
fn unsupported(error: &TransportError, option: &str) -> bool {
  matches!(error, TransportError::Unsupported { option: o, .. } if o == option)
}

#[cfg(any(feature = "http", feature = "graphql", feature = "grpc"))]
const NOT_PEM: &[u8] = b"not a pem document";

#[cfg(feature = "http")]
mod http {
  use snapfire_fsr_service::HttpTransport;

  use super::*;

  #[test]
  fn a_root_certificate_that_is_not_der_is_a_root_certificate_error() {
    let error = HttpTransport::with_options("https://api.invalid", &TransportOptions::new().root_certificate(vec![1, 2, 3])).err().unwrap();
    assert!(matches!(error, TransportError::RootCertificate(_)), "{error}");
  }

  #[test]
  fn a_proxy_url_the_client_cannot_use_is_a_proxy_error() {
    let error = HttpTransport::with_options("http://api.invalid", &TransportOptions::new().proxy("ftp://proxy.invalid")).err().unwrap();
    assert!(matches!(error, TransportError::Proxy { .. }), "{error}");
  }

  #[test]
  fn a_client_identity_that_is_not_pem_is_an_identity_error_over_http() {
    let error = HttpTransport::with_options("https://api.invalid", &TransportOptions::new().identity(NOT_PEM.to_vec(), NOT_PEM.to_vec())).err().unwrap();
    assert!(matches!(error, TransportError::Identity(_)), "{error}");
  }

  #[test]
  fn keep_alive_and_max_connections_are_accepted_over_http() {
    let options = TransportOptions::new().max_connections(4).keep_alive(Duration::from_secs(10), Duration::from_secs(5));
    assert!(HttpTransport::with_options("http://api.invalid", &options).is_ok());
  }
}

#[cfg(feature = "graphql")]
mod graphql {
  use snapfire_fsr_service::{import_graphql, GraphqlTransport};

  use super::*;

  const SCHEMA: &str = "type Query { ping: String }\nquery Ping { ping }\n";

  fn imported() -> snapfire_fsr_service::ImportedGraphql {
    import_graphql(SCHEMA, "pinger").unwrap()
  }

  #[test]
  fn a_root_certificate_that_is_not_der_is_a_root_certificate_error() {
    let error = GraphqlTransport::with_options("https://api.invalid/graphql", &imported(), &TransportOptions::new().root_certificate(vec![1, 2, 3])).err().unwrap();
    assert!(matches!(error, TransportError::RootCertificate(_)), "{error}");
  }

  #[test]
  fn a_proxy_url_the_client_cannot_use_is_a_proxy_error() {
    let error = GraphqlTransport::with_options("http://api.invalid/graphql", &imported(), &TransportOptions::new().proxy("ftp://proxy.invalid")).err().unwrap();
    assert!(matches!(error, TransportError::Proxy { .. }), "{error}");
  }

  #[test]
  fn a_client_identity_that_is_not_pem_is_an_identity_error_over_graphql() {
    let error = GraphqlTransport::with_options("https://api.invalid/graphql", &imported(), &TransportOptions::new().identity(NOT_PEM.to_vec(), NOT_PEM.to_vec())).err().unwrap();
    assert!(matches!(error, TransportError::Identity(_)), "{error}");
  }

  #[test]
  fn keep_alive_and_max_connections_are_accepted_over_graphql() {
    let options = TransportOptions::new().max_connections(4).keep_alive(Duration::from_secs(10), Duration::from_secs(5));
    assert!(GraphqlTransport::with_options("http://api.invalid/graphql", &imported(), &options).is_ok());
  }
}

#[cfg(feature = "grpc")]
mod grpc {
  use snapfire_fsr_service::{import_proto_source, GrpcTransport, ImportedProto};

  use super::*;

  const PROTO: &str = "syntax = \"proto3\"; package p; message M { string s = 1; } service S { rpc Get (M) returns (M); }";

  fn imported() -> ImportedProto {
    import_proto_source("p.proto", PROTO, "p").unwrap()
  }

  #[test]
  fn a_root_certificate_that_is_not_der_is_a_root_certificate_error() {
    let error = GrpcTransport::with_options("https://api.invalid:443", &imported(), &TransportOptions::new().root_certificate(vec![1, 2, 3])).err().unwrap();
    assert!(matches!(error, TransportError::RootCertificate(_)), "{error}");
  }

  #[test]
  fn a_client_identity_that_is_not_pem_is_an_identity_error() {
    let error = GrpcTransport::with_options("https://api.invalid:443", &imported(), &TransportOptions::new().identity(NOT_PEM.to_vec(), NOT_PEM.to_vec())).err().unwrap();
    assert!(matches!(error, TransportError::Identity(_)), "{error}");
  }

  #[test]
  fn a_proxy_or_a_connection_limit_is_unsupported_over_grpc() {
    let proxy = GrpcTransport::with_options("http://api.invalid:50051", &imported(), &TransportOptions::new().proxy("http://proxy.invalid:3128")).err().unwrap();
    assert!(unsupported(&proxy, "proxy"), "{proxy}");
    let limit = GrpcTransport::with_options("http://api.invalid:50051", &imported(), &TransportOptions::new().max_connections(4)).err().unwrap();
    assert!(unsupported(&limit, "max_connections"), "{limit}");
  }

  #[test]
  fn a_base_url_that_does_not_parse_is_a_url_error() {
    let error = GrpcTransport::with_options("not a url", &imported(), &TransportOptions::new()).err().unwrap();
    assert!(matches!(error, TransportError::Url { .. }), "{error}");
  }

  #[test]
  fn keep_alive_is_accepted_over_grpc() {
    let options = TransportOptions::new().keep_alive(Duration::from_secs(10), Duration::from_secs(5));
    assert!(GrpcTransport::with_options("http://api.invalid:50051", &imported(), &options).is_ok());
  }

  mod handshake {
    use std::sync::Arc;

    use rustls::client::danger::HandshakeSignatureValid;
    use rustls::crypto::CryptoProvider;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, UnixTime};
    use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
    use rustls::{DigitallySignedStruct, DistinguishedName, NamedGroup, SignatureScheme};
    use snapfire_fsr_service::{Call, Transport};

    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
      std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tls").join(name)).unwrap()
    }

    fn certificates(name: &str) -> Vec<CertificateDer<'static>> {
      CertificateDer::pem_slice_iter(&fixture(name)).collect::<Result<_, _>>().unwrap()
    }

    /// Takes any client certificate, so the server can report the one it was shown.
    #[derive(Debug)]
    struct AnyClient(Arc<CryptoProvider>);

    impl ClientCertVerifier for AnyClient {
      fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
      }

      fn verify_client_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
      }

      fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
      }

      fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
      }

      fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
      }
    }

    /// What the server saw of one handshake: the key exchange group, the ALPN protocol and the client's certificate.
    type Seen = (Option<NamedGroup>, Option<Vec<u8>>, Option<Vec<u8>>);

    /// Accepts one TLS connection as `localhost` with the `a` certificate and reports the handshake.
    async fn server() -> (u16, tokio::sync::oneshot::Receiver<Seen>) {
      let provider = fibre_tls::crypto_provider();
      let key = PrivateKeyDer::from_pem_slice(&fixture("a-key.pem")).unwrap();
      let mut config = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(Arc::new(AnyClient(provider)))
        .with_single_cert(certificates("a-cert.pem"), key)
        .unwrap();
      config.alpn_protocols = vec![b"h2".to_vec()];
      let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
      let port = listener.local_addr().unwrap().port();
      let (seen, heard) = tokio::sync::oneshot::channel();
      tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let stream = tokio_rustls::TlsAcceptor::from(Arc::new(config)).accept(stream).await.unwrap();
        let session = stream.get_ref().1;
        let group = session.negotiated_key_exchange_group().map(|group| group.name());
        let client = session.peer_certificates().and_then(|chain| chain.first()).map(|cert| cert.to_vec());
        let _ = seen.send((group, session.alpn_protocol().map(<[u8]>::to_vec), client));
        let answer = hyper::service::service_fn(|_| async {
          const MESSAGE: &[u8] = &[0, 0, 0, 0, 5, 0x0a, 3, b't', b'l', b's'];
          let mut trailers = ::http::HeaderMap::new();
          trailers.insert("grpc-status", ::http::HeaderValue::from_static("0"));
          let frames = futures::stream::iter([Ok::<_, std::convert::Infallible>(hyper::body::Frame::data(bytes::Bytes::from_static(MESSAGE))), Ok(hyper::body::Frame::trailers(trailers))]);
          ::http::Response::builder().header("content-type", "application/grpc").body(http_body_util::StreamBody::new(frames))
        });
        let _ = hyper::server::conn::http2::Builder::new(hyper_util::rt::TokioExecutor::new()).serve_connection(hyper_util::rt::TokioIo::new(stream), answer).await;
      });
      (port, heard)
    }

    #[tokio::test]
    async fn a_call_over_tls_trusts_its_root_presents_its_identity_and_agrees_the_post_quantum_hybrid() {
      let (port, heard) = server().await;
      let root = certificates("a-ca.pem").remove(0).to_vec();
      let options = TransportOptions::new().root_certificate(root).identity(fixture("b-cert.pem"), fixture("b-key.pem"));
      let transport = GrpcTransport::with_options(&format!("https://localhost:{port}"), &imported(), &options).unwrap();
      let answered = tokio::time::timeout(Duration::from_secs(5), transport.call(Call::new("p", "get", Default::default()))).await.expect("the call never finished").unwrap();
      let snapfire_fsr_core::Value::Map(answered) = answered else { panic!("a record: {answered:?}") };
      assert_eq!(answered.get("s"), Some(&snapfire_fsr_core::Value::str("tls")));
      let (group, alpn, client) = tokio::time::timeout(Duration::from_secs(5), heard).await.expect("the client never finished a handshake").unwrap();
      assert_eq!(group, Some(NamedGroup::X25519MLKEM768));
      assert_eq!(alpn.as_deref(), Some(&b"h2"[..]));
      assert_eq!(client, Some(certificates("b-cert.pem").remove(0).to_vec()), "the client presented its identity");
    }
  }
}
