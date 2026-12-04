use lisca::{http, protocol::AppId};

const DEFAULT_PORT: u16 = 19767;

#[tokio::main]
async fn main() {
    http::run_server(AppId::Lisca, DEFAULT_PORT, lisca_app::app()).await;
}
