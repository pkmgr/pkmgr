use anyhow::Result;
use reqwest::{Client, ClientBuilder};

pub fn builder() -> Result<ClientBuilder> {
    Ok(Client::builder())
}
