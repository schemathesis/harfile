# Changelog

## [Unreleased] - TBD

## [0.8.0] - 2026-12-22

### Changed

- The writer to Rust, shipped as compiled wheels, with the same output apart from floats below `1e-4` (`0.00001`
  instead of `1e-05`).
- **BREAKING**: Models from dataclasses to Rust classes. `repr`, `==`, `asdict()`, pickling and pattern matching are
  unchanged, and setting a field to a value of the wrong type raises `TypeError`. `dataclasses.fields`,
  `dataclasses.replace`, `dataclasses.is_dataclass` and `typing.get_type_hints` do not apply: use `copy.copy` and set
  fields instead of `dataclasses.replace`.
- `add_entry` and `close` to raise `OSError` after a failed write, instead of writing past the cut-off point.

### Added

- `harfile` Rust crate with the same writer.
- `harfile.__version__`.
- Wheels for CPython 3.10+ and free-threaded CPython 3.15+ on Linux with glibc (x86_64, aarch64, i686, armv7, riscv64,
  ppc64le, s390x) and musl (the same without s390x), macOS (x86_64, arm64) and Windows (x64, x86, arm64), plus a
  Pyodide wheel.
- Wheels for free-threaded CPython 3.14 on the same platforms except armv7, riscv64 and ppc64le with musl.
- Wheels for PyPy 3.11 and 3.12 on most Linux targets, macOS and x64 Windows.

### Removed

- **BREAKING**: Support for Python 3.8 and 3.9.

### Performance

- Up to 6x faster `add_entry`.
- Up to 1.9x faster model creation on CPython 3.14+.

## [0.7.1] - 2026-11-22

### Fixed

- Leaked file descriptor when `HarFile.close` fails to write to a file opened by `harfile.open`.

## [0.7.0] - 2026-11-17

### Fixed

- Invalid JSON when the `with` block raises after `add_entry` (the file keeps the entries written so far).
- Missing UTC offset in `startedDateTime` for naive `datetime` values (they count as local time).
- Invalid JSON from `add_entry` on a closed `HarFile` (it raises `ValueError`).
- Invalid JSON from `NaN` or `Infinity` in `time` and other numeric fields (it raises `ValueError`).

### Performance

- Faster HAR writing by reusing the JSON encoder.

## [0.6.0] - 2026-10-22

### Added

- Support for Python 3.15.
- Ship `py.typed` so type checkers use `harfile` annotations.

### Fixed

- Invalid JSON when header values or a string `startedDateTime` contain characters needing escaping.

## [0.5.0] - 2026-05-29

### Added

- Test jobs for Python 3.14.

### Performance

- Faster HAR writing.

## [0.4.0] - 2025-09-24

### Added

- Test jobs for Python 3.13.

### Fixed

- Properly close file descriptors opened by `harfile`.

## [0.3.1] - 2025-08-17

### Added

- `HarFile.flush` method.

## [0.3.0] - 2024-06-29

### Added

- Support string values for `startedDateTime`.

### Changed

- Default to an empty string instead of `None` for `Content.mimeType`

## [0.2.0] - 2024-06-29

### Performance

- Use `__slots__` for data classes on Python 3.10+.

## [0.1.0] - 2024-06-29

- Initial public release

[Unreleased]: https://github.com/schemathesis/harfile/compare/python-v0.8.0...HEAD
[0.8.0]: https://github.com/schemathesis/harfile/compare/v0.7.1...python-v0.8.0
[0.7.1]: https://github.com/schemathesis/harfile/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/schemathesis/harfile/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/schemathesis/harfile/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/schemathesis/harfile/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/schemathesis/harfile/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/schemathesis/harfile/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/schemathesis/harfile/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/schemathesis/harfile/compare/v0.1.0...v0.2.0
