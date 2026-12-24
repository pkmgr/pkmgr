use anyhow::Result;
use reqwest::{Certificate, Client, ClientBuilder};
use webpki_root_certs::TLS_SERVER_ROOT_CERTS;

pub fn builder() -> Result<ClientBuilder> {
    let certificates = TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|certificate| Certificate::from_der(certificate.as_ref()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(Client::builder().tls_certs_only(certificates))
}
