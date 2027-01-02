//! How many connections are opened to one host at a time.
//!
//! A page asks for dozens of resources of the same host at once. Opening a
//! connection for each would pay as many TCP and TLS handshakes, and a
//! server whose queue is full drops what overflows: the system only tries
//! again one second later. So, as in other browsers, a host gets at most
//! [`PER_HOST`] HTTP/1.1 connections at a time, and while nobody knows
//! whether it speaks HTTP/2, a single one: if it does, that connection
//! carries every request.
//!
//! Waiting is bounded by [`PATIENCE`]: answers that never end (a server
//! that holds its requests) delay the next requests to the same host, they
//! do not block them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use crate::Http1Key;

/// HTTP/1.1 connections to one host at a time.
const PER_HOST: usize = 6;
/// How long a request waits for its turn before it goes without.
const PATIENCE: Duration = Duration::from_secs(5);
/// Hosts kept in mind; the idle ones are forgotten beyond.
const MAX_HOSTS: usize = 256;

/// Right to use one HTTP/1.1 connection, given back when dropped. Empty for
/// a request that waited too long.
pub(crate) type Slot = Option<OwnedSemaphorePermit>;

/// What is known of one host.
pub(crate) struct Gate {
    slots: Arc<Semaphore>,
    /// Held during the first handshake.
    opening: Arc<tokio::sync::Mutex<()>>,
    /// The host answered without HTTP/2: no need to open one by one.
    http1: AtomicBool,
}

impl Gate {
    /// Waits until the protocol of the host is known, or until this request
    /// is the one that finds out: it then holds the guard until the end of
    /// its handshake.
    pub(crate) async fn first(&self) -> Option<OwnedMutexGuard<()>> {
        if self.http1.load(Ordering::Relaxed) {
            return None;
        }
        let guard = tokio::time::timeout(PATIENCE, Arc::clone(&self.opening).lock_owned())
            .await
            .ok()?;
        (!self.http1.load(Ordering::Relaxed)).then_some(guard)
    }

    /// Notes whether the host speaks HTTP/2.
    pub(crate) fn speaks(&self, http2: bool) {
        self.http1.store(!http2, Ordering::Relaxed);
    }

    /// Waits for the right to use an HTTP/1.1 connection.
    pub(crate) async fn slot(&self) -> Slot {
        tokio::time::timeout(PATIENCE, Arc::clone(&self.slots).acquire_owned())
            .await
            .ok()?
            .ok()
    }
}

/// The gates of the hosts in use.
#[derive(Default)]
pub(crate) struct Gates(Mutex<HashMap<Http1Key, Arc<Gate>>>);

impl Gates {
    pub(crate) fn of(&self, key: &Http1Key) -> Arc<Gate> {
        let fresh = || {
            Arc::new(Gate {
                slots: Arc::new(Semaphore::new(PER_HOST)),
                opening: Arc::default(),
                http1: AtomicBool::new(false),
            })
        };
        let Ok(mut hosts) = self.0.lock() else {
            return fresh();
        };
        if let Some(gate) = hosts.get(key) {
            return Arc::clone(gate);
        }
        if hosts.len() >= MAX_HOSTS {
            hosts.retain(|_, gate| {
                Arc::strong_count(gate) > 1 || gate.slots.available_permits() < PER_HOST
            });
        }
        let gate = fresh();
        hosts.insert(key.clone(), Arc::clone(&gate));
        gate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Sixteen requests to an unknown host: how many handshakes ran at the
    /// same time, at most, and how many ran in all.
    fn handshakes(http2: bool) -> (usize, usize) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        let gate = Gates::default().of(&("host.test".to_owned(), 443, true));
        // Running now, most at once, in all.
        let counts = Arc::new([const { AtomicUsize::new(0) }; 3]);
        let shared = Arc::new(AtomicBool::new(false));
        runtime.block_on(async {
            let requests: Vec<_> = (0..16)
                .map(|_| {
                    let (gate, counts) = (Arc::clone(&gate), Arc::clone(&counts));
                    let shared = Arc::clone(&shared);
                    tokio::spawn(async move {
                        let first = gate.first().await;
                        if shared.load(Ordering::SeqCst) {
                            return;
                        }
                        let _slot = gate.slot().await;
                        let running = counts[0].fetch_add(1, Ordering::SeqCst) + 1;
                        counts[1].fetch_max(running, Ordering::SeqCst);
                        counts[2].fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        gate.speaks(http2);
                        shared.store(http2, Ordering::SeqCst);
                        drop(first);
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        counts[0].fetch_sub(1, Ordering::SeqCst);
                    })
                })
                .collect();
            for request in requests {
                request.await.expect("request");
            }
        });
        (
            counts[1].load(Ordering::SeqCst),
            counts[2].load(Ordering::SeqCst),
        )
    }

    #[test]
    fn one_handshake_finds_out_the_protocol() {
        assert_eq!(handshakes(true), (1, 1));
        let (at_once, all) = handshakes(false);
        assert!((2..=PER_HOST).contains(&at_once), "{at_once} at once");
        assert_eq!(all, 16);
    }

    #[test]
    fn hosts_in_use_are_kept_when_there_are_too_many() {
        let gates = Gates::default();
        let key = |index: usize| (format!("h{index}.test"), 443, true);
        let used = gates.of(&key(0));
        for index in 1..MAX_HOSTS + 10 {
            gates.of(&key(index));
        }
        assert!(Arc::ptr_eq(&used, &gates.of(&key(0))));
        assert!(gates.0.lock().expect("hosts").len() <= MAX_HOSTS);
    }
}
