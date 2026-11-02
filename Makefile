.PHONY: build run check package clean

build:
	cargo build --release --locked

run:
	cargo run --release --locked -- $(ARGS)

check:
	cargo fmt --check
	cargo clippy --all-targets --locked -- -D warnings
	cargo test --locked

package:
	python3 scripts/package.py

clean:
	cargo clean
