//! The source text of everything that comes with Axiom, built into the compiler.

pub const PRELUDE: &str = include_str!("../../../../std/prelude.ax");

macro_rules! modules {
    ($($name:literal: $path:literal,)*) => {
        /// The path for messages and the text of the module behind `use std.<name>`.
        pub fn module(name: &str) -> Option<(&'static str, &'static str)> {
            Some(match name {
                $($name => ($path, include_str!(concat!("../../../../", $path))),)*
                _ => return None,
            })
        }

        const ALL: &[&str] = &[$($name),*];
    };
}

modules! {
    "env": "std/env.ax",
    "fs": "std/fs.ax",
    "io": "std/io.ax",
    "json": "std/json.ax",
    "thread": "std/thread.ax",
    "unicode": "std/unicode.ax",
    "http": "packages/http/http.ax",
    "http.message": "packages/http/message.ax",
    "http.server": "packages/http/server.ax",
    "http.url": "packages/http/url.ax",
    "net": "packages/net/net.ax",
    "net.system": "packages/net/system.ax",
    "net.tls": "packages/net/tls.ax",
    "ui": "packages/ui/ui.ax",
    "ui.window": "packages/ui/window.ax",
    "ui.gpu": "packages/ui/gpu.ax",
    "ui.font": "packages/ui/font.ax",
    "ui.png": "packages/ui/png.ax",
    "ui.item": "packages/ui/item.ax",
    "ui.theme": "packages/ui/theme.ax",
    "ui.text": "packages/ui/text.ax",
    "ui.layout": "packages/ui/layout.ax",
    "ui.paint": "packages/ui/paint.ax",
    "ui.edit": "packages/ui/edit.ax",
    "ui.screen": "packages/ui/screen.ax",
}

/// The modules programs may use. Those with a point in their name are parts of a package.
pub fn public_modules() -> impl Iterator<Item = &'static str> {
    ALL.iter().copied().filter(|name| !name.contains('.'))
}
