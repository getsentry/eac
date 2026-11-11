CARGO ?= cargo
PYTHON ?= python3
MANIFEST := core/Cargo.toml

.DEFAULT_GOAL := help
.PHONY: help build install test lint generate generate-check

help: ## list the targets
	@awk -F ':.*## ' '/^[a-z-]+:.*## / {printf "  %-15s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## build the CLI -> core/target/release/eac
	$(CARGO) build --release --manifest-path $(MANIFEST)

install: ## install eac into ~/.cargo/bin
	$(CARGO) install --path core

test: ## run the CLI's tests
	$(CARGO) test --manifest-path $(MANIFEST)

lint: ## run clippy on the CLI and its tests, failing on any warning
	$(CARGO) clippy --manifest-path $(MANIFEST) --all-targets -- -D warnings

generate: ## regenerate protocol.schema.json and the Python SDK's protocol.py
	$(PYTHON) scripts/generate.py

generate-check: ## fail if a generated file is out of date
	$(PYTHON) scripts/generate.py --check
