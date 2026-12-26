---
title: Getting failed requests
weight: 10
---

To get collected failed requests encountered while loading a page call `failed_requests`.

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let mut browser = Browsershot::url("https://example.com");
let failed_requests = browser.failed_requests()?;
# let _: &[serde_json::Value] = failed_requests;
# Ok(())
# }
```

`failed_requests` borrows a slice of JSON objects from the last operation. For a broken image, each object contains:

- `status`: the status code, for a broken image: `404`
- `url`: the url of the broken image: `https://example.com/image.jpg`

Like the other diagnostic lists, failed requests are limited to 10,000 entries and 2 MiB of JSON. Strings are limited to 10,000 characters.
