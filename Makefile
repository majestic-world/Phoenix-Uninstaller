.PHONY: build run

# Release build (thin LTO), the binary that asks for elevation on launch.
build:
	cargo build --release -p phoenix-app

# Debug run: starts without elevation so it works from a normal terminal.
run:
	cargo run -p phoenix-app
