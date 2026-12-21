# harfile

[![crates.io](https://img.shields.io/crates/v/harfile.svg)](https://crates.io/crates/harfile)
[![docs.rs](https://docs.rs/harfile/badge.svg)](https://docs.rs/harfile)

Streaming writer for [HTTP Archive (HAR) 1.2](http://www.softwareishard.com/blog/har-12-spec/) files. Each entry goes
to the output as you add it, so memory use stays flat for a HAR file of any size.

```
cargo add harfile
```

## Usage

```rust
use std::fs::File;

use harfile::{Content, Creator, Entry, HarWriter, Request, Response, Timings};

fn main() -> Result<(), harfile::Error> {
    let creator = Creator { name: "example", version: "1.0", comment: None };
    let browser = Creator { name: "", version: "", comment: None };
    let mut writer = HarWriter::new(File::create("example.har")?, &creator, &browser, None)?;
    writer.add_entry(&Entry {
        started_date_time: "2026-01-01T00:00:00+00:00",
        time: 42.into(),
        request: Request {
            method: "GET",
            url: "http://example.com",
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
            content: Content { size: 0.into(), compression: None, mime_type: "", text: None, encoding: None, comment: None },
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
    })?;
    // Writes the closing brackets: without this call, the file is not valid JSON.
    writer.finish()?;
    Ok(())
}
```

Strings in the models can be `&str`, `String` or any `AsRef<str>`; numbers are `harfile::Number` values, made with
`.into()` from integers and floats. Each call makes one `write_all`, so a `File` needs no `BufWriter`. The
[API documentation](https://docs.rs/harfile) covers every model and field.

## License

The code in this project is licensed under [MIT license](https://opensource.org/licenses/MIT).
