.PHONY: build run dist

# Inno Setup installation folder; override with `make dist INNO_DIR=...` when installed elsewhere.
INNO_DIR ?= C:\Program Files (x86)\Inno Setup 6
ISCC = $(INNO_DIR)\ISCC.exe

# Release build (thin LTO), the binary that asks for elevation on launch.
build:
	cargo build --release -p phoenix-app

# Debug run: starts without elevation so it works from a normal terminal.
run:
	cargo run -p phoenix-app

# Release build packaged by setup.iss into the installer in dist/.
dist: build
	"$(ISCC)" setup.iss
