---
title: Disabling redirects
weight: 26
---

Use `disable_redirects` to block HTTP redirects and later main-frame navigations initiated by scripts or meta refresh tags.

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let _ =
Browsershot::url("http://www.spatie.be")
   .disable_redirects();
# Ok(())
# }
```

The page can navigate after your configured actions start, for example a `click` or `type` action. HTTP redirects remain blocked.

This option does not isolate your network. Pages can request internal addresses through assets and other connections. Restrict Chrome's network access separately when rendering untrusted content.
