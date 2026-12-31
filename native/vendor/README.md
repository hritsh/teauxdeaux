# Patched copies

`gpui-base` is version 1.2.0 from crates.io (Apache-2.0) with two small changes in `src/input/base/state.rs`, marked `bedroq:`: an editor's text may be centred or set to the right, and its thin caret can be turned off for vim's block. Its tests and benches are left out. Drop it, and the `[patch.crates-io]` lines in `Cargo.toml`, once upstream allows that.
