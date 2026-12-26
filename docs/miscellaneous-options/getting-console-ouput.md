---
title: Getting console output
weight: 9
---

To get collected output of the Chrome console call `console_messages`.

```rust,no_run
# use spatie_browsershot::{Browsershot, ClickOptions, Polling};
# use std::time::Duration;
# use serde_json::json;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let mut browser = Browsershot::url("https://example.com");
let console_messages = browser.console_messages()?;
# let _: &[serde_json::Value] = console_messages;
# Ok(())
# }
```

`console_messages` borrows a slice of JSON objects from the last operation. Use `.to_vec()` to keep an owned copy before running another operation. Each object contains:

- `type`: the type of output (`log`, `error`, ...)
- `message`: the message itself
- `location`: an array with information on where the console message was triggered. In most cases, the `url` key will contain the URL where the message was triggered.

Each diagnostic list keeps at most 10,000 entries and 2 MiB of JSON, including requested URLs, failed requests, redirect history and page errors. Console strings are limited to 100,000 characters. Strings in the other lists are limited to 10,000 characters. Truncation preserves valid UTF-8, and entries that exceed a list's remaining budget are omitted.
