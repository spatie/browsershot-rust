# Convert HTML to an image, PDF or string

[![Tests](https://img.shields.io/github/actions/workflow/status/spatie/browsershot-rust/ci.yml?branch=main&style=flat-square)](https://github.com/spatie/browsershot-rust/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg?style=flat-square)](https://github.com/spatie/browsershot-rust/blob/main/LICENSE.md)

Convert HTML or a web page to an image, PDF or string using Chrome.

```rust,no_run
use spatie_browsershot::Browsershot;
# fn main() -> Result<(), spatie_browsershot::Error> {

Browsershot::url("https://example.com").save("example.png")?;
Browsershot::html("<h1>Hello world!!</h1>").save("example.pdf")?;
# Ok(())
# }
```

## Support us

[<img src="https://spatie.be/github-ad-image/browsershot-rust.jpg" width="419px" />](https://spatie.be/github-ad-click/browsershot-rust)

We invest a lot of resources into creating [best in class open source packages](https://spatie.be/open-source). You can support us by [buying one of our paid products](https://spatie.be/open-source/support-us).

We highly appreciate you sending us a postcard from your hometown, mentioning which of our package(s) you are using. You'll find our address on [our contact page](https://spatie.be/about-us). We publish all received postcards on [our virtual postcard wall](https://spatie.be/open-source/postcards).

## Documentation

All documentation is available [on our documentation site](https://spatie.be/docs/browsershot-rust/v1/introduction).

You can install the package with Cargo:

```sh
cargo add spatie-browsershot@1
```

## Testing

```sh
cargo test --locked --all-targets --all-features
cargo test --locked --doc --all-features
```

## Changelog

Please see [CHANGELOG](CHANGELOG.md) for more information on what has changed recently.

## Contributing

Please see [CONTRIBUTING](CONTRIBUTING.md) for details.

## Security vulnerabilities

Please review [our security policy](SECURITY.md) on how to report security vulnerabilities.

## Credits

- [Freek Van der Herten](https://github.com/freekmurze)
- [All contributors](https://github.com/spatie/browsershot-rust/graphs/contributors)

## License

The MIT License (MIT). See [LICENSE.md](https://github.com/spatie/browsershot-rust/blob/main/LICENSE.md).
