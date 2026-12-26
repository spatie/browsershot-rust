---
title: Using HTTP Authentication
weight: 23
---

You can provide credentials for HTTP authentication:

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let _ =
Browsershot::url("https://example.com")
    .authenticate("username", "password");
# Ok(())
# }
```

Browsershot only answers authentication challenges from the rendered origin or a proxy. A move from HTTP to HTTPS on the same hostname with default ports also counts. Other origins do not receive these credentials. When rendering supplied HTML, use `set_content_url` to choose the origin.
