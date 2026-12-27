//! Signed requests. The `X-Signature` header proves that the sender knows
//! `common.api_key` without sending it:
//!
//! ```text
//! X-Signature: v1:TIMESTAMP:ID:SIGNATURE
//! ```
//!
//! `TIMESTAMP` is in seconds since the epoch and `ID` is random. `SIGNATURE` is
//! the hex HMAC-SHA256, with `api_key` as its key, of `v1`, the timestamp, the
//! ID, the method and the path, each followed by a line feed, and then the body.
//! The Homebridge plugin signs the same way. `tests/fixtures/signature.json`
//! holds an example that both are tested with.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub const HEADER: &str = "X-Signature";

/// How far apart, in seconds, the two machines' clocks may be.
const MAX_SKEW: u64 = 60;

/// Longest ID accepted. Ours have 32 characters.
const MAX_ID: usize = 64;

/// The header for a request sent at `now`.
pub fn sign(key: &str, now: u64, method: &str, path: &str, body: &[u8]) -> String {
    let mut id = [0; 16];
    getrandom::fill(&mut id).expect("the kernel has random numbers");
    header(key, now, &hex(&id), method, path, body)
}

fn header(key: &str, now: u64, id: &str, method: &str, path: &str, body: &[u8]) -> String {
    let signature = mac(key, &now.to_string(), id, method, path, body).finalize();
    format!("v1:{now}:{id}:{}", hex(&signature.into_bytes()))
}

fn mac(key: &str, now: &str, id: &str, method: &str, path: &str, body: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("any key length works");
    mac.update(format!("v1\n{now}\n{id}\n{method}\n{path}\n").as_bytes());
    mac.update(body);
    mac
}

/// Checks signatures, and remembers them so that each works once.
#[derive(Default)]
pub struct Verifier {
    /// The IDs of accepted requests, with their timestamps.
    seen: Mutex<HashMap<String, u64>>,
}

impl Verifier {
    /// Why the request is refused, if it is.
    pub fn check(
        &self,
        key: &str,
        header: &str,
        now: u64,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Result<(), String> {
        let mut parts = header.split(':');
        let (Some("v1"), Some(time), Some(id), Some(signature), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err("malformed signature".into());
        };
        let signature = unhex(signature).ok_or("malformed signature")?;
        if id.is_empty() || id.len() > MAX_ID {
            return Err("malformed signature".into());
        }
        mac(key, time, id, method, path, body)
            .verify_slice(&signature)
            .map_err(|_| "wrong signature: the api_keys differ")?;

        // From here on, the sender has the key.
        let time: u64 = time.parse().map_err(|_| "malformed signature")?;
        let skew = now.abs_diff(time);
        if skew > MAX_SKEW {
            return Err(format!("the clocks are {skew} s apart"));
        }
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|_, time| now.abs_diff(*time) <= MAX_SKEW);
        if seen.insert(id.to_owned(), time).is_some() {
            return Err("replayed request".into());
        }
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests;
