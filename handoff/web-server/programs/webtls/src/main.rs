use actix_web::{App, HttpResponse, HttpServer, web};
use serde::Serialize;
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[derive(Serialize)]
struct User { id: i64, name: &'static str, email: &'static str, tags: [&'static str; 2] }
async fn json() -> HttpResponse { HttpResponse::Ok().json(User { id: 1, name: "Ada", email: "ada@example.org", tags: ["a", "b"] }) }
async fn big() -> HttpResponse { HttpResponse::Ok().body(web::Bytes::from_static(&[65u8; 100000])) }
fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::var("PORT").unwrap().parse().unwrap();
    let f = std::fs::read_to_string("/tmp/webtls/keys").unwrap();
    let k: Vec<_> = f.lines().map(hex).collect();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let c = rustls::ServerConfig::builder().with_no_client_auth()
        .with_single_cert(vec![k[0].clone().into(), k[1].clone().into()], rustls::pki_types::PrivateKeyDer::Pkcs8(k[2].clone().into())).unwrap();
    HttpServer::new(|| App::new().route("/json", web::get().to(json)).route("/big", web::get().to(big)))
        .workers(std::thread::available_parallelism().unwrap().get()).bind_rustls_0_23(("127.0.0.1", port), c)?.run().await
}
