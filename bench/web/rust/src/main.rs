// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in Rust: Actix Web on tokio, and
// tokio-postgres, which sends the statements that wait together, those of
// different requests too.

use std::cell::Cell;
use std::error::Error;

use actix_web::{App, HttpResponse, HttpServer, error, get, web};
use futures_util::future::try_join_all;
use rand::{Rng, SeedableRng, rngs::SmallRng};
use serde::{Deserialize, Serialize};
use tokio_postgres::{Client, NoTls, Statement};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const ROWS: i32 = 10000;
const CONNECTIONS: usize = 8;
const READ: &str = "select id, random_number from world where id = $1";
const WRITE: &str = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id";

#[derive(Serialize)]
struct Message {
    message: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct World {
    id: i32,
    random_number: i32,
}

#[derive(Deserialize)]
struct Wanted {
    n: Option<String>,
}

impl Wanted {
    fn count(&self) -> usize {
        self.n.as_ref().and_then(|n| n.parse().ok()).unwrap_or(1).clamp(1, 500)
    }
}

struct Connection {
    client: Client,
    read: Statement,
    write: Statement,
}

impl Connection {
    async fn open() -> Result<Connection, Box<dyn Error>> {
        let port = std::env::var("DB_PORT")?;
        let (client, connection) = tokio_postgres::connect(&format!("host=127.0.0.1 port={port} user=bench dbname=bench"), NoTls).await?;
        actix_web::rt::spawn(async move { connection.await.expect("the database ended the connection") });
        let (read, write) = (client.prepare(READ).await?, client.prepare(WRITE).await?);
        Ok(Connection { client, read, write })
    }

    async fn find(&self, id: i32) -> Result<World, tokio_postgres::Error> {
        let row = self.client.query_one(&self.read, &[&id]).await?;
        Ok(World { id: row.get(0), random_number: row.get(1) })
    }

    // Every statement is sent before the first answer is awaited.
    async fn find_all(&self, ids: Vec<i32>) -> Result<Vec<World>, tokio_postgres::Error> {
        try_join_all(ids.into_iter().map(|id| self.find(id))).await
    }

    // Reads the rows, gives each a new number, and writes them in one
    // statement.
    async fn change(&self, ids: Vec<i32>, numbers: Vec<i32>) -> Result<Vec<World>, tokio_postgres::Error> {
        let mut found = self.find_all(ids.clone()).await?;
        for (w, n) in found.iter_mut().zip(&numbers) {
            w.random_number = *n;
        }
        self.client.execute(&self.write, &[&ids, &numbers]).await?;
        Ok(found)
    }
}

struct Pool {
    connections: Vec<Connection>,
    next: Cell<usize>,
}

impl Pool {
    fn get(&self) -> &Connection {
        let i = self.next.get();
        self.next.set((i + 1) % self.connections.len());
        &self.connections[i]
    }
}

thread_local! {
    static RANDOM: std::cell::RefCell<SmallRng> = std::cell::RefCell::new(SmallRng::from_os_rng());
}

fn random_id() -> i32 {
    RANDOM.with_borrow_mut(|r| r.random_range(1..=ROWS))
}

fn answer<T: Serialize>(result: Result<T, tokio_postgres::Error>) -> actix_web::Result<HttpResponse> {
    result.map(|x| HttpResponse::Ok().json(x)).map_err(error::ErrorInternalServerError)
}

#[get("/json")]
async fn json() -> HttpResponse {
    HttpResponse::Ok().json(Message { message: "Hello, World!" })
}

#[get("/db")]
async fn db(pool: web::Data<Pool>) -> actix_web::Result<HttpResponse> {
    answer(pool.get().find(random_id()).await)
}

#[get("/queries")]
async fn queries(pool: web::Data<Pool>, wanted: web::Query<Wanted>) -> actix_web::Result<HttpResponse> {
    let ids = (0..wanted.count()).map(|_| random_id()).collect();
    answer(pool.get().find_all(ids).await)
}

#[get("/updates")]
async fn updates(pool: web::Data<Pool>, wanted: web::Query<Wanted>) -> actix_web::Result<HttpResponse> {
    let n = wanted.count();
    let mut ids = Vec::with_capacity(n);
    while ids.len() < n {
        let id = random_id();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    let numbers = (0..n).map(|_| random_id()).collect();
    answer(pool.get().change(ids, numbers).await)
}

async fn open_pool() -> Result<Pool, String> {
    let mut connections = Vec::new();
    for _ in 0..CONNECTIONS {
        connections.push(Connection::open().await.map_err(|e| e.to_string())?);
    }
    Ok(Pool { connections, next: Cell::new(0) })
}

#[actix_web::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port = std::env::var("PORT")?.parse()?;
    let server = HttpServer::new(|| App::new().data_factory(open_pool).service(json).service(db).service(queries).service(updates));
    Ok(server.workers(std::thread::available_parallelism()?.get()).bind(("127.0.0.1", port))?.run().await?)
}
