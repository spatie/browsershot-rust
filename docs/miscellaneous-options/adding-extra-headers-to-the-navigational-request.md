---
title: Adding extra headers to the navigational request
weight: 2
---

To add custom HTTP headers to a navigational HTTP request, use `set_extra_navigation_http_headers` like so:

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let _ =
Browsershot::url("https://example.com")
    .set_extra_navigation_http_headers([("Custom-Header-Name", "Custom-Header-Value")]);
# Ok(())
# }
```

This will add the header to the page you want to render, but those headers will not be added to any external resources that make up that page.

Headers are only sent on navigations to the rendered origin. A move from HTTP to HTTPS on the same hostname with default ports also counts. Redirects to another hostname or port do not receive these headers. For supplied HTML, use `set_content_url` to choose the origin.

When using `post`, use `set_extra_http_headers` instead. POST requests use their own headers.
