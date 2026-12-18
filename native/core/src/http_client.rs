//! Lightweight blocking HTTP/1.1 + HTTPS (`rustls`) client built on crates already in the
//! workspace (`httparse`, `rustls`, `url`, `base64`). Supports streaming audio (`Range`),
//! WebDAV (`PROPFIND`), Subsonic/Jellyfin REST APIs, and DLNA/AirPlay control requests.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use url::Url;

use crate::error::{CoreError, Result};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_REDIRECTS: usize = 5;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const USER_AGENT: &str = "Playhead/1.0";

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self::new("GET", url)
    }

    pub fn head(url: impl Into<String>) -> Self {
        Self::new("HEAD", url)
    }

    pub fn post(url: impl Into<String>, body: Vec<u8>) -> Self {
        let mut req = Self::new("POST", url);
        req.body = Some(body);
        req
    }

    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: None,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct HttpStreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub reader: Box<dyn Read + Send>,
}

impl HttpStreamResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub fn basic_auth_header(username: &str, password: &str) -> String {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
    format!("Basic {encoded}")
}

/// A single request for clients that must never forward credentials across redirects.
pub(crate) fn send_once(request: &HttpRequest) -> Result<HttpStreamResponse> {
    let url = Url::parse(&request.url).map_err(|_| CoreError::Other("Invalid URL".into()))?;
    execute_once(
        &request.method,
        &url,
        &request.headers,
        request.body.as_deref(),
        request.timeout,
    )
}

/// Sends an HTTP(S) request and collects the entire response body.
pub fn send(request: &HttpRequest) -> Result<HttpResponse> {
    let mut stream = send_stream(request)?;
    let mut body = Vec::new();
    if !request.method.eq_ignore_ascii_case("HEAD") {
        stream.reader.read_to_end(&mut body)?;
    }
    Ok(HttpResponse {
        status: stream.status,
        headers: stream.headers,
        body,
    })
}

/// Sends an HTTP(S) request and returns a streaming reader over the decoded response body.
pub fn send_stream(request: &HttpRequest) -> Result<HttpStreamResponse> {
    let mut current_url = Url::parse(&request.url)
        .map_err(|error| CoreError::Other(format!("Invalid URL '{}': {error}", request.url)))?;
    let mut method = request.method.clone();
    let mut body = request.body.clone();

    for _ in 0..=MAX_REDIRECTS {
        let mut resp = execute_once(
            &method,
            &current_url,
            &request.headers,
            body.as_deref(),
            request.timeout,
        )?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(location) = resp.header("location").map(str::to_string) {
                current_url = current_url.join(&location).map_err(|error| {
                    CoreError::Other(format!("Invalid redirect URL '{location}': {error}"))
                })?;
                if resp.status == 303 || (matches!(resp.status, 301 | 302) && method == "POST") {
                    method = "GET".into();
                    body = None;
                }
                continue;
            }
        }
        // Drain nothing for callers; return reader directly.
        let _ = &mut resp;
        return Ok(resp);
    }
    Err(CoreError::Other("Too many HTTP redirects".into()))
}

enum Transport {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

fn tls_config() -> Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(cfg) = CONFIG.get() {
        return Ok(cfg.clone());
    }
    let mut roots = RootCertStore::empty();
    let certs = rustls_native_certs::load_native_certs();
    for cert in certs.certs {
        let _ = roots.add(cert);
    }
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let arc = Arc::new(config);
    let _ = CONFIG.set(arc.clone());
    Ok(arc)
}

fn connect(url: &Url, timeout: Duration) -> Result<Transport> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(CoreError::Unsupported(format!(
            "Unsupported URL scheme '{scheme}'"
        )));
    }
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::Other("URL is missing a host".into()))?;
    // URL host strings retain IPv6 brackets, but socket lookup and TLS expect a bare address.
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url
        .port_or_known_default()
        .ok_or_else(|| CoreError::Other("URL is missing a port".into()))?;
    let addrs: Vec<_> = (host, port).to_socket_addrs()?.collect();
    if addrs.is_empty() {
        return Err(CoreError::Other(format!("Could not resolve host '{host}'")));
    }
    let mut last_err = None;
    let mut stream = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let stream = match stream {
        Some(s) => s,
        None => {
            return Err(CoreError::Io(last_err.unwrap_or_else(|| {
                io::Error::new(io::ErrorKind::NotConnected, "Failed to connect")
            })));
        }
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let _ = stream.set_nodelay(true);

    if scheme == "https" {
        let server_name = ServerName::try_from(host.to_string())
            .map_err(|_| CoreError::Other(format!("Invalid TLS host '{host}'")))?;
        let conn = ClientConnection::new(tls_config()?, server_name)
            .map_err(|error| CoreError::Other(format!("TLS handshake init failed: {error}")))?;
        Ok(Transport::Tls(Box::new(StreamOwned::new(conn, stream))))
    } else {
        Ok(Transport::Plain(stream))
    }
}

fn execute_once(
    method: &str,
    url: &Url,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpStreamResponse> {
    let mut transport = connect(url, timeout)?;
    let path_and_query = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_string(),
    };
    let target = if path_and_query.is_empty() {
        "/".to_string()
    } else {
        path_and_query
    };
    let host_header = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_string(),
    };

    let mut wire = format!("{method} {target} HTTP/1.1\r\n");
    wire.push_str(&format!("Host: {host_header}\r\n"));
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
    {
        wire.push_str(&format!("User-Agent: {USER_AGENT}\r\n"));
    }
    wire.push_str("Connection: close\r\n");

    let has_auth = headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
    if !has_auth && (!url.username().is_empty() || url.password().is_some()) {
        let auth = basic_auth_header(url.username(), url.password().unwrap_or_default());
        wire.push_str(&format!("Authorization: {auth}\r\n"));
    }

    let mut has_content_len = false;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("content-length") {
            has_content_len = true;
        }
        wire.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(payload) = body {
        if !has_content_len {
            wire.push_str(&format!("Content-Length: {}\r\n", payload.len()));
        }
    }
    wire.push_str("\r\n");
    transport.write_all(wire.as_bytes())?;
    if let Some(payload) = body {
        transport.write_all(payload)?;
    }
    transport.flush()?;

    // Read HTTP response headers cleanly, leaving any leftover body bytes in BufReader.
    let mut raw_headers = Vec::with_capacity(1024);
    let mut buf = [0u8; 4096];
    let header_end;
    loop {
        let n = transport.read(&mut buf)?;
        if n == 0 {
            return Err(CoreError::Other(
                "Connection closed before HTTP response headers finished".into(),
            ));
        }
        raw_headers.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_header_end(&raw_headers) {
            header_end = pos;
            break;
        }
        if raw_headers.len() > MAX_HEADER_BYTES {
            return Err(CoreError::Other("HTTP response headers too large".into()));
        }
    }

    let mut parsed_headers = [httparse::EMPTY_HEADER; 64];
    let mut parsed = httparse::Response::new(&mut parsed_headers);
    let status = match parsed.parse(&raw_headers[..header_end]) {
        Ok(httparse::Status::Complete(_)) => parsed.code.unwrap_or(0),
        _ => return Err(CoreError::Other("Malformed HTTP response".into())),
    };
    let resp_headers: Vec<(String, String)> = parsed
        .headers
        .iter()
        .map(|h| {
            (
                h.name.to_string(),
                String::from_utf8_lossy(h.value).trim().to_string(),
            )
        })
        .collect();

    let leftover = raw_headers[header_end..].to_vec();
    let chained = io::Cursor::new(leftover).chain(transport);
    let is_chunked = resp_headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
    });
    let content_length = resp_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<u64>().ok());

    let reader: Box<dyn Read + Send> = if method.eq_ignore_ascii_case("HEAD")
        || matches!(status, 100..=199 | 204 | 304)
    {
        Box::new(io::empty())
    } else if is_chunked {
        Box::new(ChunkedReader::new(BufReader::new(chained)))
    } else if let Some(len) = content_length {
        Box::new(chained.take(len))
    } else {
        Box::new(chained)
    };

    Ok(HttpStreamResponse {
        status,
        headers: resp_headers,
        reader,
    })
}

fn find_header_end(data: &[u8]) -> Option<usize> {
    data.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|idx| idx + 4)
}

struct ChunkedReader<R: BufRead> {
    inner: R,
    remaining: usize,
    done: bool,
}

impl<R: BufRead> ChunkedReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            remaining: 0,
            done: false,
        }
    }

    fn read_chunk_size(&mut self) -> io::Result<usize> {
        let mut line = String::new();
        let n = self.inner.read_line(&mut line)?;
        if n == 0 {
            return Ok(0);
        }
        let hex = line
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        usize::from_str_radix(hex, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid HTTP chunk size"))
    }
}

impl<R: BufRead> Read for ChunkedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let size = self.read_chunk_size()?;
            if size == 0 {
                self.done = true;
                return Ok(0);
            }
            self.remaining = size;
        }
        let to_read = buf.len().min(self.remaining);
        let n = self.inner.read(&mut buf[..to_read])?;
        if n == 0 {
            self.done = true;
            return Ok(0);
        }
        self.remaining -= n;
        if self.remaining == 0 {
            // Consume trailing CRLF after each chunk.
            let mut crlf = [0u8; 2];
            let _ = self.inner.read_exact(&mut crlf);
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn sends_one_user_agent_with_or_without_an_override() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        for (name, expected) in [
            (None, USER_AGENT),
            (Some("User-Agent"), "Playhead-Updater/1.0"),
            (Some("user-agent"), "custom"),
        ] {
            let mut request = HttpRequest::get(&url);
            if let Some(name) = name {
                request = request.header(name, expected);
            }
            let client = thread::spawn(move || send(&request).unwrap());
            let (mut socket, _) = listener.accept().unwrap();
            let mut agents = Vec::new();
            for line in BufReader::new(&socket).lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("user-agent") {
                        agents.push(value.trim().to_owned());
                    }
                }
            }
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
                .unwrap();
            client.join().unwrap();
            assert_eq!(agents, [expected]);
        }
    }

    #[test]
    fn handles_redirects_and_chunked_encoding() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            // First request: 302 redirect
            let (mut s1, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = s1.read(&mut req);
            let resp1 = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{addr}/target\r\nContent-Length: 0\r\n\r\n"
            );
            s1.write_all(resp1.as_bytes()).unwrap();
            // Second request: chunked body
            let (mut s2, _) = listener.accept().unwrap();
            let _ = s2.read(&mut req);
            let resp2 = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
            s2.write_all(resp2.as_bytes()).unwrap();
        });

        let response = send(&HttpRequest::get(format!("http://{addr}/start"))).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), "hello world");
        handle.join().unwrap();
    }
}
