//! Streaming writer for [HTTP Archive (HAR) 1.2](http://www.softwareishard.com/blog/har-12-spec/) files.
//!
//! Each entry goes to the output as you add it, so memory use stays flat for a HAR file of any size. The output
//! follows Python's `json` formatting with `ensure_ascii`.
//!
//! Models are generic over the string type `S` (`&str`, `String`, or any `AsRef<str>`), so callers can pass
//! borrowed data without copying it.
//!
//! ```
//! use harfile::{Content, Creator, Entry, HarWriter, Request, Response, Timings};
//!
//! let creator = Creator { name: "example", version: "1.0", comment: None };
//! let browser = Creator { name: "", version: "", comment: None };
//! let mut writer = HarWriter::new(Vec::new(), &creator, &browser, None)?;
//! writer.add_entry(&Entry {
//!     started_date_time: "2026-01-01T00:00:00+00:00",
//!     time: 1.into(),
//!     request: Request {
//!         method: "GET",
//!         url: "http://127.0.0.1/",
//!         http_version: "HTTP/1.1",
//!         cookies: vec![],
//!         headers: vec![],
//!         query_string: vec![],
//!         post_data: None,
//!         headers_size: (-1).into(),
//!         body_size: (-1).into(),
//!         comment: None,
//!     },
//!     response: Response {
//!         status: 200.into(),
//!         status_text: "OK",
//!         http_version: "HTTP/1.1",
//!         cookies: vec![],
//!         headers: vec![],
//!         content: Content { size: 0.into(), compression: None, mime_type: "", text: None, encoding: None, comment: None },
//!         redirect_url: "",
//!         headers_size: (-1).into(),
//!         body_size: (-1).into(),
//!         comment: None,
//!     },
//!     timings: Timings::new(0.into(), 0.into(), 0.into()),
//!     cache: None,
//!     server_ip_address: None,
//!     connection: None,
//!     comment: None,
//! })?;
//! let har = String::from_utf8(writer.finish()?).expect("HAR output is ASCII");
//! assert!(har.ends_with("]\n    }\n}"));
//! # Ok::<(), harfile::Error>(())
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]
use std::{fmt, io};

#[doc(hidden)]
pub mod json;

/// HAR specification version written to every file.
pub const HAR_VERSION: &str = "1.2";

/// A JSON number in any of the forms Python's `int | float` can take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number<S> {
    /// An integer in the `i64` range.
    Int(i64),
    /// A finite float; `NaN` and infinities are rejected when written.
    Float(f64),
    /// Decimal digits of an integer outside the `i64` range, with an optional leading `-`.
    BigInt(S),
}

impl<S> From<i64> for Number<S> {
    fn from(value: i64) -> Self {
        Number::Int(value)
    }
}

impl<S> From<f64> for Number<S> {
    fn from(value: f64) -> Self {
        Number::Float(value)
    }
}

/// The application that created the log. Also used for the browser.
#[derive(Debug, Clone, PartialEq)]
pub struct Creator<S> {
    /// Name of the application.
    pub name: S,
    /// Version of the application.
    pub version: S,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// The browser that created the log.
pub type Browser<S> = Creator<S>;

/// A cookie sent with a request or set by a response.
#[derive(Debug, Clone, PartialEq)]
pub struct Cookie<S> {
    /// Name of the cookie.
    pub name: S,
    /// Value of the cookie.
    pub value: S,
    /// Path the cookie applies to.
    pub path: Option<S>,
    /// Host the cookie applies to.
    pub domain: Option<S>,
    /// Expiration time, in ISO 8601 format.
    pub expires: Option<S>,
    /// Whether the cookie is HTTP only.
    pub http_only: Option<bool>,
    /// Whether the cookie is sent over SSL only.
    pub secure: Option<bool>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// A name-value pair: a header or a query string parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct Record<S> {
    /// Name of the header or parameter.
    pub name: S,
    /// Value of the header or parameter.
    pub value: S,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// A posted parameter, such as a form field or an uploaded file.
#[derive(Debug, Clone, PartialEq)]
pub struct PostParameter<S> {
    /// Name of the parameter.
    pub name: S,
    /// Value of the parameter, or the content of an uploaded file.
    pub value: Option<S>,
    /// Name of an uploaded file.
    pub file_name: Option<S>,
    /// Content type of an uploaded file.
    pub content_type: Option<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// The body of a request.
#[derive(Debug, Clone, PartialEq)]
pub struct PostData<S> {
    /// MIME type of the body.
    pub mime_type: S,
    /// Posted parameters, for URL-encoded and multipart bodies.
    pub params: Option<Vec<PostParameter<S>>>,
    /// The body as text.
    pub text: Option<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// A performed request.
#[derive(Debug, Clone, PartialEq)]
pub struct Request<S> {
    /// Request method, such as `GET`.
    pub method: S,
    /// Absolute URL of the request, fragments excluded.
    pub url: S,
    /// HTTP version, such as `HTTP/1.1`.
    pub http_version: S,
    /// Cookies sent with the request.
    pub cookies: Vec<Cookie<S>>,
    /// Request headers.
    pub headers: Vec<Record<S>>,
    /// Query string parameters parsed from the URL.
    pub query_string: Vec<Record<S>>,
    /// The request body.
    pub post_data: Option<PostData<S>>,
    /// Bytes from the start of the request to the body, or `-1` if unknown.
    pub headers_size: Number<S>,
    /// Size of the request body in bytes, or `-1` if unknown.
    pub body_size: Number<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// The body of a response.
#[derive(Debug, Clone, PartialEq)]
pub struct Content<S> {
    /// Length of the returned content in bytes.
    pub size: Number<S>,
    /// Bytes saved by compression.
    pub compression: Option<Number<S>>,
    /// MIME type of the content.
    pub mime_type: S,
    /// The decoded content, as text or encoded as `encoding` says.
    pub text: Option<S>,
    /// Encoding of `text`, such as `base64`.
    pub encoding: Option<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// A received response.
#[derive(Debug, Clone, PartialEq)]
pub struct Response<S> {
    /// Response status code.
    pub status: Number<S>,
    /// Response status text.
    pub status_text: S,
    /// HTTP version, such as `HTTP/1.1`.
    pub http_version: S,
    /// Cookies set by the response.
    pub cookies: Vec<Cookie<S>>,
    /// Response headers.
    pub headers: Vec<Record<S>>,
    /// The response body.
    pub content: Content<S>,
    /// Target of a redirect, from the `Location` header.
    pub redirect_url: S,
    /// Bytes from the start of the response to the body, or `-1` if unknown.
    pub headers_size: Number<S>,
    /// Size of the received body in bytes, or `-1` if unknown.
    pub body_size: Number<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// State of a cache entry before or after a request.
#[derive(Debug, Clone, PartialEq)]
pub struct CacheEntry<S> {
    /// Expiration time of the entry.
    pub expires: S,
    /// Last time the entry was opened.
    pub last_access: S,
    /// The entry's `ETag`.
    pub e_tag: S,
    /// Number of times the entry was opened.
    pub hit_count: Number<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// Info about a request coming from the browser cache.
#[derive(Debug, Clone, PartialEq)]
pub struct Cache<S> {
    /// State of the cache entry before the request.
    pub before_request: Option<CacheEntry<S>>,
    /// State of the cache entry after the request.
    pub after_request: Option<CacheEntry<S>>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// Time spent in each phase of a request, in milliseconds; `-1` where a phase does not apply.
#[derive(Debug, Clone, PartialEq)]
pub struct Timings<S> {
    /// Time to send the request.
    pub send: Number<S>,
    /// Time waiting for the response.
    pub wait: Number<S>,
    /// Time to read the response.
    pub receive: Number<S>,
    /// Time in a queue, waiting for a network connection.
    pub blocked: Number<S>,
    /// DNS resolution time.
    pub dns: Number<S>,
    /// Time to create the TCP connection.
    pub connect: Number<S>,
    /// Time of the SSL/TLS negotiation.
    pub ssl: Number<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

impl<S> Timings<S> {
    /// Timings with the optional phases set to `-1` ("does not apply").
    pub fn new(send: Number<S>, wait: Number<S>, receive: Number<S>) -> Self {
        Timings {
            send,
            wait,
            receive,
            blocked: Number::Int(-1),
            dns: Number::Int(-1),
            connect: Number::Int(-1),
            ssl: Number::Int(-1),
            comment: None,
        }
    }
}

/// A request and its response.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<S> {
    /// ISO 8601 date and time of the request start.
    pub started_date_time: S,
    /// Total elapsed time of the request in milliseconds.
    pub time: Number<S>,
    /// The request.
    pub request: Request<S>,
    /// The response.
    pub response: Response<S>,
    /// Time spent in each phase of the request.
    pub timings: Timings<S>,
    /// Info about the cache; written as `{}` when `None`.
    pub cache: Option<Cache<S>>,
    /// IP address of the server.
    pub server_ip_address: Option<S>,
    /// Unique ID of the TCP/IP connection.
    pub connection: Option<S>,
    /// A comment provided by the user or the application.
    pub comment: Option<S>,
}

/// An error from writing a HAR log.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// `NaN` and infinities have no JSON representation.
    NonFiniteFloat(f64),
    /// A [`Number::BigInt`] that is not a decimal integer.
    InvalidInteger(String),
    /// Writing to the output failed.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NonFiniteFloat(value) => {
                let repr = if value.is_nan() {
                    "nan"
                } else if value.is_sign_positive() {
                    "inf"
                } else {
                    "-inf"
                };
                write!(
                    f,
                    "Out of range float values are not JSON compliant: {repr}"
                )
            }
            Error::InvalidInteger(digits) => write!(f, "Invalid integer: {digits:?}"),
            Error::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::NonFiniteFloat(_) | Error::InvalidInteger(_) => None,
            Error::Io(error) => Some(error),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

/// Writes a HAR log to `W`, one entry at a time.
///
/// Each entry is serialized in full before anything reaches `W`, so an entry that cannot be serialized writes
/// nothing and the log stays valid. Every call issues one `write_all`, so `W` needs no extra buffering.
///
/// Call [`HarWriter::finish`] to close the log: dropping the writer leaves the output without its closing
/// brackets. After a write to `W` fails, the output may end mid-entry, so every later call fails too.
#[derive(Debug)]
pub struct HarWriter<W> {
    out: W,
    buf: Vec<u8>,
    has_entries: bool,
    has_failed: bool,
}

impl<W: io::Write> HarWriter<W> {
    /// Writes the log header and returns a writer ready for entries.
    ///
    /// # Errors
    ///
    /// Returns any error from writing to `out`.
    pub fn new<S: AsRef<str>>(
        mut out: W,
        creator: &Creator<S>,
        browser: &Browser<S>,
        comment: Option<S>,
    ) -> io::Result<Self> {
        let mut buf = Vec::with_capacity(4096);
        buf.extend_from_slice(b"{\n    \"log\": {\n        \"version\": \"");
        buf.extend_from_slice(HAR_VERSION.as_bytes());
        buf.extend_from_slice(b"\",\n        \"creator\": ");
        write_software(&mut buf, creator);
        buf.extend_from_slice(b",\n        \"browser\": ");
        write_software(&mut buf, browser);
        if let Some(comment) = comment {
            buf.extend_from_slice(b",\n        \"comment\": ");
            json::write_str(&mut buf, comment.as_ref());
        }
        buf.extend_from_slice(b",\n        \"entries\": [");
        out.write_all(&buf)?;
        buf.clear();
        Ok(HarWriter {
            out,
            buf,
            has_entries: false,
            has_failed: false,
        })
    }

    /// Appends one entry to the log.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NonFiniteFloat`] or [`Error::InvalidInteger`] for a number JSON cannot hold, writing
    /// nothing, or [`Error::Io`] if writing to the output fails now or failed before.
    pub fn add_entry<S: AsRef<str>>(&mut self, entry: &Entry<S>) -> Result<(), Error> {
        self.add_entry_with(|buf, is_first| write_entry(buf, entry, is_first))
    }

    /// Serializes and appends an entry using the writer's reusable buffer.
    ///
    /// This is an implementation hook for language bindings that need to serialize their native model objects
    /// directly. `serialize` must write one complete entry, including its leading separator, and receives whether it
    /// is the first entry. Nothing reaches the output when serialization fails.
    #[doc(hidden)]
    pub fn add_entry_with(
        &mut self,
        serialize: impl FnOnce(&mut Vec<u8>, bool) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.check_failed()?;
        let mut buf = std::mem::take(&mut self.buf);
        buf.clear();
        let result = serialize(&mut buf, !self.has_entries).and_then(|()| Ok(self.write(&buf)?));
        self.buf = buf;
        self.has_entries |= result.is_ok();
        result
    }

    /// Closes the log and returns the output.
    ///
    /// # Errors
    ///
    /// Returns any error from writing to the output, now or before.
    pub fn finish(mut self) -> io::Result<W> {
        self.check_failed()?;
        let tail: &[u8] = if self.has_entries {
            b"\n        ]\n    }\n}"
        } else {
            b"]\n    }\n}"
        };
        self.write(tail)?;
        Ok(self.out)
    }

    /// The underlying output, for calls such as `flush`. Writing to it directly corrupts the log.
    pub fn get_mut(&mut self) -> &mut W {
        &mut self.out
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let result = self.out.write_all(bytes);
        self.has_failed = result.is_err();
        result
    }

    fn check_failed(&self) -> io::Result<()> {
        if self.has_failed {
            Err(io::Error::other(
                "an earlier write failed, so the HAR log is incomplete",
            ))
        } else {
            Ok(())
        }
    }
}

fn write_software<S: AsRef<str>>(buf: &mut Vec<u8>, software: &Creator<S>) {
    buf.extend_from_slice(b"{\n            \"name\": ");
    json::write_str(buf, software.name.as_ref());
    buf.extend_from_slice(b",\n            \"version\": ");
    json::write_str(buf, software.version.as_ref());
    if let Some(comment) = &software.comment {
        buf.extend_from_slice(b",\n            \"comment\": ");
        json::write_str(buf, comment.as_ref());
    }
    buf.extend_from_slice(b"\n        }");
}

/// `", "key": "`, with the `, ` separator of Python's default `json` output.
#[doc(hidden)]
#[macro_export]
macro_rules! key {
    ($name:literal) => {
        concat!(", \"", $name, "\": ")
    };
}

/// An entry field on its own line, as `HarFile.add_entry` lays them out.
#[doc(hidden)]
#[macro_export]
macro_rules! entry_field {
    ($name:literal) => {
        concat!(",\n                \"", $name, "\": ").as_bytes()
    };
}

fn write_entry<S: AsRef<str>>(
    buf: &mut Vec<u8>,
    entry: &Entry<S>,
    is_first: bool,
) -> Result<(), Error> {
    buf.extend_from_slice(if is_first { b"\n" } else { b",\n" });
    buf.extend_from_slice(b"            {\n                \"startedDateTime\": ");
    json::write_str(buf, entry.started_date_time.as_ref());
    buf.extend_from_slice(entry_field!("time"));
    json::write_number(buf, &entry.time)?;
    buf.extend_from_slice(entry_field!("request"));
    write_request(buf, &entry.request)?;
    buf.extend_from_slice(entry_field!("response"));
    write_response(buf, &entry.response)?;
    buf.extend_from_slice(entry_field!("timings"));
    write_timings(buf, &entry.timings)?;
    buf.extend_from_slice(entry_field!("cache"));
    match &entry.cache {
        Some(cache) => write_cache(buf, cache)?,
        None => buf.extend_from_slice(b"{}"),
    }
    for (key, value) in [
        (entry_field!("serverIPAddress"), &entry.server_ip_address),
        (entry_field!("connection"), &entry.connection),
        (entry_field!("comment"), &entry.comment),
    ] {
        if let Some(value) = value {
            buf.extend_from_slice(key);
            json::write_str(buf, value.as_ref());
        }
    }
    buf.extend_from_slice(b"\n            }");
    Ok(())
}

/// A single-line JSON object with Python's default `", "` and `": "` separators.
#[doc(hidden)]
pub struct Object<'b> {
    buf: &'b mut Vec<u8>,
    is_empty: bool,
}

impl<'b> Object<'b> {
    pub fn new(buf: &'b mut Vec<u8>) -> Self {
        buf.push(b'{');
        Object {
            buf,
            is_empty: true,
        }
    }

    /// Writes `key`, a [`key!`] literal: one copy, dropping the separator before the first key.
    pub fn key(&mut self, key: &str) -> &mut Vec<u8> {
        debug_assert!(key.starts_with(", \""), "not a `key!` literal: {key:?}");
        let key = if self.is_empty { &key[2..] } else { key };
        self.is_empty = false;
        self.buf.extend_from_slice(key.as_bytes());
        self.buf
    }

    pub fn str<S: AsRef<str>>(&mut self, key: &str, value: &S) -> &mut Self {
        json::write_str(self.key(key), value.as_ref());
        self
    }

    pub fn opt_str<S: AsRef<str>>(&mut self, key: &str, value: Option<&S>) -> &mut Self {
        if let Some(value) = value {
            self.str(key, value);
        }
        self
    }

    pub fn opt_bool(&mut self, key: &str, value: Option<bool>) -> &mut Self {
        if let Some(value) = value {
            let literal: &[u8] = if value { b"true" } else { b"false" };
            self.key(key).extend_from_slice(literal);
        }
        self
    }

    /// # Errors
    ///
    /// Returns an error for a number JSON cannot hold.
    pub fn number<S: AsRef<str>>(
        &mut self,
        key: &str,
        value: &Number<S>,
    ) -> Result<&mut Self, Error> {
        json::write_number(self.key(key), value)?;
        Ok(self)
    }

    fn list<T>(
        &mut self,
        key: &str,
        items: &[T],
        mut write: impl FnMut(&mut Vec<u8>, &T),
    ) -> &mut Self {
        let buf = self.key(key);
        buf.push(b'[');
        for (idx, item) in items.iter().enumerate() {
            if idx > 0 {
                buf.extend_from_slice(b", ");
            }
            write(buf, item);
        }
        buf.push(b']');
        self
    }

    pub fn end(&mut self) {
        self.buf.push(b'}');
    }
}

fn write_cookie<S: AsRef<str>>(buf: &mut Vec<u8>, cookie: &Cookie<S>) {
    Object::new(buf)
        .str(key!("name"), &cookie.name)
        .str(key!("value"), &cookie.value)
        .opt_str(key!("path"), cookie.path.as_ref())
        .opt_str(key!("domain"), cookie.domain.as_ref())
        .opt_str(key!("expires"), cookie.expires.as_ref())
        .opt_bool(key!("httpOnly"), cookie.http_only)
        .opt_bool(key!("secure"), cookie.secure)
        .opt_str(key!("comment"), cookie.comment.as_ref())
        .end();
}

fn write_record<S: AsRef<str>>(buf: &mut Vec<u8>, record: &Record<S>) {
    Object::new(buf)
        .str(key!("name"), &record.name)
        .str(key!("value"), &record.value)
        .opt_str(key!("comment"), record.comment.as_ref())
        .end();
}

fn write_post_parameter<S: AsRef<str>>(buf: &mut Vec<u8>, param: &PostParameter<S>) {
    Object::new(buf)
        .str(key!("name"), &param.name)
        .opt_str(key!("value"), param.value.as_ref())
        .opt_str(key!("fileName"), param.file_name.as_ref())
        .opt_str(key!("contentType"), param.content_type.as_ref())
        .opt_str(key!("comment"), param.comment.as_ref())
        .end();
}

fn write_request<S: AsRef<str>>(buf: &mut Vec<u8>, request: &Request<S>) -> Result<(), Error> {
    let mut object = Object::new(buf);
    object
        .str(key!("method"), &request.method)
        .str(key!("url"), &request.url)
        .str(key!("httpVersion"), &request.http_version)
        .list(key!("cookies"), &request.cookies, write_cookie)
        .list(key!("headers"), &request.headers, write_record)
        .list(key!("queryString"), &request.query_string, write_record)
        .number(key!("headersSize"), &request.headers_size)?
        .number(key!("bodySize"), &request.body_size)?;
    if let Some(post_data) = &request.post_data {
        let buf = object.key(key!("postData"));
        let mut inner = Object::new(buf);
        inner.str(key!("mimeType"), &post_data.mime_type);
        if let Some(params) = &post_data.params {
            inner.list(key!("params"), params, write_post_parameter);
        }
        inner
            .opt_str(key!("text"), post_data.text.as_ref())
            .opt_str(key!("comment"), post_data.comment.as_ref())
            .end();
    }
    object
        .opt_str(key!("comment"), request.comment.as_ref())
        .end();
    Ok(())
}

fn write_response<S: AsRef<str>>(buf: &mut Vec<u8>, response: &Response<S>) -> Result<(), Error> {
    let mut object = Object::new(buf);
    object
        .number(key!("status"), &response.status)?
        .str(key!("statusText"), &response.status_text)
        .str(key!("httpVersion"), &response.http_version)
        .list(key!("cookies"), &response.cookies, write_cookie)
        .list(key!("headers"), &response.headers, write_record);
    let content = &response.content;
    let mut inner = Object::new(object.key(key!("content")));
    inner.number(key!("size"), &content.size)?;
    if let Some(compression) = &content.compression {
        inner.number(key!("compression"), compression)?;
    }
    inner
        .str(key!("mimeType"), &content.mime_type)
        .opt_str(key!("text"), content.text.as_ref())
        .opt_str(key!("encoding"), content.encoding.as_ref())
        .opt_str(key!("comment"), content.comment.as_ref())
        .end();
    object
        .str(key!("redirectURL"), &response.redirect_url)
        .number(key!("headersSize"), &response.headers_size)?
        .number(key!("bodySize"), &response.body_size)?
        .opt_str(key!("comment"), response.comment.as_ref())
        .end();
    Ok(())
}

fn write_timings<S: AsRef<str>>(buf: &mut Vec<u8>, timings: &Timings<S>) -> Result<(), Error> {
    Object::new(buf)
        .number(key!("send"), &timings.send)?
        .number(key!("wait"), &timings.wait)?
        .number(key!("receive"), &timings.receive)?
        .number(key!("blocked"), &timings.blocked)?
        .number(key!("dns"), &timings.dns)?
        .number(key!("connect"), &timings.connect)?
        .number(key!("ssl"), &timings.ssl)?
        .opt_str(key!("comment"), timings.comment.as_ref())
        .end();
    Ok(())
}

fn write_cache_entry<S: AsRef<str>>(buf: &mut Vec<u8>, entry: &CacheEntry<S>) -> Result<(), Error> {
    Object::new(buf)
        .str(key!("expires"), &entry.expires)
        .str(key!("lastAccess"), &entry.last_access)
        .str(key!("eTag"), &entry.e_tag)
        .number(key!("hitCount"), &entry.hit_count)?
        .opt_str(key!("comment"), entry.comment.as_ref())
        .end();
    Ok(())
}

fn write_cache<S: AsRef<str>>(buf: &mut Vec<u8>, cache: &Cache<S>) -> Result<(), Error> {
    let mut object = Object::new(buf);
    for (key, entry) in [
        (key!("beforeRequest"), &cache.before_request),
        (key!("afterRequest"), &cache.after_request),
    ] {
        if let Some(entry) = entry {
            write_cache_entry(object.key(key), entry)?;
        }
    }
    object
        .opt_str(key!("comment"), cache.comment.as_ref())
        .end();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use test_case::test_case;

    use super::*;

    fn entry(time: Number<&str>) -> Entry<&str> {
        let content = Content {
            size: 0.into(),
            compression: None,
            mime_type: "",
            text: None,
            encoding: None,
            comment: None,
        };
        Entry {
            started_date_time: "2026-01-01T00:00:00+00:00",
            time,
            request: Request {
                method: "GET",
                url: "http://127.0.0.1/",
                http_version: "HTTP/1.1",
                cookies: vec![],
                headers: vec![],
                query_string: vec![],
                post_data: None,
                headers_size: (-1).into(),
                body_size: (-1).into(),
                comment: None,
            },
            response: Response {
                status: 200.into(),
                status_text: "OK",
                http_version: "HTTP/1.1",
                cookies: vec![],
                headers: vec![],
                content,
                redirect_url: "",
                headers_size: (-1).into(),
                body_size: (-1).into(),
                comment: None,
            },
            timings: Timings::new(0.into(), 0.into(), 0.into()),
            cache: None,
            server_ip_address: None,
            connection: None,
            comment: None,
        }
    }

    fn writer<W: io::Write>(out: W) -> HarWriter<W> {
        let software = Creator {
            name: "test",
            version: "1",
            comment: None,
        };
        HarWriter::new(out, &software, &software, None).expect("header fits")
    }

    fn cookie() -> Cookie<&'static str> {
        Cookie {
            name: "session",
            value: "1",
            path: Some("/"),
            domain: Some("example.com"),
            expires: Some("2026-01-02T00:00:00Z"),
            http_only: Some(true),
            secure: Some(false),
            comment: Some("c"),
        }
    }

    fn cache_entry() -> CacheEntry<&'static str> {
        CacheEntry {
            expires: "e",
            last_access: "l",
            e_tag: "t",
            hit_count: 3.into(),
            comment: Some("x"),
        }
    }

    fn full_request() -> Request<&'static str> {
        Request {
            method: "POST",
            url: "http://127.0.0.1/",
            http_version: "HTTP/1.1",
            cookies: vec![
                cookie(),
                Cookie {
                    name: "plain",
                    value: "2",
                    path: None,
                    domain: None,
                    expires: None,
                    http_only: None,
                    secure: None,
                    comment: None,
                },
            ],
            headers: vec![Record {
                name: "Content-Type",
                value: "multipart/form-data",
                comment: Some("h"),
            }],
            query_string: vec![Record {
                name: "q",
                value: "\u{e9}",
                comment: None,
            }],
            post_data: Some(PostData {
                mime_type: "multipart/form-data",
                params: Some(vec![
                    PostParameter {
                        name: "file",
                        value: Some("data"),
                        file_name: Some("a.txt"),
                        content_type: Some("text/plain"),
                        comment: Some("p"),
                    },
                    PostParameter {
                        name: "empty",
                        value: None,
                        file_name: None,
                        content_type: None,
                        comment: None,
                    },
                ]),
                text: Some("data"),
                comment: Some("pd"),
            }),
            headers_size: 10.into(),
            body_size: 4.into(),
            comment: Some("req"),
        }
    }

    fn full_response() -> Response<&'static str> {
        Response {
            status: 200.into(),
            status_text: "OK",
            http_version: "HTTP/1.1",
            cookies: vec![cookie()],
            headers: vec![],
            content: Content {
                size: 4.into(),
                compression: Some(2.into()),
                mime_type: "text/plain",
                text: Some("ZGF0YQ=="),
                encoding: Some("base64"),
                comment: Some("ct"),
            },
            redirect_url: "",
            headers_size: 20.into(),
            body_size: 4.into(),
            comment: Some("resp"),
        }
    }

    #[test]
    fn writes_python_json_layout() {
        let creator = Creator {
            name: "test",
            version: "1",
            comment: Some("made by test"),
        };
        let browser = Creator {
            name: "b",
            version: "2",
            comment: None,
        };
        let mut writer =
            HarWriter::new(Vec::new(), &creator, &browser, Some("log comment")).expect("in memory");
        writer
            .add_entry(&Entry {
                started_date_time: "2026-01-01T00:00:00+00:00",
                time: 1.5.into(),
                request: full_request(),
                response: full_response(),
                timings: Timings {
                    send: 1.into(),
                    wait: 2.into(),
                    receive: 3.into(),
                    blocked: 4.into(),
                    dns: 5.into(),
                    connect: 6.into(),
                    ssl: 7.into(),
                    comment: Some("tm"),
                },
                cache: Some(Cache {
                    before_request: Some(cache_entry()),
                    after_request: Some(cache_entry()),
                    comment: Some("cache"),
                }),
                server_ip_address: Some("127.0.0.1"),
                connection: Some("42"),
                comment: Some("entry"),
            })
            .expect("valid entry");
        let mut minimal = entry(Number::BigInt("123456789012345678901234567890"));
        minimal.started_date_time = "2026-01-01T00:00:01+00:00";
        minimal.request.url = "/";
        minimal.request.post_data = Some(PostData {
            mime_type: "text/plain",
            params: None,
            text: None,
            comment: None,
        });
        minimal.response.status = 204.into();
        minimal.response.status_text = "";
        minimal.cache = Some(Cache {
            before_request: None,
            after_request: None,
            comment: None,
        });
        writer.add_entry(&minimal).expect("valid entry");
        let output = String::from_utf8(writer.finish().expect("in memory")).expect("ASCII");
        assert_eq!(
            output,
            r#"{
    "log": {
        "version": "1.2",
        "creator": {
            "name": "test",
            "version": "1",
            "comment": "made by test"
        },
        "browser": {
            "name": "b",
            "version": "2"
        },
        "comment": "log comment",
        "entries": [
            {
                "startedDateTime": "2026-01-01T00:00:00+00:00",
                "time": 1.5,
                "request": {"method": "POST", "url": "http://127.0.0.1/", "httpVersion": "HTTP/1.1", "cookies": [{"name": "session", "value": "1", "path": "/", "domain": "example.com", "expires": "2026-01-02T00:00:00Z", "httpOnly": true, "secure": false, "comment": "c"}, {"name": "plain", "value": "2"}], "headers": [{"name": "Content-Type", "value": "multipart/form-data", "comment": "h"}], "queryString": [{"name": "q", "value": "\u00e9"}], "headersSize": 10, "bodySize": 4, "postData": {"mimeType": "multipart/form-data", "params": [{"name": "file", "value": "data", "fileName": "a.txt", "contentType": "text/plain", "comment": "p"}, {"name": "empty"}], "text": "data", "comment": "pd"}, "comment": "req"},
                "response": {"status": 200, "statusText": "OK", "httpVersion": "HTTP/1.1", "cookies": [{"name": "session", "value": "1", "path": "/", "domain": "example.com", "expires": "2026-01-02T00:00:00Z", "httpOnly": true, "secure": false, "comment": "c"}], "headers": [], "content": {"size": 4, "compression": 2, "mimeType": "text/plain", "text": "ZGF0YQ==", "encoding": "base64", "comment": "ct"}, "redirectURL": "", "headersSize": 20, "bodySize": 4, "comment": "resp"},
                "timings": {"send": 1, "wait": 2, "receive": 3, "blocked": 4, "dns": 5, "connect": 6, "ssl": 7, "comment": "tm"},
                "cache": {"beforeRequest": {"expires": "e", "lastAccess": "l", "eTag": "t", "hitCount": 3, "comment": "x"}, "afterRequest": {"expires": "e", "lastAccess": "l", "eTag": "t", "hitCount": 3, "comment": "x"}, "comment": "cache"},
                "serverIPAddress": "127.0.0.1",
                "connection": "42",
                "comment": "entry"
            },
            {
                "startedDateTime": "2026-01-01T00:00:01+00:00",
                "time": 123456789012345678901234567890,
                "request": {"method": "GET", "url": "/", "httpVersion": "HTTP/1.1", "cookies": [], "headers": [], "queryString": [], "headersSize": -1, "bodySize": -1, "postData": {"mimeType": "text/plain"}},
                "response": {"status": 204, "statusText": "", "httpVersion": "HTTP/1.1", "cookies": [], "headers": [], "content": {"size": 0, "mimeType": ""}, "redirectURL": "", "headersSize": -1, "bodySize": -1},
                "timings": {"send": 0, "wait": 0, "receive": 0, "blocked": -1, "dns": -1, "connect": -1, "ssl": -1},
                "cache": {}
            }
        ]
    }
}"#
        );
    }

    #[test_case(f64::NAN.into(), "Out of range float values are not JSON compliant: nan" ; "nan")]
    #[test_case(Number::BigInt("1.5"), "Invalid integer: \"1.5\"" ; "fractional big integer")]
    fn invalid_number_writes_nothing(time: Number<&str>, message: &str) {
        let mut writer = writer(Vec::new());
        let error = writer.add_entry(&entry(time)).expect_err("invalid number");
        assert_eq!(error.to_string(), message);
        assert!(error.source().is_none());
        writer.add_entry(&entry(1.5.into())).expect("valid entry");
        let output = String::from_utf8(writer.finish().expect("in memory")).expect("ASCII");
        assert_eq!(output.matches("startedDateTime").count(), 1);
        assert!(output.contains("\"time\": 1.5,"));
    }

    #[test]
    fn failed_write_fails_later_calls() {
        let mut output = [0; 300];
        let mut writer = writer(&mut output[..]);
        let error = writer
            .add_entry(&entry(1.into()))
            .expect_err("output is full");
        assert!(matches!(error, Error::Io(_)));
        assert_eq!(error.to_string(), "failed to write whole buffer");
        assert!(error.source().is_some());
        let remaining = writer.get_mut().len();
        assert!(matches!(
            writer.add_entry(&entry(1.into())),
            Err(Error::Io(_))
        ));
        assert_eq!(writer.get_mut().len(), remaining);
        writer.finish().expect_err("an earlier write failed");
    }
}
