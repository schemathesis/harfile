use pyo3_build_config::{PythonAbiKind, PythonImplementation};

fn main() {
    // `fast_constructor`: the models get a `tp_vectorcall` constructor. It needs the full CPython API, so it is off for
    // the stable ABI builds (abi3, abi3t) and for PyPy and GraalPy, which do not call `tp_vectorcall` of types.
    println!("cargo::rustc-check-cfg=cfg(fast_constructor)");
    let abi = pyo3_build_config::get().target_abi();
    if abi.implementation() == PythonImplementation::CPython
        && matches!(abi.kind(), PythonAbiKind::VersionSpecific(_))
    {
        println!("cargo::rustc-cfg=fast_constructor");
    }
}
