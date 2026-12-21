//! Python bindings for the `harfile` crate.
use std::io;
#[cfg(fast_constructor)]
use std::ptr;

#[cfg(fast_constructor)]
use pyo3::ffi;

use harfile::{Creator, Error, HAR_VERSION, HarWriter, Number, json};
use pyo3::{
    PyTypeInfo,
    exceptions::{PyTypeError, PyValueError},
    intern,
    prelude::*,
    sync::PyOnceLock,
    types::{
        PyBytes, PyDateAccess, PyDateTime, PyDelta, PyDeltaAccess, PyDict, PyString, PyTimeAccess,
        PyType, PyTzInfo, PyTzInfoAccess,
    },
};

mod models;

use models::{PyNumber, Str};

// Resolved when the module loads: writing must not import, because the caller may write from a thread where an import
// can deadlock with the main thread's own.
static DATETIME: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static PATH_LIKE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static BUILTINS: PyOnceLock<Py<PyModule>> = PyOnceLock::new();

fn into_py_err(error: harfile::Error) -> PyErr {
    match error {
        harfile::Error::Io(error) => io_into_py_err(error),
        error => PyValueError::new_err(error.to_string()),
    }
}

/// Restores the Python exception that [`FileWriter`] carried through `io::Error`.
fn io_into_py_err(error: io::Error) -> PyErr {
    error.downcast::<PyErr>().unwrap_or_else(PyErr::from)
}

/// Hands each chunk `HarWriter` writes to `fd.write`: as `bytes` to a file opened in binary mode, otherwise as a `str`.
struct FileWriter {
    fd: Py<PyAny>,
    binary: bool,
}

impl io::Write for FileWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Python::attach(|py| {
            let chunk = if self.binary {
                PyBytes::new(py, buf).into_any()
            } else {
                ascii_string(py, buf)?.into_any()
            };
            let written = self
                .fd
                .bind(py)
                .call_method1(intern!(py, "write"), (chunk,))?
                .extract::<usize>()?;
            if written > buf.len() {
                return Err(PyValueError::new_err(format!(
                    "write() returned {written} bytes for a {}-byte buffer",
                    buf.len()
                )));
            }
            Ok(written)
        })
        .map_err(|error: PyErr| io::Error::other(error))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A `str` from the writer's output, which is ASCII: copied without decoding.
#[cfg(fast_constructor)]
fn ascii_string<'py>(py: Python<'py>, buf: &[u8]) -> PyResult<Bound<'py, PyString>> {
    if !buf.is_ascii() {
        return PyString::from_bytes(py, buf);
    }
    let len = ffi::Py_ssize_t::try_from(buf.len())?;
    // SAFETY: `PyUnicode_New` with a maximum char of 127 makes a compact ASCII string with room for `len` bytes, and
    // the bytes are ASCII, as that kind requires.
    unsafe {
        let string = Bound::from_owned_ptr_or_err(py, ffi::PyUnicode_New(len, 127))?;
        ptr::copy_nonoverlapping(
            buf.as_ptr(),
            ffi::PyUnicode_DATA(string.as_ptr()).cast::<u8>(),
            buf.len(),
        );
        Ok(string.cast_into_unchecked())
    }
}

/// A `str` from the writer's output, which is ASCII: CPython decodes it on its fast path.
#[cfg(not(fast_constructor))]
fn ascii_string<'py>(py: Python<'py>, buf: &[u8]) -> PyResult<Bound<'py, PyString>> {
    PyString::from_bytes(py, buf)
}

fn string(value: &Bound<'_, PyAny>) -> PyResult<Str> {
    if value.is_instance_of::<PyString>() {
        value.extract()
    } else {
        let name = value.get_type().name()?;
        Err(PyTypeError::new_err(format!(
            "Object of type {name} is not JSON serializable"
        )))
    }
}

/// `None` for `None` and empty values, which `add_entry` omits.
fn truthy_str(value: Option<&Bound<'_, PyAny>>) -> PyResult<Option<Str>> {
    match value {
        Some(value) if value.is_truthy()? => string(value).map(Some),
        _ => Ok(None),
    }
}

fn number(value: &PyNumber) -> Number<&str> {
    match &value.0 {
        Number::Int(value) => Number::Int(*value),
        Number::Float(value) => Number::Float(*value),
        Number::BigInt(digits) => Number::BigInt(digits),
    }
}

fn serialization_py_err(error: impl Into<PyErr>) -> Error {
    Error::Io(io::Error::other(error.into()))
}

macro_rules! key {
    ($name:literal) => {
        concat!(", \"", $name, "\": ")
    };
}

macro_rules! entry_field {
    ($name:literal) => {
        concat!(",\n                \"", $name, "\": ").as_bytes()
    };
}

/// A single-line JSON object that serializes Python models without intermediate Rust collections.
struct Object<'b> {
    buf: &'b mut Vec<u8>,
    is_empty: bool,
}

impl<'b> Object<'b> {
    fn new(buf: &'b mut Vec<u8>) -> Self {
        buf.push(b'{');
        Object {
            buf,
            is_empty: true,
        }
    }

    fn key(&mut self, key: &str) -> &mut Vec<u8> {
        debug_assert!(key.starts_with(", \""), "not a `key!` literal: {key:?}");
        let key = if self.is_empty { &key[2..] } else { key };
        self.is_empty = false;
        self.buf.extend_from_slice(key.as_bytes());
        self.buf
    }

    fn str(&mut self, key: &str, value: &str) -> &mut Self {
        json::write_str(self.key(key), value);
        self
    }

    fn opt_str(&mut self, key: &str, value: Option<&str>) -> &mut Self {
        if let Some(value) = value {
            self.str(key, value);
        }
        self
    }

    fn opt_bool(&mut self, key: &str, value: Option<bool>) -> &mut Self {
        if let Some(value) = value {
            self.key(key)
                .extend_from_slice(if value { b"true" } else { b"false" });
        }
        self
    }

    fn number(&mut self, key: &str, value: &PyNumber) -> Result<&mut Self, Error> {
        json::write_number(self.key(key), &number(value))?;
        Ok(self)
    }

    fn list<T: models::Model>(
        &mut self,
        py: Python<'_>,
        key: &str,
        items: &models::List,
        mut write: impl FnMut(&mut Vec<u8>, &T) -> Result<(), Error>,
    ) -> Result<&mut Self, Error> {
        let buf = self.key(key);
        buf.push(b'[');
        for (idx, item) in items.0.bind(py).iter().enumerate() {
            if idx > 0 {
                buf.extend_from_slice(b", ");
            }
            let item = item.cast_into::<T>().map_err(serialization_py_err)?;
            let item = item.try_borrow().map_err(serialization_py_err)?;
            write(buf, &item)?;
        }
        buf.push(b']');
        Ok(self)
    }

    fn end(&mut self) {
        self.buf.push(b'}');
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "uses the uniform fallible list serializer callback"
)]
fn write_cookie(buf: &mut Vec<u8>, cookie: &models::Cookie) -> Result<(), Error> {
    Object::new(buf)
        .str(key!("name"), &cookie.name)
        .str(key!("value"), &cookie.value)
        .opt_str(key!("path"), cookie.path.as_deref())
        .opt_str(key!("domain"), cookie.domain.as_deref())
        .opt_str(key!("expires"), cookie.expires.as_deref())
        .opt_bool(key!("httpOnly"), cookie.httpOnly)
        .opt_bool(key!("secure"), cookie.secure)
        .opt_str(key!("comment"), cookie.comment.as_deref())
        .end();
    Ok(())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "uses the uniform fallible list serializer callback"
)]
fn write_record(buf: &mut Vec<u8>, record: &models::Record) -> Result<(), Error> {
    Object::new(buf)
        .str(key!("name"), &record.name)
        .str(key!("value"), &record.value)
        .opt_str(key!("comment"), record.comment.as_deref())
        .end();
    Ok(())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "uses the uniform fallible list serializer callback"
)]
fn write_post_parameter(buf: &mut Vec<u8>, param: &models::PostParameter) -> Result<(), Error> {
    Object::new(buf)
        .str(key!("name"), &param.name)
        .opt_str(key!("value"), param.value.as_deref())
        .opt_str(key!("fileName"), param.fileName.as_deref())
        .opt_str(key!("contentType"), param.contentType.as_deref())
        .opt_str(key!("comment"), param.comment.as_deref())
        .end();
    Ok(())
}

fn write_request(
    buf: &mut Vec<u8>,
    py: Python<'_>,
    request: &models::Request,
) -> Result<(), Error> {
    let mut object = Object::new(buf);
    object
        .str(key!("method"), &request.method)
        .str(key!("url"), &request.url)
        .str(key!("httpVersion"), &request.httpVersion);
    object.list::<models::Cookie>(py, key!("cookies"), &request.cookies, write_cookie)?;
    object.list::<models::Record>(py, key!("headers"), &request.headers, write_record)?;
    object.list::<models::Record>(py, key!("queryString"), &request.queryString, write_record)?;
    object
        .number(key!("headersSize"), &request.headersSize)?
        .number(key!("bodySize"), &request.bodySize)?;
    if let Some(post_data) = &request.postData {
        let post_data = post_data
            .bind(py)
            .try_borrow()
            .map_err(serialization_py_err)?;
        let mut inner = Object::new(object.key(key!("postData")));
        inner.str(key!("mimeType"), &post_data.mimeType);
        if let Some(params) = &post_data.params {
            inner.list::<models::PostParameter>(
                py,
                key!("params"),
                params,
                write_post_parameter,
            )?;
        }
        inner
            .opt_str(key!("text"), post_data.text.as_deref())
            .opt_str(key!("comment"), post_data.comment.as_deref())
            .end();
    }
    object
        .opt_str(key!("comment"), request.comment.as_deref())
        .end();
    Ok(())
}

fn write_response(
    buf: &mut Vec<u8>,
    py: Python<'_>,
    response: &models::Response,
) -> Result<(), Error> {
    let mut object = Object::new(buf);
    object
        .number(key!("status"), &response.status)?
        .str(key!("statusText"), &response.statusText)
        .str(key!("httpVersion"), &response.httpVersion);
    object.list::<models::Cookie>(py, key!("cookies"), &response.cookies, write_cookie)?;
    object.list::<models::Record>(py, key!("headers"), &response.headers, write_record)?;
    let content = response
        .content
        .bind(py)
        .try_borrow()
        .map_err(serialization_py_err)?;
    let mut inner = Object::new(object.key(key!("content")));
    inner.number(key!("size"), &content.size)?;
    if let Some(compression) = &content.compression {
        inner.number(key!("compression"), compression)?;
    }
    inner
        .str(key!("mimeType"), &content.mimeType)
        .opt_str(key!("text"), content.text.as_deref())
        .opt_str(key!("encoding"), content.encoding.as_deref())
        .opt_str(key!("comment"), content.comment.as_deref())
        .end();
    object
        .str(key!("redirectURL"), &response.redirectURL)
        .number(key!("headersSize"), &response.headersSize)?
        .number(key!("bodySize"), &response.bodySize)?
        .opt_str(key!("comment"), response.comment.as_deref())
        .end();
    Ok(())
}

fn write_timings(buf: &mut Vec<u8>, timings: &models::Timings) -> Result<(), Error> {
    Object::new(buf)
        .number(key!("send"), &timings.send)?
        .number(key!("wait"), &timings.wait)?
        .number(key!("receive"), &timings.receive)?
        .number(key!("blocked"), &timings.blocked)?
        .number(key!("dns"), &timings.dns)?
        .number(key!("connect"), &timings.connect)?
        .number(key!("ssl"), &timings.ssl)?
        .opt_str(key!("comment"), timings.comment.as_deref())
        .end();
    Ok(())
}

fn write_cache_entry(buf: &mut Vec<u8>, entry: &models::CacheEntry) -> Result<(), Error> {
    Object::new(buf)
        .str(key!("expires"), &entry.expires)
        .str(key!("lastAccess"), &entry.lastAccess)
        .str(key!("eTag"), &entry.eTag)
        .number(key!("hitCount"), &entry.hitCount)?
        .opt_str(key!("comment"), entry.comment.as_deref())
        .end();
    Ok(())
}

fn write_cache(buf: &mut Vec<u8>, py: Python<'_>, cache: &models::Cache) -> Result<(), Error> {
    let mut object = Object::new(buf);
    for (key, entry) in [
        (key!("beforeRequest"), &cache.beforeRequest),
        (key!("afterRequest"), &cache.afterRequest),
    ] {
        if let Some(entry) = entry {
            let entry = entry.bind(py).try_borrow().map_err(serialization_py_err)?;
            write_cache_entry(object.key(key), &entry)?;
        }
    }
    object
        .opt_str(key!("comment"), cache.comment.as_deref())
        .end();
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the HAR entry fields"
)]
fn write_entry(
    buf: &mut Vec<u8>,
    py: Python<'_>,
    is_first: bool,
    started_date_time: &str,
    time: &PyNumber,
    request: &Bound<'_, models::Request>,
    response: &Bound<'_, models::Response>,
    timings: &Bound<'_, models::Timings>,
    cache: Option<&Bound<'_, models::Cache>>,
    server_ip_address: Option<&str>,
    connection: Option<&str>,
    comment: Option<&str>,
) -> Result<(), Error> {
    buf.extend_from_slice(if is_first { b"\n" } else { b",\n" });
    buf.extend_from_slice(b"            {\n                \"startedDateTime\": ");
    json::write_str(buf, started_date_time);
    buf.extend_from_slice(entry_field!("time"));
    json::write_number(buf, &number(time))?;
    buf.extend_from_slice(entry_field!("request"));
    let request = request.try_borrow().map_err(serialization_py_err)?;
    write_request(buf, py, &request)?;
    buf.extend_from_slice(entry_field!("response"));
    let response = response.try_borrow().map_err(serialization_py_err)?;
    write_response(buf, py, &response)?;
    buf.extend_from_slice(entry_field!("timings"));
    let timings = timings.try_borrow().map_err(serialization_py_err)?;
    write_timings(buf, &timings)?;
    buf.extend_from_slice(entry_field!("cache"));
    if let Some(cache) = cache {
        let cache = cache.try_borrow().map_err(serialization_py_err)?;
        write_cache(buf, py, &cache)?;
    } else {
        buf.extend_from_slice(b"{}");
    }
    for (key, value) in [
        (entry_field!("serverIPAddress"), server_ip_address),
        (entry_field!("connection"), connection),
        (entry_field!("comment"), comment),
    ] {
        if let Some(value) = value {
            buf.extend_from_slice(key);
            json::write_str(buf, value);
        }
    }
    buf.extend_from_slice(b"\n            }");
    Ok(())
}

/// Name, version and comment of a `Creator` or `Browser`; the header omits empty comments.
fn software(value: &Bound<'_, PyAny>) -> PyResult<Creator<Str>> {
    let py = value.py();
    let copy = |name: &Str, version: &Str, comment: &Option<Str>| {
        (
            name.clone_ref(py),
            version.clone_ref(py),
            comment.as_ref().map(|comment| comment.clone_ref(py)),
        )
    };
    let (name, version, comment) = if let Ok(creator) = value.cast::<models::Creator>() {
        let creator = creator.try_borrow()?;
        copy(&creator.name, &creator.version, &creator.comment)
    } else {
        let browser = value.cast::<models::Browser>()?.try_borrow()?;
        copy(&browser.name, &browser.version, &browser.comment)
    };
    Ok(Creator {
        name,
        version,
        comment: comment.filter(|comment| !comment.is_empty()),
    })
}

#[pyclass(module = "harfile", subclass)]
struct HarFile {
    fd: Py<PyAny>,
    creator: Option<Py<PyAny>>,
    browser: Option<Py<PyAny>>,
    comment: Option<Py<PyAny>>,
    /// `Some` once the log header is written.
    writer: Option<HarWriter<FileWriter>>,
    is_managed_fd: bool,
    #[pyo3(get)]
    closed: bool,
}

impl HarFile {
    /// The writer, writing the log header first if this is the first call.
    fn writer(&mut self, py: Python<'_>) -> PyResult<&mut HarWriter<FileWriter>> {
        let writer = self.writer.take().map_or_else(|| self.start(py), Ok)?;
        Ok(self.writer.insert(writer))
    }

    /// Writes the log header from the creator and browser as they are at this call, not at `open`.
    fn start(&self, py: Python<'_>) -> PyResult<HarWriter<FileWriter>> {
        let software_of = |value: &Option<Py<PyAny>>| {
            value
                .as_ref()
                .map(|value| software(value.bind(py)))
                .transpose()
        };
        let creator = software_of(&self.creator)?;
        let browser = software_of(&self.browser)?;
        let comment = truthy_str(self.comment.as_ref().map(|value| value.bind(py)))?;
        let creator = creator.as_ref().map_or(
            Creator {
                name: "harfile",
                version: env!("CARGO_PKG_VERSION"),
                comment: None,
            },
            as_str_creator,
        );
        let browser = browser.as_ref().map_or(
            Creator {
                name: "",
                version: "",
                comment: None,
            },
            as_str_creator,
        );
        HarWriter::new(
            FileWriter {
                fd: self.fd.clone_ref(py),
                binary: self.is_managed_fd,
            },
            &creator,
            &browser,
            comment.as_deref(),
        )
        .map_err(io_into_py_err)
    }

    fn close_fd(&self, py: Python<'_>) -> PyResult<()> {
        if self.is_managed_fd {
            self.fd.bind(py).call_method0(intern!(py, "close"))?;
        }
        Ok(())
    }
}

fn as_str_creator(creator: &Creator<Str>) -> Creator<&str> {
    Creator {
        name: &creator.name,
        version: &creator.version,
        comment: creator.comment.as_deref(),
    }
}

#[pymethods]
impl HarFile {
    #[new]
    #[pyo3(signature = (fd, *, creator = None, browser = None, comment = None))]
    fn new(
        fd: Py<PyAny>,
        creator: Option<Py<PyAny>>,
        browser: Option<Py<PyAny>>,
        comment: Option<Py<PyAny>>,
    ) -> Self {
        HarFile {
            fd,
            creator,
            browser,
            comment,
            writer: None,
            is_managed_fd: false,
            closed: false,
        }
    }

    /// Open a HAR file for writing.
    #[classmethod]
    #[pyo3(signature = (name_or_fd, *, creator = None, browser = None, comment = None))]
    fn open<'py>(
        cls: &Bound<'py, PyType>,
        name_or_fd: Bound<'py, PyAny>,
        creator: Option<Bound<'py, PyAny>>,
        browser: Option<Bound<'py, PyAny>>,
        comment: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = cls.py();
        let is_managed = name_or_fd.is_instance_of::<PyString>()
            || name_or_fd.is_instance(PATH_LIKE.import(py, "os", "PathLike")?)?;
        let fd = if is_managed {
            // Look `open` up on each call, so code that patches `builtins.open` takes effect.
            builtins(py)?
                .getattr(intern!(py, "open"))?
                .call1((name_or_fd, "wb"))?
        } else {
            name_or_fd
        };
        let kwargs = PyDict::new(py);
        kwargs.set_item("fd", fd)?;
        kwargs.set_item("creator", creator)?;
        kwargs.set_item("browser", browser)?;
        kwargs.set_item("comment", comment)?;
        let instance = cls.call((), Some(&kwargs))?;
        instance.cast::<HarFile>()?.try_borrow_mut()?.is_managed_fd = is_managed;
        Ok(instance)
    }

    /// Close the HAR file.
    fn close(&mut self, py: Python<'_>) -> PyResult<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let written = self
            .writer
            .take()
            .map_or_else(|| self.start(py), Ok)
            .and_then(|writer| writer.finish().map(drop).map_err(io_into_py_err));
        // Close the file even if the last write failed. A close error takes precedence, as in a `finally` block.
        self.close_fd(py).and(written)
    }

    fn flush(&self, py: Python<'_>) -> PyResult<()> {
        self.fd.bind(py).call_method0(intern!(py, "flush"))?;
        Ok(())
    }

    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    #[pyo3(signature = (exc_type, _exc_value, _traceback))]
    fn __exit__(
        &mut self,
        py: Python<'_>,
        exc_type: Option<&Bound<'_, PyAny>>,
        _exc_value: Option<&Bound<'_, PyAny>>,
        _traceback: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        // A log with entries gets its closing brackets, so it keeps the entries written before the error.
        if exc_type.is_none() || self.writer.is_some() {
            self.close(py)?;
        } else {
            self.close_fd(py)?;
        }
        self.closed = true;
        Ok(())
    }

    /// Add an HTTP request to the HAR file.
    #[pyo3(signature = (
        *,
        startedDateTime,
        time,
        request,
        response,
        timings,
        cache = None,
        serverIPAddress = None,
        connection = None,
        comment = None,
    ))]
    #[expect(
        non_snake_case,
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "keyword names are the HAR field names; PyO3 extracts `time` by value"
    )]
    fn add_entry<'py>(
        &mut self,
        py: Python<'py>,
        startedDateTime: &Bound<'py, PyAny>,
        time: PyNumber,
        request: &Bound<'py, models::Request>,
        response: &Bound<'py, models::Response>,
        timings: &Bound<'py, models::Timings>,
        cache: Option<&Bound<'py, models::Cache>>,
        serverIPAddress: Option<&Bound<'py, PyAny>>,
        connection: Option<&Bound<'py, PyAny>>,
        comment: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<()> {
        if self.closed {
            return Err(PyValueError::new_err("I/O operation on closed file."));
        }
        self.writer(py)?;
        let started_date_time = started_date_time(py, startedDateTime)?;
        let server_ip_address = truthy_str(serverIPAddress)?;
        let connection = truthy_str(connection)?;
        let comment = truthy_str(comment)?;
        self.writer(py)?
            .add_entry_with(|buf, is_first| {
                write_entry(
                    buf,
                    py,
                    is_first,
                    started_date_time.as_str(),
                    &time,
                    request,
                    response,
                    timings,
                    cache,
                    server_ip_address.as_deref(),
                    connection.as_deref(),
                    comment.as_deref(),
                )
            })
            .map_err(into_py_err)
    }
}

/// Adds a model class to the module, with the vectorcall constructor where the build allows it.
fn add_model<T: models::Model>(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<T>()?;
    #[cfg(fast_constructor)]
    models::install_vectorcall::<T>(module.py())?;
    Ok(())
}

/// `startedDateTime` as passed, or formatted from a `datetime`.
enum StartedDateTime {
    Formatted(String),
    Passed(Str),
}

impl StartedDateTime {
    fn as_str(&self) -> &str {
        match self {
            Self::Formatted(value) => value,
            Self::Passed(value) => value,
        }
    }
}

fn started_date_time(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<StartedDateTime> {
    // A subclass may override `isoformat`, so only `datetime` itself is formatted here.
    if let Ok(datetime) = value.cast_exact::<PyDateTime>()
        && let Some(tzinfo) = datetime.get_tzinfo()
    {
        let offset = if tzinfo.is(PyTzInfo::utc(py)?) {
            Some(0)
        } else {
            datetime
                .call_method0(intern!(py, "utcoffset"))?
                .cast_into::<PyDelta>()
                .ok()
                .map(|delta| {
                    (i64::from(delta.get_days()) * 86_400 + i64::from(delta.get_seconds()))
                        * 1_000_000
                        + i64::from(delta.get_microseconds())
                })
        };
        if let Some(offset) = offset {
            return Ok(StartedDateTime::Formatted(isoformat(datetime, offset)));
        }
    }
    if value.is_instance(DATETIME.import(py, "datetime", "datetime")?)? {
        let mut value = value.clone();
        if value.getattr(intern!(py, "tzinfo"))?.is_none() {
            value = value.call_method0(intern!(py, "astimezone"))?;
        }
        Ok(StartedDateTime::Passed(
            value.call_method0(intern!(py, "isoformat"))?.extract()?,
        ))
    } else {
        string(value).map(StartedDateTime::Passed)
    }
}

/// Formats an aware `datetime` with its UTC offset in microseconds, like `datetime.isoformat`.
fn isoformat(datetime: &Bound<'_, PyDateTime>, offset: i64) -> String {
    let mut out = String::with_capacity(32);
    push_digits(&mut out, datetime.get_year().unsigned_abs().into(), 4);
    out.push('-');
    push_digits(&mut out, datetime.get_month().into(), 2);
    out.push('-');
    push_digits(&mut out, datetime.get_day().into(), 2);
    out.push('T');
    push_time(
        &mut out,
        u64::from(datetime.get_hour()),
        u64::from(datetime.get_minute()),
        u64::from(datetime.get_second()),
        datetime.get_microsecond().into(),
        false,
    );
    out.push(if offset < 0 { '-' } else { '+' });
    let offset = offset.unsigned_abs();
    let seconds = offset / 1_000_000;
    push_time(
        &mut out,
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        offset % 1_000_000,
        true,
    );
    out
}

/// Writes `HH:MM:SS[.ffffff]`; an offset also omits zero seconds.
fn push_time(
    out: &mut String,
    hour: u64,
    minute: u64,
    second: u64,
    microsecond: u64,
    offset: bool,
) {
    push_digits(out, hour, 2);
    out.push(':');
    push_digits(out, minute, 2);
    if offset && second == 0 && microsecond == 0 {
        return;
    }
    out.push(':');
    push_digits(out, second, 2);
    if microsecond != 0 {
        out.push('.');
        push_digits(out, microsecond, 6);
    }
}

/// Writes `value` zero-padded to `width` digits.
fn push_digits(out: &mut String, value: u64, width: u32) {
    let mut divisor = 10_u64.pow(width - 1);
    while divisor > 0 {
        out.push(char::from(
            b'0' + u8::try_from(value / divisor % 10).expect("a digit"),
        ));
        divisor /= 10;
    }
}

fn builtins(py: Python<'_>) -> PyResult<&Bound<'_, PyModule>> {
    BUILTINS
        .get_or_try_init(py, || py.import("builtins").map(Bound::unbind))
        .map(|module| module.bind(py))
}

#[pymodule(name = "_harfile")]
fn harfile_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    // PyPy imports `datetime` the first time a `datetime` object reaches an extension: make that happen here.
    DATETIME
        .import(py, "datetime", "datetime")?
        .call1((2000, 1, 1))?;
    // Formatting `startedDateTime` checks these types: resolve them here, as the stable ABI does on first use.
    PyTzInfo::utc(py)?;
    PyDateTime::type_object(py);
    PyDelta::type_object(py);
    PATH_LIKE.import(py, "os", "PathLike")?;
    builtins(py)?;
    m.add_class::<HarFile>()?;
    add_model::<models::Creator>(m)?;
    add_model::<models::Browser>(m)?;
    add_model::<models::Cache>(m)?;
    add_model::<models::CacheEntry>(m)?;
    add_model::<models::Request>(m)?;
    add_model::<models::Cookie>(m)?;
    add_model::<models::Record>(m)?;
    add_model::<models::PostData>(m)?;
    add_model::<models::PostParameter>(m)?;
    add_model::<models::Content>(m)?;
    add_model::<models::Response>(m)?;
    add_model::<models::Timings>(m)?;
    m.add("HAR_VERSION", HAR_VERSION)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
