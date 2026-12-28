//! The long-running service: the HTTP server and the periodic work.

use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use std::{io, thread};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::signal::unix::{SignalKind, signal};

use crate::api::{self, App, System};
use crate::auth;
use crate::commands::Commands;
use crate::config::Config;
use crate::heartbeat;
use crate::host::{Names, Role};
use crate::listener::{Client, Connections};
use crate::tls;

const TIMEOUT_CHECK: Duration = Duration::from_secs(10);

/// Largest request body. A heartbeat is under 100 bytes.
const MAX_BODY: usize = 1024 * 1024;

pub fn run(config: &Path) -> Result<()> {
    let app = Arc::new(App::new(
        Config::load(config)?,
        System {
            commands: Commands::new(std::env::var_os("PATH").unwrap_or_default()),
            names: Box::new(Names::current),
            now: Box::new(unix_time),
        },
    )?);
    if app.config.weak_api_key() {
        tracing::warn!("common.api_key is easy to guess, set a long random one");
    }
    let tls = tls::Files::configured(&app.config)?.map(|files| {
        // Set by systemd, which has made the copies.
        match std::env::var_os("RUNTIME_DIRECTORY") {
            Some(directory) => tls::Files::copies(&PathBuf::from(directory)),
            None => files,
        }
    });
    if let Some(files) = &tls {
        files.load()?;
    }
    let port = app.config.port()?;
    let listener = listen(port).with_context(|| format!("cannot listen on port {port}"))?;
    tracing::info!(
        version = crate::VERSION,
        role = app.role.as_str(),
        port,
        tls = tls.is_some(),
        "started"
    );
    match app.role {
        Role::Waker => check_timeouts(app.clone()),
        Role::Sleeper => heartbeat::start(&app),
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("cannot start the async runtime")?
        .block_on(serve(listener, tls, app))
}

fn unix_time() -> f64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap_or_default().as_secs_f64()
}

/// Every address, IPv4 and IPv6, or IPv4 alone where IPv6 is disabled.
fn listen(port: u16) -> io::Result<TcpListener> {
    let listener = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).or_else(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            return Err(e);
        }
        TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
    })?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn check_timeouts(app: Arc<App>) {
    thread::spawn(move || {
        loop {
            thread::sleep(TIMEOUT_CHECK);
            app.check_timeouts();
        }
    });
}

async fn serve(listener: TcpListener, tls: Option<tls::Files>, app: Arc<App>) -> Result<()> {
    let mut terminate = signal(SignalKind::terminate()).context("cannot handle SIGTERM")?;
    let mut interrupt = signal(SignalKind::interrupt()).context("cannot handle SIGINT")?;
    let stop = async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        tracing::info!("shutting down");
    };
    let router = Router::new().fallback(handle).with_state(app);
    let router = router.into_make_service_with_connect_info::<Client>();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    axum::serve(Connections::new(listener, tls)?, router)
        .with_graceful_shutdown(stop)
        .await
        .context("HTTP server failed")
}

/// Hands the request to the API on a thread of its own, because it can take
/// seconds.
async fn handle(
    State(app): State<Arc<App>>,
    ConnectInfo(client): ConnectInfo<Client>,
    request: Request,
) -> Response {
    let (head, body) = request.into_parts();
    let Ok(body) = axum::body::to_bytes(body, MAX_BODY).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let answer = tokio::task::spawn_blocking(move || {
        let text = |name| head.headers.get(name).and_then(|v| v.to_str().ok());
        app.handle(&api::Request {
            method: head.method.as_str(),
            path: head.uri.path(),
            private: client.private,
            api_key: text("x-api-key"),
            signature: text(auth::HEADER),
            content_type: text("content-type"),
            body: &body,
        })
    });
    let Ok(reply) = answer.await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = Response::new(Body::from(reply.body));
    *response.status_mut() = StatusCode::from_u16(reply.status).unwrap_or_default();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(reply.content_type),
    );
    if let Some(allow) = reply.allow {
        headers.insert(header::ALLOW, HeaderValue::from_static(allow));
    }
    response
}
