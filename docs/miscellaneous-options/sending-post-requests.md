---
title: Sending POST requests
weight: 14
---

Browsershot uses GET by default. Use `post` to send form fields with the
`application/x-www-form-urlencoded` content type. Pass unencoded field names and
values. Browsershot encodes spaces, reserved characters and UTF-8 text for you.

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let _ =
Browsershot::url("https://example.com")
    .post([("search", "coffee & café"), ("sort", "price+tax")]);
# Ok(())
# }
```

The form body in this example is
`search=coffee+%26+caf%C3%A9&sort=price%2Btax`. Do not percent-encode the fields
before passing them to `post`, or the percent signs will be encoded again.

The configured fields apply only to the first main-frame request. Assets, frames and later navigations keep their own request methods and bodies. A redirect that preserves the POST body is allowed only within the rendered site. A move from HTTP to HTTPS on the same hostname with default ports also counts as the same site.
