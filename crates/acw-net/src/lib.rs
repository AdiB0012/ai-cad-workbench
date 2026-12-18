//! The one place that opens sockets (docs/architecture.md, AD-08): every
//! outgoing request of the core goes through [`Net`], so local-only mode
//! and the connection log cover it (F-304, NF-17).
//!
//! In local-only mode a request goes to this computer only. The guard
//! checks the request's host before anything is sent, a name lookup keeps
//! only loopback addresses, and no proxy is used, so a name that points
//! elsewhere, or a proxy, cannot take the request off the computer.
//!
//! HTTPS uses rustls with the ring provider, and the system's trust store
//! checks certificates.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Request, Response, Url};

/// The HTTP methods a request takes.
pub use reqwest::Method;

/// One connection the core asked for: made, or refused by the guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    /// When it was asked for, as the app's clock gives it.
    pub at: String,
    /// What it was for, such as a provider's name.
    pub purpose: String,
    /// The host the request named, and its port.
    pub host: String,
    pub port: u16,
    /// Whether the guard let it go. A request let go can still fail.
    pub allowed: bool,
    /// Whether local-only mode was on.
    pub local_only: bool,
}

/// Why a request did not go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// Local-only mode is on, and the host is not this computer (F-304).
    LocalOnly { host: String },
    /// The request has no host, or a scheme other than http and https.
    BadUrl(String),
    /// The request went out and failed: no connection, TLS, time-out.
    Failed(String),
    /// The HTTP client could not be built.
    Client(String),
}

impl NetError {
    /// The code the window names the failure by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::LocalOnly { .. } => "local_only",
            Self::BadUrl(_) => "bad_url",
            Self::Failed(_) => "network",
            Self::Client(_) => "network_client",
        }
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalOnly { host } => {
                write!(f, "local-only mode is on, and {host} is not this computer")
            }
            Self::BadUrl(url) => write!(f, "{url} is not an http or https address with a host"),
            Self::Failed(detail) => write!(f, "the request failed: {detail}"),
            Self::Client(detail) => write!(f, "the network client could not start: {detail}"),
        }
    }
}

impl std::error::Error for NetError {}

/// What the log calls when it gains a connection: the app sends the
/// window the new log.
pub type OnLog = Box<dyn Fn() + Send + Sync>;

/// The egress guard and its log, shared by everything that goes online.
pub struct Net {
    local_only: AtomicBool,
    log: Mutex<Vec<Connection>>,
    clock: Box<dyn Fn() -> String + Send + Sync>,
    on_log: Mutex<Option<OnLog>>,
    /// For requests while local-only mode is off: proxies from the
    /// environment apply.
    open: Client,
    /// For requests while it is on: loopback addresses only, no proxy.
    local: Client,
}

impl fmt::Debug for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Net")
            .field("local_only", &self.local_only())
            .field("connections", &self.connections().len())
            .finish_non_exhaustive()
    }
}

static RING: Once = Once::new();

impl Net {
    /// The guard, with local-only mode as given. `clock` stamps each
    /// connection in the log.
    pub fn new(
        local_only: bool,
        clock: impl Fn() -> String + Send + Sync + 'static,
    ) -> Result<Self, NetError> {
        // reqwest takes the process's rustls provider: ring, never aws-lc-rs
        // (owner decision on ACW-45). rustls 0.23.48 marks ring's provider
        // deprecated because ring has no post-quantum key exchange; the
        // choice stays with the owner, so the warning is allowed here only.
        RING.call_once(|| {
            // Another part of the process may have chosen ring already.
            #[allow(deprecated)]
            let provider = rustls::crypto::ring::default_provider();
            let _ = provider.install_default();
        });
        let open = Client::builder()
            .build()
            .map_err(|e| NetError::Client(e.to_string()))?;
        let local = Client::builder()
            .no_proxy()
            .dns_resolver(Arc::new(LoopbackOnly))
            .build()
            .map_err(|e| NetError::Client(e.to_string()))?;
        Ok(Self {
            local_only: AtomicBool::new(local_only),
            log: Mutex::new(Vec::new()),
            clock: Box::new(clock),
            on_log: Mutex::new(None),
            open,
            local,
        })
    }

    /// Whether requests go to this computer only (F-304).
    pub fn local_only(&self) -> bool {
        self.local_only.load(Ordering::Acquire)
    }

    /// Turns local-only mode on or off for every request from now on.
    pub fn set_local_only(&self, on: bool) {
        self.local_only.store(on, Ordering::Release);
    }

    /// Every connection of this session, oldest first (NF-17).
    pub fn connections(&self) -> Vec<Connection> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Calls `on_log` whenever the log gains a connection.
    pub fn on_log(&self, on_log: OnLog) {
        *self.on_log.lock().unwrap_or_else(PoisonError::into_inner) = Some(on_log);
    }

    /// A request to `url`, for [`Net::send`].
    pub fn request(&self, method: reqwest::Method, url: &str) -> Result<Request, NetError> {
        let parsed = Url::parse(url).map_err(|_| NetError::BadUrl(url.to_string()))?;
        Ok(Request::new(method, parsed))
    }

    /// Sends `request`, for `purpose`, if the guard lets it go, and logs
    /// it either way.
    pub async fn send(&self, purpose: &str, request: Request) -> Result<Response, NetError> {
        let url = request.url();
        let (host, port) = match (url.scheme(), url.host(), url.port_or_known_default()) {
            ("http" | "https", Some(host), Some(port)) => (host.to_owned(), port),
            _ => return Err(NetError::BadUrl(url.to_string())),
        };
        let local_only = self.local_only();
        let allowed = !local_only || is_this_computer(&host);
        self.record(Connection {
            at: (self.clock)(),
            purpose: purpose.to_string(),
            host: host.to_string(),
            port,
            allowed,
            local_only,
        });
        if !allowed {
            return Err(NetError::LocalOnly {
                host: host.to_string(),
            });
        }
        let client = if local_only { &self.local } else { &self.open };
        client
            .execute(request)
            .await
            .map_err(|e| NetError::Failed(e.to_string()))
    }

    fn record(&self, connection: Connection) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(connection);
        if let Some(on_log) = &*self.on_log.lock().unwrap_or_else(PoisonError::into_inner) {
            on_log();
        }
    }
}

/// Whether `host` names this computer: a loopback address, or `localhost`,
/// whose lookup the local-only resolver holds to loopback.
fn is_this_computer(host: &url::Host<String>) -> bool {
    match host {
        url::Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    }
}

/// Looks a name up and keeps only its loopback addresses, so a name that
/// points elsewhere cannot leave the computer in local-only mode.
struct LoopbackOnly;

impl Resolve for LoopbackOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let loopback: Vec<SocketAddr> = found.filter(|a| is_loopback(a.ip())).collect();
            if loopback.is_empty() {
                return Err(NetError::LocalOnly { host }.into());
            }
            let addrs: Addrs = Box::new(loopback.into_iter());
            Ok(addrs)
        })
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// A server on this computer that answers every request with `ok`.
    async fn server() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = socket.read(&mut buf).await;
                    let _ = socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                        )
                        .await;
                });
            }
        });
        port
    }

    fn net(local_only: bool) -> Net {
        Net::new(local_only, || "2026-12-18T20:00:00Z".to_string()).unwrap()
    }

    async fn get(net: &Net, url: &str) -> Result<String, NetError> {
        let request = net.request(reqwest::Method::GET, url)?;
        let response = net.send("test", request).await?;
        response
            .text()
            .await
            .map_err(|e| NetError::Failed(e.to_string()))
    }

    #[tokio::test]
    async fn local_only_mode_lets_requests_reach_this_computer() {
        let port = server().await;
        let net = net(true);
        let here = format!("http://127.0.0.1:{port}/");
        assert_eq!(get(&net, &here).await, Ok("ok".into()));
        let named = format!("http://localhost:{port}/");
        assert_eq!(get(&net, &named).await, Ok("ok".into()));
        let log = net.connections();
        assert_eq!(log.len(), 2);
        assert_eq!(
            log[0],
            Connection {
                at: "2026-12-18T20:00:00Z".into(),
                purpose: "test".into(),
                host: "127.0.0.1".into(),
                port,
                allowed: true,
                local_only: true,
            }
        );
        assert_eq!(log[1].host, "localhost");
    }

    #[tokio::test]
    async fn local_only_mode_refuses_every_other_host_before_sending() {
        let net = net(true);
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        net.on_log(Box::new(move || {
            counted.fetch_add(1, Ordering::AcqRel);
        }));
        for url in [
            "https://api.example.com/v1/messages",
            "http://192.0.2.1:11434/v1/chat",
            "http://[2001:db8::1]/",
            "http://localhost.example.com/",
        ] {
            let refused = get(&net, url).await.unwrap_err();
            assert_eq!(refused.code(), "local_only", "{url}");
        }
        let log = net.connections();
        assert_eq!(log.len(), 4);
        assert!(log.iter().all(|c| !c.allowed && c.local_only));
        assert_eq!(log[0].host, "api.example.com");
        assert_eq!(log[0].port, 443);
        assert_eq!(log[1].port, 11434);
        assert_eq!(calls.load(Ordering::Acquire), 4);
        assert_eq!(
            NetError::LocalOnly {
                host: "api.example.com".into()
            }
            .to_string(),
            "local-only mode is on, and api.example.com is not this computer"
        );
    }

    #[tokio::test]
    async fn the_mode_switches_for_the_next_request_and_both_are_logged() {
        let port = server().await;
        let net = net(false);
        assert!(!net.local_only());
        let here = format!("http://127.0.0.1:{port}/");
        assert_eq!(get(&net, &here).await, Ok("ok".into()));
        net.set_local_only(true);
        assert!(get(&net, "http://192.0.2.1/").await.is_err());
        let log = net.connections();
        assert_eq!(
            log.iter()
                .map(|c| (c.allowed, c.local_only))
                .collect::<Vec<_>>(),
            [(true, false), (false, true)]
        );
        let bad = get(&net, "ftp://example.com/").await.unwrap_err();
        assert_eq!(bad.code(), "bad_url");
        assert_eq!(
            net.connections().len(),
            2,
            "a bad address is not a connection"
        );
    }

    #[tokio::test]
    async fn the_local_only_lookup_keeps_loopback_addresses_only() {
        let found: Vec<SocketAddr> = LoopbackOnly
            .resolve("localhost".parse().unwrap())
            .await
            .unwrap()
            .collect();
        assert!(!found.is_empty());
        assert!(found.iter().all(|a| a.ip().is_loopback()));
        assert!(is_loopback("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_loopback("::ffff:192.0.2.1".parse().unwrap()));
        assert!(!is_loopback("192.0.2.1".parse().unwrap()));
    }
}
