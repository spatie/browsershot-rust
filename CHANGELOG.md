# Changelog

All notable changes to `spatie-browsershot` will be documented in this file.

## 1.0.4 - 2026-12-14

- Update ureq to 3.6.0 for remote Chrome endpoint discovery, including connection deadline fixes and its default aws-lc-rs TLS provider.

## 1.0.2 - 2026-12-01

- Encode POST form names and values correctly, including spaces, reserved characters and UTF-8 text. Pass unencoded fields to `post`.
- Diagnostic accessors (`triggered_requests`, `console_messages`, `failed_requests`, `redirect_history`, `page_errors`) now borrow `&[serde_json::Value]` instead of cloning a `Vec`. Use `.to_vec()` when an owned copy is needed before the next browser operation.
- Republish the 2.0.0 implementation as 1.0.2 and retain the v1 documentation. Version 2.0.0 is superseded by this patch.

## 1.0.1 - 2026-11-30

- Update dependencies and report expired WebSocket handshakes as timeouts.
- Public type change: `Error::Base64` and its `From` conversion now use base64 0.23; `Error::WebSocket` and its conversions now use tungstenite 0.30. Callers naming these dependency types must update them.

## 1.0.0 - 2026-11-24

- Initial Rust implementation using the Chrome DevTools Protocol, with screenshots, PDFs, HTML evaluation, page interactions and network diagnostics.
