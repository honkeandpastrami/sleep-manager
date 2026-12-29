//! Accepts connections. With TLS, plain HTTP still works from this machine, on
//! the same port.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use axum::extract::connect_info::Connected;
use axum::serve::{IncomingStream, Listener};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use crate::helper::Helper;

/// Longest wait for a client to start talking and finish the TLS handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// The first byte of a TLS connection. No HTTP request starts with it.
const TLS_HANDSHAKE: u8 = 0x16;

/// Who sent a request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Client {
    pub address: SocketAddr,
    /// Whether nobody else on the network can read the request.
    pub private: bool,
}

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct Connections {
    ready: mpsc::Receiver<(Box<dyn Stream>, Client)>,
    address: SocketAddr,
}

impl Connections {
    /// Starts accepting. Each connection gets a task of its own until it's
    /// ready, so a slow client doesn't hold up the others.
    /// With TLS, the certificate comes from the helper.
    pub fn new(listener: TcpListener, tls: Option<Helper>) -> io::Result<Self> {
        let address = listener.local_addr()?;
        let (sender, ready) = mpsc::channel(16);
        let tls = Arc::new(tls);
        tokio::spawn(async move {
            let mut listener = listener;
            while !sender.is_closed() {
                let (stream, address) = Listener::accept(&mut listener).await;
                let (sender, tls) = (sender.clone(), tls.clone());
                tokio::spawn(async move {
                    match prepare(stream, address, tls.as_ref().as_ref()).await {
                        // Fails only when the service is stopping.
                        Ok(connection) => drop(sender.send(connection).await),
                        Err(e) => tracing::warn!("refused a connection from {address}: {e:#}"),
                    }
                });
            }
        });
        Ok(Self { ready, address })
    }
}

async fn prepare(
    stream: TcpStream,
    address: SocketAddr,
    tls: Option<&Helper>,
) -> Result<(Box<dyn Stream>, Client)> {
    // IPv4 clients have addresses like ::ffff:127.0.0.1 here.
    let local = address.ip().to_canonical().is_loopback();
    let client = |private| Client { address, private };
    let Some(helper) = tls.cloned() else {
        return Ok((Box::new(stream), client(local)));
    };
    let handshake = async {
        let mut first = [0];
        if stream.peek(&mut first).await? == 0 {
            bail!("closed without a request");
        }
        if first[0] != TLS_HANDSHAKE {
            if local {
                return Ok((Box::new(stream) as Box<dyn Stream>, client(true)));
            }
            bail!("plain HTTP, but common.tls_cert is set: use https://");
        }
        // Read each time, so a renewed certificate is used right away.
        let load = move || helper.certs()?.server_config();
        let config = tokio::task::spawn_blocking(load).await??;
        let stream = TlsAcceptor::from(config).accept(stream).await?;
        Ok((Box::new(stream) as Box<dyn Stream>, client(true)))
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake).await?
}

impl Listener for Connections {
    type Io = Box<dyn Stream>;
    type Addr = Client;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(connection) => connection,
            // The accepting task never ends while this exists.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(Client {
            address: self.address,
            private: true,
        })
    }
}

impl Connected<IncomingStream<'_, Connections>> for Client {
    fn connect_info(stream: IncomingStream<'_, Connections>) -> Self {
        *stream.remote_addr()
    }
}

#[cfg(test)]
mod tests;
