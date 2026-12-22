CARGO ?= cargo
PYTHON ?= python3
PNPM ?= pnpm
# In the SDK's own environment, so mypy sees the packages it depends on.
MYPY ?= uv run --locked --with mypy==2.4.1 mypy
MANIFEST := core/Cargo.toml
INSTALL_DIR ?= $(HOME)/.local/bin

.DEFAULT_GOAL := help
.PHONY: help build install test lint fmt typecheck generate generate-check version version-check docs

help: ## list the targets
	@awk -F ':.*## ' '/^[a-z-]+:.*## / {printf "  %-15s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## build the CLI -> core/target/release/eac
	$(CARGO) build --release --manifest-path $(MANIFEST)

install: build ## install this checkout's CLI as eac-dev in ~/.local/bin, next to the released eac
	mkdir -p $(INSTALL_DIR)
	install -m 755 core/target/release/eac $(INSTALL_DIR)/eac-dev

test: ## run the CLI's tests
	$(CARGO) test --manifest-path $(MANIFEST)

lint: ## check formatting and run clippy on the CLI and its tests, failing on any warning
	$(CARGO) fmt --manifest-path $(MANIFEST) --check
	$(CARGO) clippy --manifest-path $(MANIFEST) --all-targets -- -D warnings

fmt: ## format the CLI's code
	$(CARGO) fmt --manifest-path $(MANIFEST)

typecheck: ## type-check the Python SDK with mypy --strict
	cd sdks/python && $(MYPY)

generate: ## regenerate the protocol's and results' JSON Schemas and the Python SDK's protocol.py
	$(PYTHON) scripts/generate.py

generate-check: ## fail if a generated file is out of date
	$(PYTHON) scripts/generate.py --check

version: ## copy the version in VERSION into the CLI and SDKs
	$(PYTHON) scripts/version.py

version-check: ## fail if the CLI or an SDK doesn't match VERSION
	$(PYTHON) scripts/version.py --check

docs: ## install the docs' dependencies and serve them at http://localhost:3000
	$(PNPM) --dir docs install
	$(PNPM) --dir docs dev
