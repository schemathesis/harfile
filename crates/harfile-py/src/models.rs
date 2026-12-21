//! HAR models as Python classes.
//!
//! Fields are validated and converted once, when set, so `add_entry` reads them without calling into Python.
//!
//! Calling a class goes through CPython's `type_call`, which packs keyword arguments into a new dict that PyO3
//! then searches by name. Version-specific CPython builds skip that: each class gets a `tp_vectorcall` that forwards
//! the arguments as they are to `_new`, a `METH_FASTCALL` constructor with the same signature. `tp_vectorcall` is not
//! inherited, so subclasses keep the regular `__new__` and `__init__` protocol. Stable ABI builds cannot set the slot,
//! and PyPy does not use it.
use harfile::Number;
use pyo3::{
    Borrowed, IntoPyObjectExt,
    exceptions::PyTypeError,
    intern,
    prelude::*,
    pybacked::PyBackedStr,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};
#[cfg(fast_constructor)]
use pyo3::{PyTypeInfo, ffi};
#[cfg(fast_constructor)]
use std::sync::atomic::{AtomicPtr, Ordering};

pub(crate) type Str = PyBackedStr;

/// An `int | float` field.
pub(crate) struct PyNumber(pub(crate) Number<Str>);

impl FromPyObject<'_, '_> for PyNumber {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        if value.is_instance_of::<PyFloat>() {
            Ok(PyNumber(Number::Float(value.extract()?)))
        } else if value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyBool>() {
            if let Ok(value) = value.extract::<i64>() {
                Ok(PyNumber(Number::Int(value)))
            } else {
                let py = value.py();
                // `int.__repr__` writes `int` subclasses (e.g. `IntEnum`) as digits, like `json`.
                let digits = py
                    .get_type::<PyInt>()
                    .call_method1(intern!(py, "__repr__"), (value,))?;
                Ok(PyNumber(Number::BigInt(digits.extract()?)))
            }
        } else {
            let name = value.get_type().name()?;
            Err(PyTypeError::new_err(format!(
                "expected int or float, got {name}"
            )))
        }
    }
}

impl<'py> IntoPyObject<'py> for &PyNumber {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, py: Python<'py>) -> PyResult<Self::Output> {
        match &self.0 {
            Number::Int(value) => value.into_bound_py_any(py),
            Number::Float(value) => value.into_bound_py_any(py),
            Number::BigInt(digits) => py.get_type::<PyInt>().call1((digits,)),
        }
    }
}

/// A list field: takes any iterable and stores it as a list. A list argument is stored as is, so later mutations show.
pub(crate) struct List(pub(crate) Py<PyList>);

impl List {
    fn empty() -> Self {
        Python::attach(|py| List(PyList::empty(py).unbind()))
    }
}

impl FromPyObject<'_, '_> for List {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        match value.cast::<PyList>() {
            Ok(list) => Ok(List(list.to_owned().unbind())),
            Err(_) => Ok(List(
                PyList::new(value.py(), value.try_iter()?.collect::<PyResult<Vec<_>>>()?)?.unbind(),
            )),
        }
    }
}

impl<'py> IntoPyObject<'py> for &List {
    type Target = PyList;
    type Output = Bound<'py, PyList>;
    type Error = std::convert::Infallible;

    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        Ok(self.0.bind(py).clone())
    }
}

fn empty_str() -> Str {
    Python::attach(|py| {
        // INFALLIBLE: an empty `str` is valid UTF-8.
        Str::try_from(PyString::new(py, "")).expect("empty string is UTF-8")
    })
}

/// The type a field takes as an argument: the field type `T`, or `A` for a field declared `name: T as A`.
pub(crate) trait Argument {
    type Type;
}

impl<T> Argument for (T,) {
    type Type = T;
}

impl<T, A> Argument for (T, A) {
    type Type = A;
}

/// A field whose default is a new Python object, made when its `Option` argument is `None`.
trait NewDefault: Sized {
    fn new_default(py: Python<'_>) -> PyResult<Self>;
}

impl NewDefault for Py<Content> {
    fn new_default(py: Python<'_>) -> PyResult<Self> {
        Py::new(
            py,
            Content {
                size: PyNumber(Number::Int(0)),
                compression: None,
                mimeType: empty_str(),
                text: None,
                encoding: None,
                comment: None,
            },
        )
    }
}

/// The field value from its argument: as is, or the [`NewDefault`] for a `None` argument of a `T as A` field.
macro_rules! field_value {
    ($py:ident, $field:ident) => {
        $field
    };
    ($py:ident, $field:ident, $arg:ty) => {
        match $field {
            Some(value) => value,
            None => NewDefault::new_default($py)?,
        }
    };
}

/// A model class, ready to add to the module.
#[cfg(fast_constructor)]
pub(crate) trait Model: pyo3::PyClass + FastConstructor {}

/// A model class, ready to add to the module.
#[cfg(not(fast_constructor))]
pub(crate) trait Model: pyo3::PyClass {}

macro_rules! model {
    ($(#[$meta:meta])* $name:ident { $($field:ident : $ty:ty $(as $arg:ty)? $(= $default:expr)?),* $(,)? }) => {
        $(#[$meta])*
        #[pyclass(module = "harfile", subclass)]
        // `#[allow]`, not `#[expect]`, in this macro: the lints fire only for some models (camelCase field names,
        // many arguments), and `#[expect]` fails on the others.
        #[allow(non_snake_case, reason = "field names are the HAR keys")]
        pub(crate) struct $name {
            $(#[pyo3(get, set)] pub(crate) $field: $ty,)*
        }

        impl $name {
            const FIELDS: &[&str] = &[$(stringify!($field)),*];

            fn values<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyAny>>> {
                Ok(vec![$((&self.$field).into_bound_py_any(py)?),*])
            }
        }

        impl Model for $name {}

        #[cfg(fast_constructor)]
        impl FastConstructor for $name {
            fn constructor() -> &'static AtomicPtr<ffi::PyObject> {
                static CONSTRUCTOR: AtomicPtr<ffi::PyObject> = AtomicPtr::new(std::ptr::null_mut());
                &CONSTRUCTOR
            }
        }

        #[pymethods]
        impl $name {
            #[new]
            #[pyo3(signature = ($($field $(= $default)?),*))]
            #[allow(
                non_snake_case,
                unused_variables,
                clippy::too_many_arguments,
                reason = "arguments are the HAR keys; `py` is used by fields with a `NewDefault`"
            )]
            fn new(py: Python<'_>, $($field: <($ty, $($arg)?) as Argument>::Type),*) -> PyResult<Self> {
                Ok($name { $($field: field_value!(py, $field $(, $arg)?)),* })
            }

            /// The constructor `tp_vectorcall` forwards to.
            #[cfg(fast_constructor)]
            #[staticmethod]
            #[pyo3(name = "_new", signature = ($($field $(= $default)?),*))]
            #[allow(non_snake_case, clippy::too_many_arguments, reason = "arguments are the HAR keys")]
            fn fast_new(py: Python<'_>, $($field: <($ty, $($arg)?) as Argument>::Type),*) -> PyResult<Self> {
                Self::new(py, $($field),*)
            }

            #[classattr]
            fn __match_args__(py: Python<'_>) -> PyResult<Py<PyTuple>> {
                Ok(PyTuple::new(py, Self::FIELDS)?.unbind())
            }

            fn __repr__(slf: &Bound<'_, Self>) -> PyResult<String> {
                repr(slf.as_any(), Self::FIELDS, slf.try_borrow()?.values(slf.py())?)
            }

            fn __eq__(slf: &Bound<'_, Self>, other: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
                let py = slf.py();
                if !other.get_type().is(slf.get_type()) {
                    return Ok(py.NotImplemented());
                }
                let other = other.cast::<Self>()?;
                let equal = PyTuple::new(py, slf.try_borrow()?.values(py)?)?.eq(PyTuple::new(py, other.try_borrow()?.values(py)?)?)?;
                equal.into_py_any(py)
            }

            fn __reduce__<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyTuple>> {
                let py = slf.py();
                PyTuple::new(py, [slf.get_type().into_any(), PyTuple::new(py, slf.try_borrow()?.values(py)?)?.into_any()])
            }

            /// The HAR JSON object: fields that are `None` are left out.
            fn asdict<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyDict>> {
                asdict(slf.py(), Self::FIELDS, slf.try_borrow()?.values(slf.py())?)
            }
        }
    };
}

/// A model class with a `_new` constructor for `tp_vectorcall` to forward to.
#[cfg(fast_constructor)]
pub(crate) trait FastConstructor: PyTypeInfo {
    /// `_new`, stored by [`install_vectorcall`].
    fn constructor() -> &'static AtomicPtr<ffi::PyObject>;

    /// `tp_vectorcall` of the class: calls `_new` without the kwargs dict that `type_call` would build.
    unsafe extern "C" fn vectorcall(
        _callable: *mut ffi::PyObject,
        args: *const *mut ffi::PyObject,
        nargsf: usize,
        kwnames: *mut ffi::PyObject,
    ) -> *mut ffi::PyObject {
        // SAFETY: `install_vectorcall` stores a strong reference to `_new` before it sets this slot, and CPython
        // passes `args`, `nargsf` and `kwnames` that satisfy the vectorcall protocol, so forwarding them is valid.
        unsafe {
            ffi::PyObject_Vectorcall(
                Self::constructor().load(Ordering::Acquire),
                args,
                nargsf,
                kwnames,
            )
        }
    }
}

/// Points `T`'s `tp_vectorcall` at [`FastConstructor::vectorcall`]. Call once, at module initialization.
#[cfg(fast_constructor)]
pub(crate) fn install_vectorcall<T: FastConstructor>(py: Python<'_>) -> PyResult<()> {
    let class = py.get_type::<T>();
    let constructor = class.getattr(intern!(py, "_new"))?;
    // Leaked on purpose: the class, and so its `_new`, lives as long as the process.
    T::constructor().store(constructor.into_ptr(), Ordering::Release);
    // SAFETY: `class` is a live, ready type object; setting `tp_vectorcall` before the class is first called and
    // telling CPython the type changed is how extension types opt into vectorcall construction.
    unsafe {
        (*class.as_type_ptr()).tp_vectorcall = Some(T::vectorcall);
        ffi::PyType_Modified(class.as_type_ptr());
    }
    Ok(())
}

fn repr(
    slf: &Bound<'_, PyAny>,
    fields: &[&str],
    values: Vec<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let mut out = slf.get_type().qualname()?.to_string();
    out.push('(');
    for (idx, (field, value)) in fields.iter().zip(values).enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(field);
        out.push('=');
        out.push_str(&value.repr()?.to_cow()?);
    }
    out.push(')');
    Ok(out)
}

fn asdict<'py>(
    py: Python<'py>,
    fields: &[&str],
    values: Vec<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let asdict_name = intern!(py, "asdict");
    let data = PyDict::new(py);
    for (field, value) in fields.iter().zip(values) {
        if value.is_none() {
            continue;
        }
        if let Ok(list) = value.cast::<PyList>() {
            let items = list
                .iter()
                .map(|item| item.call_method0(asdict_name))
                .collect::<PyResult<Vec<_>>>()?;
            data.set_item(field, items)?;
        } else if value.hasattr(asdict_name)? {
            data.set_item(field, value.call_method0(asdict_name)?)?;
        } else {
            data.set_item(field, value)?;
        }
    }
    Ok(data)
}

model!(
    /// The application that created the log.
    Creator { name: Str, version: Str, comment: Option<Str> = None }
);

model!(
    /// The browser that created the log.
    Browser { name: Str, version: Str, comment: Option<Str> = None }
);

model!(
    /// Info about a request coming from browser cache.
    Cache {
        beforeRequest: Option<Py<CacheEntry>> = None,
        afterRequest: Option<Py<CacheEntry>> = None,
        comment: Option<Str> = None,
    }
);

model!(CacheEntry { expires: Str, lastAccess: Str, eTag: Str, hitCount: PyNumber, comment: Option<Str> = None });

model!(Request {
    method: Str,
    url: Str,
    httpVersion: Str,
    cookies: List = List::empty(),
    headers: List = List::empty(),
    queryString: List = List::empty(),
    postData: Option<Py<PostData>> = None,
    headersSize: PyNumber = PyNumber(Number::Int(-1)),
    bodySize: PyNumber = PyNumber(Number::Int(-1)),
    comment: Option<Str> = None,
});

model!(Cookie {
    name: Str,
    value: Str,
    path: Option<Str> = None,
    domain: Option<Str> = None,
    expires: Option<Str> = None,
    httpOnly: Option<bool> = None,
    secure: Option<bool> = None,
    comment: Option<Str> = None,
});

model!(
    /// A name-value pair: a header or a query string parameter.
    Record { name: Str, value: Str, comment: Option<Str> = None }
);

model!(PostData { mimeType: Str, params: Option<List> = None, text: Option<Str> = None, comment: Option<Str> = None });

model!(PostParameter {
    name: Str,
    value: Option<Str> = None,
    fileName: Option<Str> = None,
    contentType: Option<Str> = None,
    comment: Option<Str> = None,
});

model!(Content {
    size: PyNumber = PyNumber(Number::Int(0)),
    compression: Option<PyNumber> = None,
    mimeType: Str = empty_str(),
    text: Option<Str> = None,
    encoding: Option<Str> = None,
    comment: Option<Str> = None,
});

model!(Response {
    status: PyNumber,
    statusText: Str,
    httpVersion: Str,
    cookies: List = List::empty(),
    headers: List = List::empty(),
    content: Py<Content> as Option<Py<Content>> = None,
    redirectURL: Str = empty_str(),
    headersSize: PyNumber = PyNumber(Number::Int(-1)),
    bodySize: PyNumber = PyNumber(Number::Int(-1)),
    comment: Option<Str> = None,
});

model!(Timings {
    send: PyNumber,
    wait: PyNumber,
    receive: PyNumber,
    blocked: PyNumber = PyNumber(Number::Int(-1)),
    dns: PyNumber = PyNumber(Number::Int(-1)),
    connect: PyNumber = PyNumber(Number::Int(-1)),
    ssl: PyNumber = PyNumber(Number::Int(-1)),
    comment: Option<Str> = None,
});
