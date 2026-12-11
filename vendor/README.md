# Vendored crates

`eframe` and `egui-wgpu` are upstream 0.37.0 with two one-line-class edits, each marked
`NPGo patch`: on iOS the wgpu surface is sized from `Window::outer_size()` instead of
winit's `inner_size()` (which on iOS is only the safe area). Remove this directory and the
`[patch.crates-io]` table in the root `Cargo.toml` once upstream fixes it.
