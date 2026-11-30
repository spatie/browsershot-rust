# Changelog

All notable changes to `spatie-browsershot` will be documented in this file.

## 1.0.1 - 2026-11-30

- Update dependencies and report expired WebSocket handshakes as timeouts.
- Public type change: `Error::Base64` and its `From` conversion now use base64 0.23; `Error::WebSocket` and its conversions now use tungstenite 0.30. Callers naming these dependency types must update them.

## 1.0.0 - 2026-11-24

- Initial Rust implementation using the Chrome DevTools Protocol, with screenshots, PDFs, HTML evaluation, page interactions and network diagnostics.
