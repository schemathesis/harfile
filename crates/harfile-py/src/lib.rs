//! Python bindings for the `harfile` crate.
use std::io;
#[cfg(fast_constructor)]
use std::ptr;

#[cfg(fast_constructor)]
use pyo3::ffi;

use harfile::{
    Cache, CacheEntry, Content, Cookie, Creator, Entry, HAR_VERSION, HarWriter, Number, PostData,
    PostParameter, Record, Request, Response, Timings,
};
use pyo3::{
    PyClass, PyTypeInfo,
    exceptions::{PyTypeError, PyValueError},
    intern,
    prelude::*,
    sync::PyOnceLock,
    types::{
        PyBytes, PyDateAccess, PyDateTime, PyDelta, PyDeltaAccess, PyDict, PyList, PyString,
        PyTimeAccess, PyType, PyTzInfo, PyTzInfoAccess,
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
            self.fd
                .bind(py)
                .call_method1(intern!(py, "write"), (chunk,))?;
            Ok(buf.len())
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

fn borrow_all<'py, T: PyClass>(list: &Bound<'py, PyList>) -> PyResult<Vec<PyRef<'py, T>>> {
    list.iter()
        .map(|item| Ok(item.cast_into::<T>()?.try_borrow()?))
        .collect()
}

fn borrow_list<'py, T: PyClass>(
    py: Python<'py>,
    list: &models::List,
) -> PyResult<Vec<PyRef<'py, T>>> {
    borrow_all(list.0.bind(py))
}

fn number(value: &PyNumber) -> Number<&str> {
    match &value.0 {
        Number::Int(value) => Number::Int(*value),
        Number::Float(value) => Number::Float(*value),
        Number::BigInt(digits) => Number::BigInt(digits),
    }
}

fn cookie(cookie: &models::Cookie) -> Cookie<&str> {
    Cookie {
        name: &cookie.name,
        value: &cookie.value,
        path: cookie.path.as_deref(),
        domain: cookie.domain.as_deref(),
        expires: cookie.expires.as_deref(),
        http_only: cookie.httpOnly,
        secure: cookie.secure,
        comment: cookie.comment.as_deref(),
    }
}

fn record(record: &models::Record) -> Record<&str> {
    Record {
        name: &record.name,
        value: &record.value,
        comment: record.comment.as_deref(),
    }
}

fn post_parameter(param: &models::PostParameter) -> PostParameter<&str> {
    PostParameter {
        name: &param.name,
        value: param.value.as_deref(),
        file_name: param.fileName.as_deref(),
        content_type: param.contentType.as_deref(),
        comment: param.comment.as_deref(),
    }
}

fn cache_entry(entry: &models::CacheEntry) -> CacheEntry<&str> {
    CacheEntry {
        expires: &entry.expires,
        last_access: &entry.lastAccess,
        e_tag: &entry.eTag,
        hit_count: number(&entry.hitCount),
        comment: entry.comment.as_deref(),
    }
}

fn timings(timings: &models::Timings) -> Timings<&str> {
    Timings {
        send: number(&timings.send),
        wait: number(&timings.wait),
        receive: number(&timings.receive),
        blocked: number(&timings.blocked),
        dns: number(&timings.dns),
        connect: number(&timings.connect),
        ssl: number(&timings.ssl),
        comment: timings.comment.as_deref(),
    }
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

        // Borrow every model first; the Rust entry below borrows their strings.
        let request = request.try_borrow()?;
        let request_cookies = borrow_list::<models::Cookie>(py, &request.cookies)?;
        let request_headers = borrow_list::<models::Record>(py, &request.headers)?;
        let query_string = borrow_list::<models::Record>(py, &request.queryString)?;
        let post_data = request
            .postData
            .as_ref()
            .map(|data| data.bind(py).try_borrow())
            .transpose()?;
        let post_params = post_data
            .as_ref()
            .and_then(|data| data.params.as_ref())
            .map(|params| borrow_list::<models::PostParameter>(py, params))
            .transpose()?;
        let response = response.try_borrow()?;
        let response_cookies = borrow_list::<models::Cookie>(py, &response.cookies)?;
        let response_headers = borrow_list::<models::Record>(py, &response.headers)?;
        let content = response.content.bind(py).try_borrow()?;
        let timings = timings.try_borrow()?;
        let cache = cache.map(Bound::try_borrow).transpose()?;
        let before_request = cache
            .as_ref()
            .and_then(|cache| cache.beforeRequest.as_ref())
            .map(|entry| entry.bind(py).try_borrow())
            .transpose()?;
        let after_request = cache
            .as_ref()
            .and_then(|cache| cache.afterRequest.as_ref())
            .map(|entry| entry.bind(py).try_borrow())
            .transpose()?;

        let entry: Entry<&str> = Entry {
            started_date_time: started_date_time.as_str(),
            time: number(&time),
            request: Request {
                method: &request.method,
                url: &request.url,
                http_version: &request.httpVersion,
                cookies: request_cookies.iter().map(|value| cookie(value)).collect(),
                headers: request_headers.iter().map(|value| record(value)).collect(),
                query_string: query_string.iter().map(|value| record(value)).collect(),
                post_data: post_data.as_ref().map(|data| PostData {
                    mime_type: &*data.mimeType,
                    params: post_params
                        .as_ref()
                        .map(|params| params.iter().map(|value| post_parameter(value)).collect()),
                    text: data.text.as_deref(),
                    comment: data.comment.as_deref(),
                }),
                headers_size: number(&request.headersSize),
                body_size: number(&request.bodySize),
                comment: request.comment.as_deref(),
            },
            response: Response {
                status: number(&response.status),
                status_text: &response.statusText,
                http_version: &response.httpVersion,
                cookies: response_cookies.iter().map(|value| cookie(value)).collect(),
                headers: response_headers.iter().map(|value| record(value)).collect(),
                content: Content {
                    size: number(&content.size),
                    compression: content.compression.as_ref().map(number),
                    mime_type: &content.mimeType,
                    text: content.text.as_deref(),
                    encoding: content.encoding.as_deref(),
                    comment: content.comment.as_deref(),
                },
                redirect_url: &response.redirectURL,
                headers_size: number(&response.headersSize),
                body_size: number(&response.bodySize),
                comment: response.comment.as_deref(),
            },
            timings: self::timings(&timings),
            cache: cache.as_ref().map(|cache| Cache {
                before_request: before_request.as_deref().map(cache_entry),
                after_request: after_request.as_deref().map(cache_entry),
                comment: cache.comment.as_deref(),
            }),
            server_ip_address: server_ip_address.as_deref(),
            connection: connection.as_deref(),
            comment: comment.as_deref(),
        };
        self.writer(py)?.add_entry(&entry).map_err(into_py_err)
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
