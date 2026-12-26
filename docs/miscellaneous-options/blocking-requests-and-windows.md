---
title: Blocking requests and windows
weight: 28
---

Use `block_domains` to block requests to exact hostnames. Comparisons ignore case and trailing dots, and IPv6 addresses can be written with or without brackets. The rules also cover WebSocket connections through `Network.emulateNetworkConditionsByRule`, locally and on remote Chrome. Use a current stable Chrome for this support. Chrome versions without this command return an error when domain blocking is configured.

```rust,no_run
# use spatie_browsershot::Browsershot;
# let _ =
Browsershot::url("https://example.com")
    .block_domains(["analytics.example.com"]);
```

Pages cannot open additional windows. Rendered documents, including supplied HTML, receive a sandbox policy that permits scripts, forms and the original origin, but excludes popups, including after a click. This applies locally and on remote Chrome. Existing Content Security Policy headers remain in effect.

Domain blocking does not isolate your network. Restrict Chrome's network access separately when rendering untrusted content.
