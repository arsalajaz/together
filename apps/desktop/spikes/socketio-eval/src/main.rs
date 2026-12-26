//! Runs `rust_socketio` through what the desktop client needs from a Socket.IO client, against
//! a real Vibe server:
//!
//!     cargo run -- <server url> <web url (proxied)> <allowed origin>

use futures_util::FutureExt;
use rust_socketio::{Payload, TransportType, asynchronous::ClientBuilder};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;

type Log = Arc<Mutex<Vec<String>>>;

fn builder(url: &str, origin: &str, version: Value, log: &Log) -> ClientBuilder {
    let events = log.clone();
    ClientBuilder::new(url)
        .transport_type(TransportType::Websocket)
        .opening_header("Origin", origin)
        .auth(json!({ "protocolVersion": version }))
        .reconnect_delay(200, 500)
        .on_any(move |event, _payload, _client| {
            let events = events.clone();
            async move { events.lock().unwrap().push(event.to_string()) }.boxed()
        })
        .on("error", {
            let events = log.clone();
            move |payload, _| {
                let events = events.clone();
                async move { events.lock().unwrap().push(format!("error:{payload:?}")) }.boxed()
            }
        })
}

async fn ack(client: &rust_socketio::asynchronous::Client, event: &str, data: Value) -> Option<Value> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = Arc::new(Mutex::new(Some(tx)));
    client
        .emit_with_ack(event, data, Duration::from_secs(2), move |payload: Payload, _| {
            if let (Some(tx), Payload::Text(values)) = (tx.lock().unwrap().take(), payload) {
                let _ = tx.send(values.into_iter().next().unwrap_or_default());
            }
            async {}.boxed()
        })
        .await
        .ok()?;
    tokio::time::timeout(Duration::from_secs(4), rx).await.ok()?.ok()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (server, web, origin) = (&args[1], &args[2], &args[3]);

    for (name, base) in [("direct", server), ("through Next.js", web)] {
        let log = Log::default();
        let url = format!("{base}/socket.io");
        match builder(&url, origin, json!(1), &log).connect().await {
            Ok(client) => {
                sleep(Duration::from_millis(400)).await;
                let ok = ack(&client, "room:create", json!({ "displayName": "Eval", "client": "web" }))
                    .await
                    .is_some_and(|v| v.to_string().contains("\"ok\":true"));
                println!("[{name}] connects without a trailing slash: yes; acknowledgement: {ok}");
                let _ = client.disconnect().await;
            }
            Err(error) => println!("[{name}] does not connect: {error}"),
        }
    }

    let url = format!("{server}/socket.io");
    let log = Log::default();
    let wrong_origin = builder(&url, "https://evil.example", json!(1), &log).connect().await;
    println!("[wrong origin] connect() is an error: {}", wrong_origin.is_err());

    let log = Log::default();
    let started = Instant::now();
    let mismatch = builder(&url, origin, json!(999), &log).connect().await;
    sleep(Duration::from_secs(2)).await;
    println!(
        "[wrong protocol] connect() is an error: {}; events after {:?}: {:?}",
        mismatch.is_err(),
        started.elapsed(),
        log.lock().unwrap()
    );

    // An event the server does not know is never acknowledged: is the caller told?
    let log = Log::default();
    if let Ok(client) = builder(&url, origin, json!(1), &log).connect().await {
        sleep(Duration::from_millis(400)).await;
        let called = Arc::new(Mutex::new(false));
        let flag = called.clone();
        let _ = client
            .emit_with_ack("no:such:event", json!({}), Duration::from_millis(500), move |_, _| {
                *flag.lock().unwrap() = true;
                async {}.boxed()
            })
            .await;
        sleep(Duration::from_secs(2)).await;
        println!("[lost acknowledgement] callback told about the timeout: {}", called.lock().unwrap());
        println!("[lost acknowledgement] events: {:?}", log.lock().unwrap());
    }
}
