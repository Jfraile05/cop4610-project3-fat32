CARGO ?= cargo

.PHONY: all test clean

all: bin/filesys

bin/filesys: Cargo.toml Cargo.lock $(wildcard src/*.rs)
	$(CARGO) build --release --offline --locked
	mkdir -p bin
	cp target/release/filesys bin/filesys

test:
	$(CARGO) test --offline --locked

clean:
	$(CARGO) clean
	rm -f bin/filesys
