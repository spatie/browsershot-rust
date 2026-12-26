---
title: Downloading files
weight: 27
---

Chrome cannot save page downloads by default, both locally and on a remote instance. To allow downloads, set `downloadBehavior` with an absolute directory on the machine running Chrome:

```rust,no_run
# use spatie_browsershot::Browsershot;
# use serde_json::json;
# let _ =
Browsershot::url("https://example.com")
    .set_option("downloadBehavior", json!({
        "policy": "allow",
        "downloadPath": "/path/to/downloads"
    }));
```

Downloads are separate from `save`, `save_pdf` and `save_screenshot`, which still write the output you request.

When downloads are allowed, the render waits for downloads that have started in its page or frames to finish or be canceled before closing Chrome or disposing the remote context. The render's configured timeout still applies.
