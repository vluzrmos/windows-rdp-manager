use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::models::{DEFAULT_RDP_PORT, PingResult};

pub fn check_port(host: &str, port: u16, timeout_ms: u64) -> PingResult {
    let port = if port == 0 { DEFAULT_RDP_PORT } else { port };
    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);

    let addrs: Vec<SocketAddr> = match (host, port).to_socket_addrs() {
        Ok(iter) => iter.collect(),
        Err(err) => {
            return PingResult {
                host: host.to_string(),
                port,
                online: false,
                latency_ms: None,
                error: Some(err.to_string()),
            };
        }
    };

    if addrs.is_empty() {
        return PingResult {
            host: host.to_string(),
            port,
            online: false,
            latency_ms: None,
            error: Some("Host não resolvido".to_string()),
        };
    }

    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(_stream) => {
                let latency = start.elapsed().as_millis() as u64;
                return PingResult {
                    host: host.to_string(),
                    port,
                    online: true,
                    latency_ms: Some(latency),
                    error: None,
                };
            }
            Err(err) => {
                last_err = Some(err.to_string());
            }
        }
    }

    PingResult {
        host: host.to_string(),
        port,
        online: false,
        latency_ms: None,
        error: Some(last_err.unwrap_or_else(|| "Timeout na conexão".to_string())),
    }
}

/// Testa múltiplas portas em paralelo com limite de concorrência.
pub fn check_batch(targets: Vec<(String, u16)>, timeout_ms: u64) -> Vec<PingResult> {
    if targets.is_empty() {
        return Vec::new();
    }

    let workers = targets.len().min(16);
    let queue = std::sync::Arc::new(std::sync::Mutex::new(targets.into_iter()));
    let (tx, rx) = mpsc::channel();

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let q = std::sync::Arc::clone(&queue);
            let sender = tx.clone();
            scope.spawn(move || {
                loop {
                    let next = { q.lock().unwrap().next() };
                    let Some((host, port)) = next else {
                        break;
                    };
                    let res = check_port(&host, port, timeout_ms);
                    let _ = sender.send(res);
                }
            });
        }
    });
    drop(tx);
    rx.into_iter().collect()
}
