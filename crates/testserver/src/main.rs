//! Local server used by tests and for trying the app: `volley-testserver [port]` (default 8099).
#[tokio::main]
async fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(8099);
    let ttl: u64 = std::env::args().nth(2).and_then(|p| p.parse().ok()).unwrap_or(3600);
    let srv = volley_testserver::spawn(([127, 0, 0, 1], port).into(), ttl).await;
    println!("Volley test server on http://{} (token ttl {ttl}s)", srv.addr);
    println!("Routes: POST /login (user/pass), POST /refresh, GET /protected, POST /upload, GET /slow?ms=, GET /status/:code, GET /stats, POST /reset, POST /expire");
    std::future::pending::<()>().await;
}
