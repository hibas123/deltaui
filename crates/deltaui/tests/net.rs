//! `net` (HTTP on the UI executor), `background` (tokio runtime) and `ui_channel` from threads.
#![cfg(all(feature = "net", feature = "background", not(target_arch = "wasm32")))]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use deltaui::net::{self, Part, Request};
use deltaui::prelude::*;
use deltaui::testing::Harness;

/// Serves every connection: a 200 whose body arrives as `parts` (a pause between them).
fn server(parts: &'static [&'static str]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n",
                );
                for p in parts {
                    let _ = write!(stream, "{:x}\r\n{p}\r\n", p.len());
                    let _ = stream.flush();
                    std::thread::sleep(Duration::from_millis(30));
                }
                let _ = stream.write_all(b"0\r\n\r\n");
            });
        }
    });
    format!("http://127.0.0.1:{port}/")
}

fn wait_for(h: &mut Harness, done: impl Fn() -> bool) {
    for _ in 0..200 {
        h.pump();
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

#[test]
fn send_returns_the_whole_body() {
    let url = server(&["hello ", "world"]);
    let result = signal(String::new());
    let mut h = Harness::with_size(100, 100, || {
        spawn_local(async move {
            let r = net::send(Request::get(url)).await.unwrap();
            assert!(r.ok);
            result.set(r.text().unwrap().to_owned());
        });
        text("x")
    });
    wait_for(&mut h, || !result.get_untracked().is_empty());
    assert_eq!(result.get_untracked(), "hello world");
}

#[test]
fn a_refused_connection_is_an_error_not_a_panic() {
    let failed = signal(false);
    let mut h = Harness::with_size(100, 100, || {
        spawn_local(async move {
            failed.set(
                net::send(Request::get("http://127.0.0.1:1/"))
                    .await
                    .is_err(),
            );
        });
        text("x")
    });
    wait_for(&mut h, || failed.get_untracked());
}

#[test]
fn stream_delivers_the_chunks_in_order() {
    let url = server(&["a", "b", "c"]);
    let body = signal(String::new());
    let done = signal(false);
    let mut h = Harness::with_size(100, 100, || {
        spawn_local(async move {
            let mut stream = net::stream(Request::get(url));
            while let Some(part) = stream.next().await {
                match part.unwrap() {
                    Part::Response(head) => assert_eq!(head.status, 200),
                    Part::Chunk(bytes) => {
                        body.update(|b| b.push_str(&String::from_utf8_lossy(&bytes)))
                    }
                }
            }
            done.set(true);
        });
        text("x")
    });
    wait_for(&mut h, || done.get_untracked());
    assert_eq!(body.get_untracked(), "abc");
}

#[test]
fn background_run_gives_a_task_a_reactor() {
    let out = signal(0u32);
    let mut h = Harness::with_size(100, 100, || {
        spawn_local(async move {
            // `tokio::time::sleep` panics without a reactor on the UI executor.
            let v = deltaui::background::run(async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                42u32
            })
            .await;
            out.set(v);
        });
        text("x")
    });
    wait_for(&mut h, || out.get_untracked() == 42);
}

#[test]
fn background_stream_ends_with_its_work() {
    let seen = signal(Vec::<u32>::new());
    let ended = signal(false);
    let mut h = Harness::with_size(100, 100, || {
        let mut rx = deltaui::background::stream(|tx| async move {
            for i in 0..3 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                let _ = tx.send(i);
            }
        });
        spawn_local(async move {
            while let Some(v) = rx.recv().await {
                seen.update(|s| s.push(v));
            }
            ended.set(true);
        });
        text("x")
    });
    wait_for(&mut h, || ended.get_untracked());
    assert_eq!(seen.get_untracked(), vec![0, 1, 2]);
}

#[test]
fn ui_channel_wakes_the_ui_from_a_thread() {
    let got = signal(String::new());
    let mut h = Harness::with_size(100, 100, || {
        let (tx, mut rx) = ui_channel::<String>();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            tx.send("from a thread".into()).unwrap();
        });
        spawn_local(async move {
            if let Some(m) = rx.recv().await {
                got.set(m);
            }
        });
        text("x")
    });
    wait_for(&mut h, || !got.get_untracked().is_empty());
}
