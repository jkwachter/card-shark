//! The binding between the engine and Python. So far it only says its version.

#[pyo3::pymodule]
mod _native {
    #[pymodule_export]
    #[allow(non_upper_case_globals, reason = "Python expects this name")]
    const __version__: &str = env!("CARGO_PKG_VERSION");
}
