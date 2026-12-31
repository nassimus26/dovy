cd /home/user/ter; export DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2 RUSTFLAGS="-D warnings"
cargo fmt --all --check > /tmp/fmt.log 2>&1; echo "fmt $?"
cargo clean --release $(cat /home/user/runner/pk) 2>&1 | tail -1
cargo test --release --workspace --no-run > /tmp/bld.log 2>&1; echo "build $?"; tail -3 /tmp/bld.log
ls -la target/release/dovy; date
