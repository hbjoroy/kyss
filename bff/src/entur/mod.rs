pub mod geocoder;
pub mod journey;
pub mod service_journey;
pub mod vehicles;
pub mod board;
pub mod transit;
pub mod notices;

use reqwest::Client;

const ET_CLIENT_NAME: &str = "kyss-app";

#[derive(Clone)]
pub struct EnturClient {
    http: Client,
}

impl EnturClient {
    pub fn new() -> Self {
        Self {
            http: Client::new(),
        }
    }
}
