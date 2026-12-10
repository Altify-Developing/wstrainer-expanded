# Third-party software in wstrainer-expanded

Every crate in `Cargo.lock`, with the licence its package declares (SPDX expression, from
`cargo metadata`). Where a crate offers a choice (`MIT OR Apache-2.0`), this project uses it
under either. The lock file also lists crates for other systems and for features that are
switched off. The last column says whether the crate is compiled when the Windows DLL is built
(normal and build dependencies for x86_64-pc-windows-msvc, from `cargo tree`; a build dependency
or macro crate runs at build time and is not linked into the DLL). The licence texts ship inside
each crate's source package on crates.io.

18 crates in the lock file, 10 of them compiled for the Windows DLL.

| Crate | Version | Licence | Compiled for the DLL |
|---|---|---|---|
| equivalent | 1.0.3 | Apache-2.0 OR MIT | no |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | no |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | no |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | no |
| quote | 1.0.47 | MIT OR Apache-2.0 | no |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | yes |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 | no |
| serde_spanned | 1.1.3 | MIT OR Apache-2.0 | yes |
| syn | 3.0.10 | MIT OR Apache-2.0 | no |
| toml | 0.9.12+spec-1.1.0 | MIT OR Apache-2.0 | yes |
| toml_datetime | 0.7.5+spec-1.1.0 | MIT OR Apache-2.0 | yes |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | yes |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | yes |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | no |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | yes |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | yes |
| winnow | 0.7.15 | MIT | yes |
| winnow | 1.0.5 | MIT | yes |
