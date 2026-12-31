#!/bin/sh
set -eu
cargo build --locked --release --target wasm32-unknown-unknown -p send-web
wasm-bindgen --target web --out-dir static/pkg target/wasm32-unknown-unknown/release/send_web.wasm
