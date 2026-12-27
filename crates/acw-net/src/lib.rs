//! The one place that opens sockets (docs/architecture.md, AD-08): every
//! outgoing request of the core goes through [`Net`], so local-only mode
//! and the connection log cover it (F-304, NF-17).
//!
//! In local-only mode a request goes to this computer only. The guard
//! checks the request's host before anything is sent, a name lookup keeps
//! only loopback addresses, and no proxy is used, so a name that points
//! elsewhere, or a proxy, cannot take the request off the computer. No
//! client follows a redirect: a caller that wants the next hop sends it
//! through the guard again, so each hop is checked and logged. Turning the
//! mode on cuts every request still under way to another computer, its
//! reply included.
//!
//! An outside program that connects on its own, such as the user's Claude
//! Code (AD-22), asks [`Net::outside`] before it starts: local-only mode
//! refuses it, [`Outside::started`] logs the connection once the program
//! runs, and [`Outside::cut`] tells the caller to stop the program when the
//! mode turns on.
//!
//! HTTPS uses rustls with the aws-lc-rs provider (AD-20), and the system's
//! trust store checks certificates.
//!
//! API keys live in the OS keychain, reached through [`Keychain`] (F-306).
//!
//! [`line`] is the one connection that goes past the guard: it only reaches
//! this computer, from the app's `--mcp` start to the app's own window.

use std::collections::VecDeque;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Request, Response, StatusCode, Url, redirect};
use rustls::NamedGroup;
use tokio::sync::watch;

pub mod keychain;
pub mod line;

pub use keychain::{Keychain, Secret, Session};

/// How many connections the log keeps. Older ones are dropped and counted,
/// so a long session cannot grow the log, or each update of it, without
/// end.
pub const LOG_LIMIT: usize = 1000;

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
    /// Whether it is under way: from the moment the guard lets the request
    /// go until its reply is read or given up, and for an outside program
    /// until it stops. An idle socket the HTTP client keeps for the next
    /// request carries nothing and does not count.
    pub open: bool,
}

/// Why a request did not go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// Local-only mode is on, and the host is not this computer (F-304).
    LocalOnly { host: String },
    /// The request has no host, or a scheme other than http and https.
    BadUrl(String),
    /// A request could not be built, such as a header value with a line
    /// break. It never carries the value.
    BadRequest(String),
    /// The request went out and failed: no connection, TLS, time-out.
    Failed(String),
    /// The HTTP client could not be built.
    Client(String),
    /// The system has no keychain the app can use, or it does not answer,
    /// such as a Linux session without a Secret Service (F-306).
    KeychainUnavailable(String),
    /// The keychain is locked, or the user refused the app access.
    KeychainLocked(String),
    /// A provider's name or an API key has the wrong shape.
    KeyInvalid(String),
    /// The keychain answered with an error.
    KeychainFailed(String),
}

impl NetError {
    /// The code the window names the failure by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::LocalOnly { .. } => "local_only",
            Self::BadUrl(_) => "bad_url",
            Self::BadRequest(_) => "bad_request",
            Self::Failed(_) => "network",
            Self::Client(_) => "network_client",
            Self::KeychainUnavailable(_) => "keychain_unavailable",
            Self::KeychainLocked(_) => "keychain_locked",
            Self::KeyInvalid(_) => "key_invalid",
            Self::KeychainFailed(_) => "keychain_failed",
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
            Self::BadRequest(detail) => write!(f, "the request could not be built: {detail}"),
            Self::Failed(detail) => write!(f, "the request failed: {detail}"),
            Self::Client(detail) => write!(f, "the network client could not start: {detail}"),
            Self::KeychainUnavailable(detail) => write!(f, "no keychain: {detail}"),
            Self::KeychainLocked(detail) => write!(f, "the keychain is locked: {detail}"),
            Self::KeyInvalid(detail) => write!(f, "{detail}"),
            Self::KeychainFailed(detail) => write!(f, "the keychain failed: {detail}"),
        }
    }
}

impl std::error::Error for NetError {}

/// A header of a request made with [`Net::post`].
#[derive(Clone, Copy)]
pub enum Header<'a> {
    Plain(&'static str, &'a str),
    /// A secret, such as an API key. Its value is marked sensitive, so it
    /// never shows in debug output (NF-13).
    Secret(&'static str, &'a str),
}

impl fmt::Debug for Header<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain(name, value) => write!(f, "{name}: {value}"),
            Self::Secret(name, _) => write!(f, "{name}: [redacted]"),
        }
    }
}

/// Where an address sends a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The host, as the address names it.
    pub host: String,
    /// Whether the request goes over HTTPS.
    pub secure: bool,
    /// Whether the host is this computer, as local-only mode counts it.
    pub this_computer: bool,
}

/// Checks that `url` is an http or https address with a host and without
/// a user name or password, and says where it sends a request. A
/// credential belongs in the keychain, never in an address, which the
/// connection log and the settings file show (F-306).
pub fn endpoint(url: &str) -> Result<Endpoint, NetError> {
    let bad = || NetError::BadUrl(url.to_string());
    let parsed = Url::parse(url).map_err(|_| bad())?;
    let secure = match parsed.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err(bad()),
    };
    let host = parsed.host().ok_or_else(bad)?.to_owned();
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(NetError::BadRequest(
            "an address holds no user name or password; keys go into the keychain".into(),
        ));
    }
    Ok(Endpoint {
        this_computer: is_this_computer(&host),
        host: host.to_string(),
        secure,
    })
}

/// What the log calls when it gains a connection or one ends: the app
/// sends the window the new log.
pub type OnLog = Box<dyn Fn() + Send + Sync>;

/// The egress guard and its log, shared by everything that goes online.
pub struct Net {
    /// Local-only mode; a request under way watches it, so turning the
    /// mode on cuts it.
    mode: watch::Sender<bool>,
    log: Arc<SharedLog>,
    clock: Box<dyn Fn() -> String + Send + Sync>,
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
            .field("connections", &self.log().connections.len())
            .finish_non_exhaustive()
    }
}

/// The connection log: the newest [`LOG_LIMIT`] connections, and how many
/// older ones were dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    pub connections: VecDeque<Connection>,
    pub dropped: u64,
}

/// The log, shared with the connections under way: each says when it ends.
#[derive(Default)]
struct SharedLog {
    log: Mutex<Log>,
    on_log: Mutex<Option<OnLog>>,
}

impl SharedLog {
    fn read(&self) -> Log {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `connection`, and marks `before`, the one it takes over from, as
    /// ended. Answers what marks the new one as ended, if it is open.
    fn record(self: &Arc<Self>, connection: Connection, before: Option<Open>) -> Option<Open> {
        let opened = connection.open;
        let number = {
            let mut log = self.lock();
            // Only read here: when it goes, it asks for the log itself.
            if let Some(before) = &before {
                log.end(before.number);
            }
            if log.connections.len() == LOG_LIMIT {
                log.connections.pop_front();
                log.dropped += 1;
            }
            log.connections.push_back(connection);
            log.dropped + log.connections.len() as u64 - 1
        };
        self.changed();
        opened.then(|| Open {
            log: Arc::clone(self),
            number,
        })
    }

    fn changed(&self) {
        if let Some(on_log) = &*self.on_log.lock().unwrap_or_else(PoisonError::into_inner) {
            on_log();
        }
    }
}

impl Log {
    /// Marks the connection logged as the `number`th of the session as
    /// ended, unless the log dropped it. Answers whether it was open.
    fn end(&mut self, number: u64) -> bool {
        number
            .checked_sub(self.dropped)
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| self.connections.get_mut(at))
            .is_some_and(|connection| std::mem::take(&mut connection.open))
    }
}

/// A connection under way. The log shows it as ended once this is gone.
struct Open {
    log: Arc<SharedLog>,
    number: u64,
}

impl Drop for Open {
    fn drop(&mut self) {
        let ended = self.log.lock().end(self.number);
        if ended {
            self.log.changed();
        }
    }
}

impl fmt::Debug for Open {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Open")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

static PROVIDER: Once = Once::new();

impl Net {
    /// The guard, with local-only mode as given. `clock` stamps each
    /// connection in the log.
    pub fn new(
        local_only: bool,
        clock: impl Fn() -> String + Send + Sync + 'static,
    ) -> Result<Self, NetError> {
        Self::build(local_only, clock, Client::builder())
    }

    /// The guard with local-only mode off, whose client finds `host` at
    /// `addr` and uses no proxy: for tests that need another computer's
    /// name to reach a server on this one. The port comes from the URL.
    #[cfg(feature = "testing")]
    pub fn resolving(
        host: &str,
        addr: std::net::SocketAddr,
        clock: impl Fn() -> String + Send + Sync + 'static,
    ) -> Result<Self, NetError> {
        Self::build(
            false,
            clock,
            Client::builder().no_proxy().resolve(host, addr),
        )
    }

    fn build(
        local_only: bool,
        clock: impl Fn() -> String + Send + Sync + 'static,
        open: reqwest::ClientBuilder,
    ) -> Result<Self, NetError> {
        // reqwest takes the process's rustls provider: aws-lc-rs, which
        // offers the post-quantum key exchange (AD-20, owner decision on
        // ACW-45).
        PROVIDER.call_once(|| {
            // Another part of the process may have installed one already;
            // the check below refuses it unless it can do the same.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        });
        if !post_quantum_provider() {
            return Err(NetError::Client(
                "the process's TLS provider offers no post-quantum key exchange (AD-20)".into(),
            ));
        }
        let open = open
            .redirect(redirect::Policy::none())
            .build()
            .map_err(|e| NetError::Client(e.to_string()))?;
        let local = Client::builder()
            .redirect(redirect::Policy::none())
            .no_proxy()
            .dns_resolver(Arc::new(LoopbackOnly))
            .build()
            .map_err(|e| NetError::Client(e.to_string()))?;
        Ok(Self {
            mode: watch::Sender::new(local_only),
            log: Arc::default(),
            clock: Box::new(clock),
            open,
            local,
        })
    }

    /// Whether requests go to this computer only (F-304).
    pub fn local_only(&self) -> bool {
        *self.mode.borrow()
    }

    /// Turns local-only mode on or off for every request from now on.
    /// Turning it on also cuts every request to another computer that is
    /// still under way, and its reply (F-304).
    pub fn set_local_only(&self, on: bool) {
        self.mode.send_replace(on);
    }

    /// The connections of this session, oldest first, and how many older
    /// ones the log dropped (NF-17).
    pub fn log(&self) -> Log {
        self.log.read()
    }

    /// Calls `on_log` whenever the log gains a connection, or one ends.
    pub fn on_log(&self, on_log: OnLog) {
        *self
            .log
            .on_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(on_log);
    }

    /// A request to `url`, for [`Net::send`].
    pub fn request(&self, method: reqwest::Method, url: &str) -> Result<Request, NetError> {
        let parsed = Url::parse(url).map_err(|_| NetError::BadUrl(url.to_string()))?;
        Ok(Request::new(method, parsed))
    }

    /// A POST of the JSON `body` to `url` with `headers`, for
    /// [`Net::send`]. A secret header's value is marked sensitive (NF-13).
    pub fn post_json(
        &self,
        url: &str,
        headers: &[Header<'_>],
        body: Vec<u8>,
    ) -> Result<Request, NetError> {
        let mut request = self.request(reqwest::Method::POST, url)?;
        request
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        insert_headers(request.headers_mut(), headers)?;
        *request.body_mut() = Some(body.into());
        Ok(request)
    }

    /// A GET of `url` with `headers`, for [`Net::send`]. A secret header's
    /// value is marked sensitive (NF-13).
    pub fn get(&self, url: &str, headers: &[Header<'_>]) -> Result<Request, NetError> {
        let mut request = self.request(reqwest::Method::GET, url)?;
        insert_headers(request.headers_mut(), headers)?;
        Ok(request)
    }

    /// Sends `request`, for `purpose`, if the guard lets it go, and logs
    /// it either way. A redirect comes back as the reply; it is not
    /// followed.
    pub async fn send(&self, purpose: &str, request: Request) -> Result<Reply, NetError> {
        let url = request.url();
        let (host, port) = match (url.scheme(), url.host(), url.port_or_known_default()) {
            ("http" | "https", Some(host), Some(port)) => (host.to_owned(), port),
            _ => return Err(NetError::BadUrl(url.to_string())),
        };
        let local_only = self.local_only();
        let allowed = !local_only || is_this_computer(&host);
        let open = self.log.record(
            Connection {
                at: (self.clock)(),
                purpose: purpose.to_string(),
                host: host.to_string(),
                port,
                allowed,
                local_only,
                open: allowed,
            },
            None,
        );
        if !allowed {
            return Err(NetError::LocalOnly {
                host: host.to_string(),
            });
        }
        if local_only {
            let response = self
                .local
                .execute(request)
                .await
                .map_err(|e| NetError::Failed(e.to_string()))?;
            return Ok(Reply {
                response,
                cut_by: None,
                open,
            });
        }
        // Off this computer, possibly: turning local-only mode on cuts the
        // request, here and while its reply is read.
        let mut mode = self.mode.subscribe();
        let response = tokio::select! {
            sent = self.open.execute(request) => sent.map_err(|e| NetError::Failed(e.to_string()))?,
            () = switched_on(&mut mode) => return Err(NetError::LocalOnly { host: host.to_string() }),
        };
        Ok(Reply {
            response,
            cut_by: Some((mode, host.to_string())),
            open,
        })
    }

    /// Asks for a connection that an outside program makes for the core,
    /// which the guard cannot see: Claude Code, which the subscription
    /// provider starts, connects to its provider by itself (AD-22). The log
    /// names `host` and `port` as the program's maker gives them, for
    /// `purpose`. Local-only mode refuses it unless the host is this
    /// computer, and the log has the refusal; the caller must not start the
    /// program then. Once the program runs, [`Outside::started`] logs the
    /// connection, and the answer watches the mode: turning it on later
    /// ends the program's work (F-304, NF-17). A program that goes on after
    /// a pause, with another request, logs that one with a further
    /// [`Outside::started`].
    pub fn outside(
        self: &Arc<Self>,
        purpose: &str,
        host: &str,
        port: u16,
    ) -> Result<Outside, NetError> {
        let parsed =
            url::Host::parse(host).map_err(|_| NetError::BadUrl(format!("{host}:{port}")))?;
        let mut outside = Outside {
            net: Arc::clone(self),
            purpose: purpose.to_string(),
            host: parsed.to_string(),
            port,
            this_computer: is_this_computer(&parsed),
            mode: self.mode.subscribe(),
            open: None,
        };
        if !outside.allowed() {
            return Err(outside.log(false));
        }
        Ok(outside)
    }
}

/// Puts `headers` on a request; a secret header's value is marked
/// sensitive, so it never shows in debug output (NF-13).
fn insert_headers(map: &mut HeaderMap, headers: &[Header<'_>]) -> Result<(), NetError> {
    for header in headers {
        let (name, value, secret) = match header {
            Header::Plain(name, value) => (name, value, false),
            Header::Secret(name, value) => (name, value, true),
        };
        let invalid = || NetError::BadRequest(format!("the {name} header is not valid"));
        let key = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        let mut value = HeaderValue::from_str(value).map_err(|_| invalid())?;
        value.set_sensitive(secret);
        map.insert(key, value);
    }
    Ok(())
}

/// A reply from [`Net::send`]. Its body is read through it, so turning
/// local-only mode on cuts a reply from another computer mid-stream.
#[derive(Debug)]
pub struct Reply {
    response: Response,
    /// For a request sent with the mode off: the mode to watch, and the
    /// host, for the error.
    cut_by: Option<(watch::Receiver<bool>, String)>,
    /// Shows the connection as under way until the body has ended.
    open: Option<Open>,
}

impl Reply {
    pub fn status(&self) -> StatusCode {
        self.response.status()
    }

    pub fn headers(&self) -> &HeaderMap {
        self.response.headers()
    }

    /// The next piece of the body, or `None` at its end.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>, NetError> {
        let next = match &mut self.cut_by {
            None => self.response.chunk().await,
            Some((mode, host)) => tokio::select! {
                next = self.response.chunk() => next,
                () = switched_on(mode) => {
                    self.open = None;
                    return Err(NetError::LocalOnly { host: host.clone() });
                }
            },
        };
        if !matches!(next, Ok(Some(_))) {
            self.open = None;
        }
        next.map(|c| c.map(|b| b.to_vec()))
            .map_err(|e| NetError::Failed(e.to_string()))
    }

    /// The whole body, as text.
    pub async fn text(mut self) -> Result<String, NetError> {
        let mut body = Vec::new();
        while let Some(piece) = self.chunk().await? {
            body.extend_from_slice(&piece);
        }
        String::from_utf8(body).map_err(|e| NetError::Failed(e.to_string()))
    }
}

/// A connection an outside program makes for the core, as
/// [`Net::outside`] allowed it. The log shows it as under way from
/// [`Outside::started`] until it goes on with the next one, or is gone.
#[derive(Debug)]
pub struct Outside {
    net: Arc<Net>,
    purpose: String,
    host: String,
    port: u16,
    this_computer: bool,
    mode: watch::Receiver<bool>,
    open: Option<Open>,
}

impl Outside {
    /// Logs the connection, once the program runs. Local-only mode that
    /// turned on since [`Net::outside`] refuses it now, and the log says
    /// so: the caller then stops the program.
    pub fn started(&mut self) -> Result<(), NetError> {
        if self.allowed() {
            self.log(true);
            Ok(())
        } else {
            Err(self.log(false))
        }
    }

    /// The same connection, to wait for local-only mode beside the program.
    /// It does not hold the log's entry open: that is the program's.
    pub fn watcher(&self) -> Self {
        Self {
            net: Arc::clone(&self.net),
            purpose: self.purpose.clone(),
            host: self.host.clone(),
            port: self.port,
            this_computer: self.this_computer,
            mode: self.mode.clone(),
            open: None,
        }
    }

    /// Returns once local-only mode is on, with the error that says so;
    /// never for a host on this computer, or once the guard is gone. The
    /// caller then stops the program.
    pub async fn cut(&mut self) -> NetError {
        if self.this_computer {
            std::future::pending::<()>().await;
        }
        switched_on(&mut self.mode).await;
        self.refused()
    }

    fn allowed(&self) -> bool {
        self.this_computer || !self.net.local_only()
    }

    /// Logs the connection as `allowed` or not; answers the refusal.
    fn log(&mut self, allowed: bool) -> NetError {
        // The program goes on with another request: the one before ended.
        let before = self.open.take();
        let connection = Connection {
            at: (self.net.clock)(),
            purpose: self.purpose.clone(),
            host: self.host.clone(),
            port: self.port,
            allowed,
            local_only: self.net.local_only(),
            open: allowed,
        };
        self.open = self.net.log.record(connection, before);
        self.refused()
    }

    fn refused(&self) -> NetError {
        NetError::LocalOnly {
            host: self.host.clone(),
        }
    }
}

/// Returns once local-only mode is on; never, if the guard is gone.
async fn switched_on(mode: &mut watch::Receiver<bool>) {
    if mode.wait_for(|on| *on).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Whether the process's rustls provider offers the post-quantum key
/// exchange AD-20 chose aws-lc-rs for.
fn post_quantum_provider() -> bool {
    rustls::crypto::CryptoProvider::get_default().is_some_and(|p| {
        p.kx_groups
            .iter()
            .any(|g| g.name() == NamedGroup::X25519MLKEM768)
    })
}

/// Whether `host` names this computer: a loopback address, or `localhost`,
/// whose lookup the local-only resolver holds to loopback. The same rule as
/// the resolver's, so an IPv4 loopback address written as IPv6 counts.
fn is_this_computer(host: &url::Host<String>) -> bool {
    match host {
        url::Host::Domain(name) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            name.eq_ignore_ascii_case("localhost")
        }
        url::Host::Ipv4(ip) => is_loopback(IpAddr::V4(*ip)),
        url::Host::Ipv6(ip) => is_loopback(IpAddr::V6(*ip)),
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// A server on this computer that answers every request with `ok`.
    async fn server() -> u16 {
        answering(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await
    }

    /// A server on this computer that sends `answer` and then keeps the
    /// connection open without a word more.
    async fn answering(answer: &'static [u8]) -> u16 {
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
                    let _ = socket.write_all(answer).await;
                    tokio::time::sleep(Duration::from_secs(30)).await;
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
        net.send("test", request).await?.text().await
    }

    #[tokio::test]
    async fn local_only_mode_lets_requests_reach_this_computer() {
        let port = server().await;
        let net = net(true);
        let here = format!("http://127.0.0.1:{port}/");
        assert_eq!(get(&net, &here).await, Ok("ok".into()));
        let named = format!("http://localhost:{port}/");
        assert_eq!(get(&net, &named).await, Ok("ok".into()));
        let log = net.log().connections;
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
                open: false,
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
        let log = net.log().connections;
        assert_eq!(log.len(), 4);
        assert!(log.iter().all(|c| !c.allowed && c.local_only && !c.open));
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
        let log = net.log().connections;
        assert_eq!(
            log.iter()
                .map(|c| (c.allowed, c.local_only))
                .collect::<Vec<_>>(),
            [(true, false), (false, true)]
        );
        let bad = get(&net, "ftp://example.com/").await.unwrap_err();
        assert_eq!(bad.code(), "bad_url");
        assert_eq!(
            net.log().connections.len(),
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

    #[tokio::test]
    async fn no_redirect_is_followed_so_each_hop_meets_the_guard() {
        let port = answering(
            b"HTTP/1.1 302 Found\r\nlocation: http://192.0.2.1/\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        for local_only in [true, false] {
            let net = net(local_only);
            let request = net
                .request(reqwest::Method::GET, &format!("http://127.0.0.1:{port}/"))
                .unwrap();
            let reply = net.send("test", request).await.unwrap();
            assert_eq!(reply.status(), StatusCode::FOUND, "local_only {local_only}");
            assert_eq!(reply.headers()["location"], "http://192.0.2.1/");
            assert_eq!(net.log().connections.len(), 1);
        }
    }

    #[tokio::test]
    async fn the_guard_and_the_lookup_agree_on_what_is_this_computer() {
        let port = server().await;
        let net = net(true);
        for here in [
            format!("http://[::ffff:127.0.0.1]:{port}/"),
            format!("http://localhost.:{port}/"),
            format!("http://LOCALHOST:{port}/"),
            // The address parser reads a plain number as an IPv4 address.
            format!("http://2130706433:{port}/"),
        ] {
            let host = Url::parse(&here).unwrap().host().unwrap().to_owned();
            assert!(is_this_computer(&host), "{here}");
        }
        // The guard lets it go; whether it connects depends on the system's
        // dual-stack sockets.
        let _ = get(&net, &format!("http://[::ffff:127.0.0.1]:{port}/")).await;
        assert!(net.log().connections[0].allowed);
        for away in [
            "http://127.0.0.1@example.com/",
            "http://[::ffff:192.0.2.1]/",
            "http://localhost.example./",
        ] {
            assert_eq!(
                get(&net, away).await.unwrap_err().code(),
                "local_only",
                "{away}"
            );
        }
    }

    #[tokio::test]
    async fn turning_the_mode_on_cuts_a_request_under_way() {
        // Accepts, reads and never answers: a reply that has not started.
        let port = answering(b"").await;
        let net = Arc::new(net(false));
        let sending = {
            let net = Arc::clone(&net);
            tokio::spawn(async move { get(&net, &format!("http://127.0.0.1:{port}/")).await })
        };
        tokio::time::sleep(Duration::from_millis(200)).await;
        net.set_local_only(true);
        let cut = tokio::time::timeout(Duration::from_secs(5), sending)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cut.unwrap_err().code(), "local_only");
    }

    #[tokio::test]
    async fn turning_the_mode_on_cuts_a_reply_mid_stream() {
        // Sends its headers and the first piece, then waits.
        let port =
            answering(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n").await;
        let net = net(false);
        let request = net
            .request(reqwest::Method::GET, &format!("http://127.0.0.1:{port}/"))
            .unwrap();
        let mut reply = net.send("test", request).await.unwrap();
        assert_eq!(reply.chunk().await, Ok(Some(b"hello".to_vec())));
        net.set_local_only(true);
        let cut = tokio::time::timeout(Duration::from_secs(5), reply.chunk())
            .await
            .unwrap();
        assert_eq!(cut.unwrap_err().code(), "local_only");
    }

    #[tokio::test]
    async fn an_outside_program_s_connection_is_logged_and_refused_in_local_only_mode() {
        let net = Arc::new(net(false));
        let mut outside = net
            .outside("claude_code", "api.anthropic.com", 443)
            .unwrap();
        assert!(net.log().connections.is_empty(), "not before it runs");
        outside.started().unwrap();
        // A program that never ran is never logged as connected.
        let mut late = net
            .outside("claude_code", "api.anthropic.com", 443)
            .unwrap();
        net.set_local_only(true);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), outside.cut())
                .await
                .unwrap()
                .code(),
            "local_only",
            "turning the mode on ends the program's work"
        );
        // A program that started as the mode turned on is refused, and
        // logged as refused.
        assert_eq!(late.started().unwrap_err().code(), "local_only");
        // Local-only mode is refused before the program starts, and logged.
        let refused = net
            .outside("claude_code", "api.anthropic.com", 443)
            .unwrap_err();
        assert_eq!(refused.code(), "local_only");
        // A program that talks to this computer only is never cut.
        let mut here = net.outside("test", "localhost", 8080).unwrap();
        here.started().unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(50), here.cut())
                .await
                .is_err()
        );
        assert_eq!(
            net.log()
                .connections
                .iter()
                .map(|c| (
                    c.purpose.as_str(),
                    c.host.as_str(),
                    c.port,
                    c.allowed,
                    c.local_only
                ))
                .collect::<Vec<_>>(),
            [
                ("claude_code", "api.anthropic.com", 443, true, false),
                ("claude_code", "api.anthropic.com", 443, false, true),
                ("claude_code", "api.anthropic.com", 443, false, true),
                ("test", "localhost", 8080, true, true),
            ]
        );
        assert_eq!(
            net.outside("test", "not a host", 1).unwrap_err().code(),
            "bad_url"
        );
        assert_eq!(
            net.log().connections.len(),
            4,
            "a bad host is not a connection"
        );
    }

    #[tokio::test]
    async fn the_log_keeps_the_newest_connections_and_counts_the_rest() {
        let net = net(true);
        for _ in 0..LOG_LIMIT + 3 {
            let _ = get(&net, "http://192.0.2.1/").await;
        }
        let log = net.log();
        assert_eq!(log.connections.len(), LOG_LIMIT);
        assert_eq!(log.dropped, 3);
    }

    /// Which connections of the log are under way.
    fn open(net: &Net) -> Vec<bool> {
        net.log().connections.iter().map(|c| c.open).collect()
    }

    #[tokio::test]
    async fn a_connection_is_open_until_its_reply_is_read_dropped_or_cut() {
        let net = net(false);
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        net.on_log(Box::new(move || {
            counted.fetch_add(1, Ordering::AcqRel);
        }));
        let send = async |port: u16| {
            let request = net
                .request(reqwest::Method::GET, &format!("http://127.0.0.1:{port}/"))
                .unwrap();
            net.send("test", request).await
        };

        // Read to its end: the reply itself may still be there.
        let mut read = send(server().await).await.unwrap();
        assert_eq!(open(&net), [true], "the reply has only begun");
        assert_eq!(read.chunk().await, Ok(Some(b"ok".to_vec())));
        assert_eq!(read.chunk().await, Ok(None));
        assert_eq!(open(&net), [false]);
        assert_eq!(calls.load(Ordering::Acquire), 2, "it began and it ended");
        drop(read);
        assert_eq!(calls.load(Ordering::Acquire), 2, "it ends once");

        // Given up half way, as a stopped reply is.
        let streams =
            answering(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n").await;
        let dropped = send(streams).await.unwrap();
        assert_eq!(open(&net), [false, true]);
        drop(dropped);
        assert_eq!(open(&net), [false, false]);

        // Cut by local-only mode.
        let mut cut = send(streams).await.unwrap();
        assert_eq!(cut.chunk().await, Ok(Some(b"hello".to_vec())));
        net.set_local_only(true);
        assert!(cut.chunk().await.is_err());
        assert_eq!(open(&net), [false; 3]);
        net.set_local_only(false);

        // Nobody answers.
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let nobody = free.local_addr().unwrap().port();
        drop(free);
        assert_eq!(send(nobody).await.unwrap_err().code(), "network");
        assert_eq!(open(&net), [false; 4]);
    }

    #[tokio::test]
    async fn an_outside_program_s_connection_is_open_until_it_goes_on_or_stops() {
        let net = Arc::new(net(false));
        let mut outside = net
            .outside("claude_code", "api.anthropic.com", 443)
            .unwrap();
        outside.started().unwrap();
        assert_eq!(open(&net), [true]);
        // The program goes on with its next request. What waits for
        // local-only mode beside it holds nothing open.
        let watching = outside.watcher();
        outside.started().unwrap();
        assert_eq!(open(&net), [false, true]);
        drop(outside);
        assert_eq!(open(&net), [false, false]);
        drop(watching);
    }

    #[tokio::test]
    async fn an_open_connection_the_log_dropped_ends_without_a_trace() {
        let net = Arc::new(net(false));
        let mut long = net
            .outside("claude_code", "api.anthropic.com", 443)
            .unwrap();
        long.started().unwrap();
        for _ in 0..LOG_LIMIT {
            let mut next = net.outside("test", "localhost", 8080).unwrap();
            next.started().unwrap();
        }
        let before = net.log();
        assert_eq!(before.dropped, 1);
        drop(long);
        assert_eq!(net.log(), before);
    }

    /// A server on this computer that answers each request with the
    /// request itself, head and body, as it arrived.
    async fn echoing() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 4096];
                    // Read the head, then as many body bytes as it names.
                    loop {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        got.extend_from_slice(&buf[..n]);
                        let text = String::from_utf8_lossy(&got).to_string();
                        if let Some(end) = text.find("\r\n\r\n") {
                            let length = text[..end]
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length: "))
                                .and_then(|n| n.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            if got.len() >= end + 4 + length {
                                break;
                            }
                        }
                    }
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        got.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&got).await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn a_json_post_carries_its_headers_and_body_and_hides_a_secret() {
        let port = echoing().await;
        let net = net(true);
        let request = net
            .post_json(
                &format!("http://127.0.0.1:{port}/v1/messages"),
                &[
                    Header::Plain("anthropic-version", "2026-10-21"),
                    Header::Secret("x-api-key", "sk-test-key"),
                ],
                b"{\"a\":1}".to_vec(),
            )
            .unwrap();
        let shown = format!("{:?}", request.headers());
        assert!(!shown.contains("sk-test-key"), "{shown}");
        assert!(shown.contains("2026-10-21"), "{shown}");
        let echoed = net
            .send("test", request)
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(
            echoed.starts_with("POST /v1/messages HTTP/1.1\r\n"),
            "{echoed}"
        );
        assert!(
            echoed.contains("content-type: application/json\r\n"),
            "{echoed}"
        );
        assert!(
            echoed.contains("anthropic-version: 2026-10-21\r\n"),
            "{echoed}"
        );
        assert!(echoed.contains("x-api-key: sk-test-key\r\n"), "{echoed}");
        assert!(echoed.ends_with("\r\n\r\n{\"a\":1}"), "{echoed}");
        assert_eq!(
            format!("{:?}", Header::Secret("x-api-key", "sk-test-key")),
            "x-api-key: [redacted]"
        );
    }

    #[test]
    fn a_header_with_a_line_break_is_refused_without_its_value() {
        let net = net(true);
        let refused = net
            .post_json(
                "http://127.0.0.1/",
                &[Header::Secret("authorization", "Bearer a\r\nb")],
                Vec::new(),
            )
            .unwrap_err();
        assert_eq!(refused.code(), "bad_request");
        assert!(!refused.to_string().contains("Bearer"), "{refused}");
        assert!(net.post_json("not a url", &[], Vec::new()).is_err());
    }

    #[test]
    fn an_endpoint_says_whether_it_is_secure_and_on_this_computer() {
        assert_eq!(
            endpoint("https://api.anthropic.com"),
            Ok(Endpoint {
                host: "api.anthropic.com".into(),
                secure: true,
                this_computer: false
            })
        );
        assert_eq!(
            endpoint("http://localhost:11434/v1"),
            Ok(Endpoint {
                host: "localhost".into(),
                secure: false,
                this_computer: true
            })
        );
        assert_eq!(
            endpoint("http://[::1]:8080/v1").map(|e| e.this_computer),
            Ok(true)
        );
        assert_eq!(
            endpoint("http://192.168.1.20:11434/v1").map(|e| e.this_computer),
            Ok(false)
        );
        for bad in ["ftp://example.com/", "localhost:11434", "", "http://"] {
            assert_eq!(endpoint(bad).unwrap_err().code(), "bad_url", "{bad}");
        }
        let with_password = endpoint("https://user:pw@example.com/v1").unwrap_err();
        assert_eq!(with_password.code(), "bad_request");
        assert!(!with_password.to_string().contains("pw@"));
    }

    #[test]
    fn the_provider_offers_the_post_quantum_key_exchange() {
        let _ = net(false);
        assert!(post_quantum_provider());
    }
}
