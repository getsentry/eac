CARGO ?= cargo
PYTHON ?= python3
PNPM ?= pnpm
# In the SDK's own environment, so mypy sees the packages it depends on.
MYPY ?= uv run --locked --with mypy==2.4.1 mypy
MANIFEST := core/Cargo.toml
INSTALL_DIR ?= $(HOME)/.local/bin
# The snapshot tests of what the CLI prints, like its results tables: the unit
# tests in src/report/tables.rs and the results_table tests in tests/cli.rs.
CLI_FORMAT_TESTS := report::tables:: results_table

.DEFAULT_GOAL := help
.PHONY: help \
	cli-build cli-install cli-test cli-format-update cli-lint cli-fmt \
	sdk-typecheck \
	schema-generate schema-check \
	version-sync version-check \
	docs-dev

help: ## list the targets
	@awk -F ':.*## ' '/^##@ / {printf "\n%s\n", substr($$0, 5)} /^[a-z-]+:.*## / {printf "  %-22s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

##@ CLI

cli-build: ## build the CLI -> core/target/release/eac
	$(CARGO) build --release --manifest-path $(MANIFEST)

cli-install: cli-build ## install this checkout's CLI as eac-dev in ~/.local/bin, next to the released eac
	mkdir -p $(INSTALL_DIR)
	install -m 755 core/target/release/eac $(INSTALL_DIR)/eac-dev

cli-test: ## run the CLI's tests, snapshots included
	$(CARGO) test --manifest-path $(MANIFEST)

cli-format-update: ## rewrite the snapshots after changing the CLI's printed output; review and commit them
	INSTA_UPDATE=always $(CARGO) test --manifest-path $(MANIFEST) -- $(CLI_FORMAT_TESTS)

cli-lint: ## check formatting and run clippy on the CLI and its tests, failing on any warning
	$(CARGO) fmt --manifest-path $(MANIFEST) --check
	$(CARGO) clippy --manifest-path $(MANIFEST) --all-targets -- -D warnings

cli-fmt: ## format the CLI's code
	$(CARGO) fmt --manifest-path $(MANIFEST)

##@ SDKs

sdk-typecheck: ## type-check the SDKs
	cd sdks/python && $(MYPY)

##@ Schemas

schema-generate: ## regenerate the protocol's and results' JSON Schemas and the SDKs' types
	$(PYTHON) scripts/generate.py

schema-check: ## fail if a generated file is out of date
	$(PYTHON) scripts/generate.py --check

##@ Version

version-sync: ## copy the version in VERSION into the CLI and SDKs
	$(PYTHON) scripts/version.py

version-check: ## fail if the CLI or an SDK doesn't match VERSION
	$(PYTHON) scripts/version.py --check

##@ Docs

docs-dev: ## install the docs' dependencies and serve them at http://localhost:3000
	$(PNPM) --dir docs install
	$(PNPM) --dir docs dev
