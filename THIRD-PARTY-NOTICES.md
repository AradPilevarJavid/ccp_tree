# Third-Party Notices

## flake.nix contribution

The Nix flake in `flake.nix` was originally contributed by TheCosmomancer
<cosmomancer@proton.me> in commit `64a7d7d` under the MIT License. The file has
since been modified by the project maintainer and is distributed as part of
this GPL-3.0-or-later project. The original MIT notice is preserved below.

```text
MIT License

Copyright (c) 2026 TheCosmomancer

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Dependencies

ccp depends on third-party Rust crates fetched from crates.io. Their source is
not vendored in this repository, and each dependency remains under its own
license. The locked dependency tree uses permissive and copyleft-compatible
licenses, including MIT, Apache-2.0, BSD, ISC, MPL-2.0, Unicode-3.0, Zlib,
BSL-1.0, CDLA-Permissive-2.0, and Unlicense terms.
The setup wizard adds `inquire` for terminal prompts, `toml_edit` for preserving
configuration formatting, `tempfile` for same-directory atomic saves, and
`keyring` for platform credential storage.
The shared workspace service uses the existing `rustix` dependency directly
on Unix for descriptor-relative file opens. It is available under MIT,
Apache-2.0, or Apache-2.0 with LLVM exception terms.

The optional MCP server uses the official Rust MCP SDK (`rmcp`, Apache-2.0),
Tokio (MIT), and Schemars (MIT or Apache-2.0). The SDK handles MCP protocol
negotiation and stdio framing. See the [Rust SDK source and license](https://github.com/modelcontextprotocol/rust-sdk).
