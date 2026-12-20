@echo off
setlocal
cd /d "%~dp0"
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc"
cargo fmt --all -- --check || exit /b 1
cargo clippy --all-targets --all-features --locked -- -D warnings || exit /b 1
cargo test --all --locked || exit /b 1
cargo build --release --locked || exit /b 1
echo Built %CD%\target\release\shader-cache-cleaner.exe
endlocal
