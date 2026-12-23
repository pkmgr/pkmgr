use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConfig, NamedGroup, RootCertStore, ServerConfig};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, TlsConnector};

async fn negotiated_group(
    client_groups: Option<Vec<&'static dyn rustls::crypto::SupportedKxGroup>>,
) -> NamedGroup {
    let certified_key = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
        .expect("generate an ephemeral test certificate");
    let certificate = CertificateDer::from(certified_key.cert.der().to_vec());
    let private_key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified_key.key_pair.serialize_der(),
    ));

    let server_config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("configure server protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![certificate.clone()], private_key)
    .expect("configure server certificate");

    let mut root_store = RootCertStore::empty();
    root_store
        .add(certificate)
        .expect("trust the ephemeral test certificate");

    let mut client_provider = rustls::crypto::aws_lc_rs::default_provider();
    if let Some(groups) = client_groups {
        client_provider.kx_groups = groups;
    }
    let client_config = ClientConfig::builder_with_provider(Arc::new(client_provider))
        .with_safe_default_protocol_versions()
        .expect("configure client protocol versions")
        .with_root_certificates(root_store)
        .with_no_client_auth();

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind test-only TLS listener");
    let address = listener.local_addr().expect("read listener address");
    let acceptor = TlsAcceptor::from(Arc::new(server_config));
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept TLS client");
        let stream = acceptor
            .accept(stream)
            .await
            .expect("complete server handshake");
        stream
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .expect("server negotiated a key exchange group")
            .name()
    });

    let connector = TlsConnector::from(Arc::new(client_config));
    let server_name = ServerName::try_from("localhost".to_owned()).expect("valid server name");
    let stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("connect to test-only TLS listener");
    let client = connector
        .connect(server_name, stream)
        .await
        .expect("complete client handshake");
    let client_group = client
        .get_ref()
        .1
        .negotiated_key_exchange_group()
        .expect("client negotiated a key exchange group")
        .name();
    assert_eq!(server.await.expect("join TLS server"), client_group);
    client_group
}

#[tokio::test]
async fn tls_prefers_hybrid_post_quantum_and_accepts_classical_clients() {
    assert_eq!(
        negotiated_group(None).await,
        NamedGroup::X25519MLKEM768,
        "the AWS-LC provider must negotiate the preferred hybrid group"
    );

    assert_eq!(
        negotiated_group(Some(vec![rustls::crypto::aws_lc_rs::kx_group::X25519])).await,
        NamedGroup::X25519,
        "clients limited to a classical group must still connect"
    );
}
