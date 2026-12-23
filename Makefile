# ==============================================================================
# Aquarium Controller - ESP32-S3 firmware
# ==============================================================================

TARGET        := xtensa-esp32s3-espidf
CORE_CRATE    := aquarium-core
BIN           := aquarium-controller
CHIP          ?= esp32s3
PORT          ?= /dev/ttyACM0
FW_DIR        := crates/firmware
FW_TO_ROOT    := ../..

ELF_RELEASE   := target/$(TARGET)/release/$(BIN)

BL_RELEASE    := target/$(TARGET)/release/bootloader.bin
BL_DEBUG      := target/$(TARGET)/debug/bootloader.bin
ELF_DEBUG     := target/$(TARGET)/debug/$(BIN)

ENV_FILE ?= .env

DEVICE_REQUEST := node --import ./scripts/register-ts-resolver.mjs scripts/device-request.mts

DOCKER_DIR    := docker
DOCKER_ENV    := $(DOCKER_DIR)/.env
COMPOSE       := docker compose -f $(DOCKER_DIR)/compose.yml --project-directory $(DOCKER_DIR)
COMPOSE_ENV    = $(COMPOSE) $(if $(wildcard $(ENV_FILE)),--env-file $(ENV_FILE)) --env-file $(DOCKER_ENV)
LOAD_ENV = if [ -f $(ENV_FILE) ]; then while IFS='=' read -r k v; do case "$$k" in ''|'\#'*) continue ;; *) export "$$k=$$v" ;; esac; done < $(ENV_FILE); fi;

# ------------------------------------------------------------------------------
# Pacman-style output
# ------------------------------------------------------------------------------
BOLD   := \033[1m
RED    := \033[31m
GREEN  := \033[32m
YELLOW := \033[33m
BLUE   := \033[34m
CYAN   := \033[36m
RESET  := \033[0m

MSG  := printf '$(BOLD)$(BLUE)==>$(RESET) $(BOLD)%s$(RESET)\n'
SUB  := printf '$(BOLD)$(CYAN)  ->$(RESET) %s\n'
OK   := printf '$(BOLD)$(GREEN)==>$(RESET) $(BOLD)%s$(RESET)\n'
WARN := printf '$(BOLD)$(YELLOW)==> WARNING:$(RESET) %s\n'
ERR  := printf '$(BOLD)$(RED)==> ERROR:$(RESET) %s\n'

IDF_TOOLCHAIN ?= esp-14.2.0_20260121
TOOLCHAIN_BIN := $(HOME)/.espressif/tools/xtensa-esp-elf/$(IDF_TOOLCHAIN)/xtensa-esp-elf/bin

ESP_ENV = command -v ldproxy >/dev/null 2>&1 || . $$HOME/export-esp.sh >/dev/null 2>&1; \
	test -d "$(TOOLCHAIN_BIN)" || { $(ERR) "toolchain $(IDF_TOOLCHAIN) not installed - see IDF_TOOLCHAIN in the Makefile"; exit 1; }; \
	export PATH="$(TOOLCHAIN_BIN):$$PATH";

.DEFAULT_GOAL := help

# ==============================================================================
# Utility
# ==============================================================================

.PHONY: help
help: ## Display this help message
# Scan only this Makefile, not MAKEFILE_LIST: "-include .env" appends .env to
# that list, and with more than one input file grep prefixes every match with
# the filename, which awk then reports as the target name.
	@grep -hE '^[a-zA-Z0-9_-]+:.*?## .*$$' $(firstword $(MAKEFILE_LIST)) | awk 'BEGIN {FS = ":.*?## "}; {printf "$(CYAN)%-24s$(RESET) %s\n", $$1, $$2}'

# ==============================================================================
# Environment
# ==============================================================================

.PHONY: check-env
check-env: ## Verify build-time secrets are present
	@$(LOAD_ENV) \
	for name in WIFI_SSID WIFI_PASS API_TOKEN API_READ_TOKEN; do \
		eval "val=\$$$$name"; \
		[ -n "$$val" ] || { $(ERR) "$$name is missing - see make env-example"; exit 1; }; \
	done; \
	$(SUB) "secrets present"
	@$(LOAD_ENV) case "$${WIFI_AUTH:-wpa3}" in wpa3|wpa2wpa3|wpa2) ;; \
		*) $(ERR) "WIFI_AUTH must be wpa3, wpa2wpa3 or wpa2"; exit 1;; esac
	@$(LOAD_ENV) \
	printf '  ->  byte lengths: '; \
	for name in WIFI_SSID WIFI_PASS API_TOKEN API_READ_TOKEN; do \
		eval "val=\$$$$name"; \
		printf '%s=%s ' "$$name" "$$(printf '%s' "$$val" | wc -c)"; \
	done; echo

.PHONY: env-example
env-example: ## Write a .env skeleton with fresh API keys
	@test ! -f .env || { $(ERR) ".env already exists - refusing to overwrite"; exit 1; }
	@$(MSG) "Creating .env"
	@printf 'WIFI_SSID=\nWIFI_PASS=\n# wpa3 (default), wpa2wpa3 for routers in transition mode, wpa2 for routers without WPA3\nWIFI_AUTH=wpa3\nAPI_TOKEN=%s\nAPI_READ_TOKEN=%s\nIRON_VOX_TOKEN=%s\nIRON_GUARD_TOKEN=%s\n' \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" > .env
	@printf '\n# Optional: telemetry export to InfluxDB 2.x.\n# All four must be set, or export stays off and the firmware builds as before.\nINFLUX_URL=\nINFLUX_ORG=\nINFLUX_BUCKET=\nINFLUX_TOKEN=\n' >> .env
	@$(SUB) "fill in WIFI_SSID and WIFI_PASS; INFLUX_* are optional"
	@grep -qxF '.env' .gitignore 2>/dev/null && $(SUB) ".env is gitignored" || $(WARN) "add .env to .gitignore"

.PHONY: token
token: ## Print a fresh set of API keys
	@printf 'API_TOKEN=%s\nAPI_READ_TOKEN=%s\nIRON_VOX_TOKEN=%s\nIRON_GUARD_TOKEN=%s\n' \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" \
	  "$$(head -c 24 /dev/urandom | base64 | tr -d '/+=')"

.PHONY: env-tokens
env-tokens: ## Generate API keys that are missing or empty in .env, keep the rest
	@test -f $(ENV_FILE) || { $(ERR) "$(ENV_FILE) is missing - see make env-example"; exit 1; }
	@$(MSG) "Filling API keys in $(ENV_FILE)"
	@[ -z "$$(tail -c 1 $(ENV_FILE))" ] || echo >> $(ENV_FILE)
	@for name in API_TOKEN API_READ_TOKEN IRON_VOX_TOKEN IRON_GUARD_TOKEN; do \
		if grep -qE "^$$name=.+" $(ENV_FILE); then $(SUB) "$$name kept"; continue; fi; \
		value=$$(head -c 24 /dev/urandom | base64 | tr -d '/+='); \
		if grep -qE "^$$name=" $(ENV_FILE); then \
			sed -i "s|^$$name=.*|$$name=$$value|" $(ENV_FILE); \
		else \
			printf '%s=%s\n' "$$name" "$$value" >> $(ENV_FILE); \
		fi; \
		$(SUB) "$$name generated"; \
	done

# ==============================================================================
# Build
# ==============================================================================

.PHONY: build
build: check-env ## Build firmware (release)
	@$(MSG) "Building firmware (release)"
	@$(LOAD_ENV) $(ESP_ENV) cd $(FW_DIR) && cargo build --release
	@$(OK) "Built $(ELF_RELEASE)"

.PHONY: build-debug
build-debug: check-env ## Build firmware (debug)
	@$(MSG) "Building firmware (debug)"
	@$(LOAD_ENV) $(ESP_ENV) cd $(FW_DIR) && cargo build
	@$(OK) "Built $(ELF_DEBUG)"

.PHONY: check
check: check-env ## Type-check firmware without linking
	@$(MSG) "Checking firmware"
	@$(LOAD_ENV) $(ESP_ENV) cd $(FW_DIR) && cargo check --release

# ==============================================================================
# Flash & Monitor
# ==============================================================================

.PHONY: check-port
check-port: ## Fail early if the serial port is missing or held by a process
	@test -e $(PORT) || { $(ERR) "$(PORT) does not exist - is the board plugged in?"; exit 1; }
	@holder=""; \
	for d in /proc/[0-9]*; do \
		ls -l $$d/fd 2>/dev/null | grep -q "$(PORT)" || continue; \
		pid=$${d#/proc/}; \
		holder="$$holder  PID $$pid  $$(tr '\0' ' ' < $$d/cmdline 2>/dev/null | cut -c1-70)\n"; \
	done; \
	[ -z "$$holder" ] || { \
		$(ERR) "$(PORT) is locked by another process"; \
		printf "$$holder"; \
		$(SUB) "a running 'make flash'/'make monitor' holds the port - Ctrl-C it first"; \
		exit 1; \
	}
	@test -w $(PORT) || { $(ERR) "no write access to $(PORT) - add yourself to the 'uucp' group and re-login"; exit 1; }


.PHONY: flash
flash: check-port build ## Flash release firmware and attach the monitor
	@$(MSG) "Flashing $(CHIP)"
	@test -f $(BL_RELEASE) || { $(ERR) "$(BL_RELEASE) is missing"; exit 1; }
	@$(ESP_ENV) cd $(FW_DIR) && espflash flash --chip $(CHIP) --port $(PORT) --bootloader $(FW_TO_ROOT)/$(BL_RELEASE) --monitor $(FW_TO_ROOT)/$(ELF_RELEASE)

.PHONY: flash-debug
flash-debug: check-port build-debug ## Flash debug firmware and attach the monitor
	@$(MSG) "Flashing $(CHIP) (debug)"
	@test -f $(BL_DEBUG) || { $(ERR) "$(BL_DEBUG) is missing"; exit 1; }
	@$(ESP_ENV) cd $(FW_DIR) && espflash flash --chip $(CHIP) --port $(PORT) --bootloader $(FW_TO_ROOT)/$(BL_DEBUG) --monitor $(FW_TO_ROOT)/$(ELF_DEBUG)

.PHONY: monitor
monitor: check-port ## Attach the serial monitor without flashing
	@$(MSG) "Serial monitor (Ctrl-C to quit)"
	@$(ESP_ENV) cd $(FW_DIR) && espflash monitor --port $(PORT)

.PHONY: erase
erase: check-port ## Erase the whole flash, including NVS (WiFi credentials)
	@$(WARN) "this also wipes NVS - stored WiFi credentials will be lost"
	@printf 'Continue? [y/N] '; read ans; [ "$$ans" = "y" ] || exit 1
	@$(ESP_ENV) cd $(FW_DIR) && espflash erase-flash --port $(PORT)

.PHONY: erase-nvs
erase-nvs: check-port ## Erase only the NVS partition (settings, calibration, pump state, WiFi)
	@$(WARN) "this wipes heater settings, calibration, pump schedules and checkpoints, WiFi data"
	@printf 'Continue? [y/N] '; read ans; [ "$$ans" = "y" ] || exit 1
	@$(ESP_ENV) cd $(FW_DIR) && espflash erase-parts --port $(PORT) --partition-table partitions.csv nvs

# ==============================================================================
# Tests
# ==============================================================================

.PHONY: test
test: ## Run host tests for aquarium-core, request-signing, Iron Vox and Iron Guard
	@$(MSG) "Host tests ($(CORE_CRATE), request-signing, iron-vox, iron-guard)"
	@cargo test -p $(CORE_CRATE) -p request-signing -p iron-vox -p iron-guard

.PHONY: test-e2e
test-e2e: ## Run the simulated-aquarium end-to-end pump tests
	@$(MSG) "E2E (simulated aquarium)"
	@cargo test -p $(CORE_CRATE) --test 'e2e_*'

.PHONY: test-soak
test-soak: ## Run the month-long simulated-aquarium soak (ignored in make test)
	@$(MSG) "Soak (simulated aquarium, one month)"
	@cargo test -p $(CORE_CRATE) --test e2e_soak -- --ignored --nocapture

.PHONY: test-watch
test-watch: ## Re-run host tests on file changes (needs cargo-watch)
	@command -v cargo-watch >/dev/null 2>&1 || { $(ERR) "cargo-watch is missing: cargo install cargo-watch"; exit 1; }
	@cargo watch -x 'test -p $(CORE_CRATE)'

# ==============================================================================
# Quality
# ==============================================================================

.PHONY: fmt
fmt: ## Format the whole workspace
	@$(MSG) "Formatting"
	@cargo fmt --all

.PHONY: fmt-check
fmt-check: ## Verify formatting without writing
	@$(MSG) "Checking formatting"
	@cargo fmt --all -- --check

.PHONY: lint
lint: lint-core lint-firmware ## Run clippy on core and firmware
	@$(OK) "Lint complete"

.PHONY: lint-core
lint-core: ## Run clippy on aquarium-core and request-signing (host target)
	@$(MSG) "Clippy: $(CORE_CRATE), request-signing"
	@cargo clippy -p $(CORE_CRATE) -p request-signing --all-targets -- -D warnings
	@cargo clippy -p $(CORE_CRATE) --all-targets --features openapi -- -D warnings

.PHONY: lint-firmware
lint-firmware: check-env ## Run clippy on the firmware crate
	@$(MSG) "Clippy: firmware"
	@$(LOAD_ENV) $(ESP_ENV) cd $(FW_DIR) && cargo clippy --release -- -D warnings

.PHONY: ci
ci: fmt-check lint test openapi-check types-check js-lint js-test k8s-check ## Everything CI should gate on
	@$(OK) "CI passed"

# ==============================================================================
# Firmware footprint
# ==============================================================================

.PHONY: size
size: ## Report real flash image size against the factory partition
	@test -f $(ELF_RELEASE) || { $(ERR) "$(ELF_RELEASE) is missing - run make build first"; exit 1; }
	@$(MSG) "Flash footprint"
	@sz=$$(find $$HOME/.espressif/tools -name 'xtensa-esp32s3-elf-size' 2>/dev/null | head -1); \
	test -n "$$sz" || { $(ERR) "xtensa-esp32s3-elf-size not found"; exit 1; }; \
	img=$$("$$sz" $(ELF_RELEASE) | awk 'NR==2 {print $$1 + $$2}'); \
	part=$$(awk -F',' '/^factory/ { gsub(/ /, "", $$5); print strtonum($$5) }' $(FW_DIR)/partitions.csv); \
	awk -v i="$$img" -v p="$$part" 'BEGIN { \
		printf "  image   %10.2f MiB\n", i/1048576; \
		printf "  factory %10.2f MiB\n", p/1048576; \
		printf "  used    %9.1f%%  (free %.2f MiB)\n", 100*i/p, (p-i)/1048576; \
		if (i > p) { printf "  IMAGE DOES NOT FIT THE PARTITION\n"; exit 1 } \
		else if (i > 0.85*p) { printf "  less than 15%% headroom left\n" } }'

.PHONY: partitions
partitions: ## Dump the partition table ESP-IDF actually generated
	@$(MSG) "Partition table from the build"
	@bin=$$(find target/$(TARGET)/release/build -path '*partition_table*' -name 'partition-table.bin' 2>/dev/null | head -1); \
	test -n "$$bin" || { $(ERR) "partition-table.bin is missing - run make build first"; exit 1; }; \
	python3 -c "import struct,sys; \
	d=open(sys.argv[1],'rb').read(); \
	t={0:'app',1:'data'}; \
	[print('  {:10} {:5} {:>9} {:>9}  {:6.2f} MiB'.format(e[12:28].rstrip(b'\0').decode(), t.get(e[2],e[2]), hex(struct.unpack('<I',e[4:8])[0]), hex(struct.unpack('<I',e[8:12])[0]), struct.unpack('<I',e[8:12])[0]/1048576)) for e in (d[i:i+32] for i in range(0,len(d),32)) if e[:2]==b'\xaaP']" "$$bin"
	@$(SUB) "espflash writes the table from $(FW_DIR)/partitions.csv - these two must agree"

# ==============================================================================
# OpenAPI
# ==============================================================================

OPENAPI_FILE := packages/api-client/openapi.json
OPENAPI_GEN  := cargo run -q -p $(CORE_CRATE) --features openapi --example openapi

.PHONY: openapi-test
openapi-test: ## Check the OpenAPI document against the router and its own schemas
	@$(MSG) "OpenAPI tests"
	@cargo test -q -p $(CORE_CRATE) --features openapi --test openapi_document --test openapi_routes

.PHONY: openapi
openapi: openapi-test ## Regenerate packages/api-client/openapi.json from the Rust routes
	@$(MSG) "Generating $(OPENAPI_FILE)"
	@$(OPENAPI_GEN) > $(OPENAPI_FILE).tmp && mv $(OPENAPI_FILE).tmp $(OPENAPI_FILE) \
		|| { rm -f $(OPENAPI_FILE).tmp; exit 1; }
	@$(OK) "OpenAPI document generated"

.PHONY: openapi-check
openapi-check: openapi-test ## Fail when the committed OpenAPI document is stale
	@$(MSG) "Checking $(OPENAPI_FILE)"
	@tmp=$$(mktemp); $(OPENAPI_GEN) > "$$tmp" || { rm -f "$$tmp"; exit 1; }; \
	if ! diff -q $(OPENAPI_FILE) "$$tmp" >/dev/null; then \
		diff -u $(OPENAPI_FILE) "$$tmp" | head -40; rm -f "$$tmp"; \
		$(ERR) "$(OPENAPI_FILE) is stale - run make openapi"; exit 1; \
	fi; rm -f "$$tmp"
	@$(OK) "OpenAPI document is current"

# ==============================================================================
# Mobile client
# ==============================================================================

GEN_DIR    := packages/api-client/src/generated
GEN_CARGO  ?= cargo

.PHONY: types
types: ## Regenerate the TypeScript contract from the Rust DTOs
	@$(MSG) "Generating TypeScript contract"
	@rm -rf $(GEN_DIR)
	@log=$$(mktemp); cd crates/core && TS_RS_EXPORT_DIR=../../$(GEN_DIR) \
		$(GEN_CARGO) test -p $(CORE_CRATE) --features ts-export >"$$log" 2>&1 \
		|| { cat "$$log"; rm -f "$$log"; exit 1; }; rm -f "$$log"
	@cd $(GEN_DIR) && for f in *.ts; do \
		n="$${f%.ts}"; printf 'export type { %s } from "./%s";\n' "$$n" "$$n"; \
		done | sort > index.ts
	@$(SUB) "$$(ls $(GEN_DIR)/*.ts | wc -l) files in $(GEN_DIR)"
	@$(OK) "Contract generated"

.PHONY: types-check
types-check: types ## Verify the generated contract still type-checks against the client
	@$(MSG) "Checking contract against the client"
	@yarn typecheck
	@$(OK) "Contract and client agree"

.PHONY: app-install
app-install: ## Install JavaScript dependencies
	@$(MSG) "yarn install"
	@yarn install --immutable

.PHONY: app-start
app-start: types ## Start the Expo dev server
	@$(MSG) "Expo dev server"
	@yarn workspace mobile run start

.PHONY: js-lint
js-lint: ## Lint every yarn workspace
	@$(MSG) "Lint (JavaScript)"
	@yarn lint

.PHONY: js-test
js-test: ## Run JavaScript unit tests
	@$(MSG) "JavaScript tests"
	@yarn test

# ==============================================================================
# Web client & stack
# ==============================================================================

.PHONY: web-build
web-build: types ## Build the browser app into apps/web/dist (what the Caddy image copies)
	@$(MSG) "Building the web client"
	@yarn workspace web run build
	@$(OK) "Built apps/web/dist"

.PHONY: web-start
web-start: types ## Start the Vite dev server
	@$(MSG) "Vite dev server"
	@yarn workspace web run dev

.PHONY: check-stack-env
check-stack-env: ## Verify the stack env carries the Influx settings and iron-vox keys
	@test -f $(DOCKER_ENV) || { $(ERR) "$(DOCKER_ENV) is missing - see make stack-env"; exit 1; }
	@for name in INFLUX_USERNAME INFLUX_PASSWORD INFLUX_ORG INFLUX_BUCKET INFLUX_ADMIN_TOKEN POSTGRES_PASSWORD; do \
		grep -qE "^$$name=.+" $(DOCKER_ENV) || { $(ERR) "$$name is empty in $(DOCKER_ENV)"; exit 1; }; \
	done
	@grep -qE '^INFLUX_READ_TOKEN=.+' $(DOCKER_ENV) \
		&& $(SUB) "read token present - the proxy can query" \
		|| $(WARN) "INFLUX_READ_TOKEN is empty - /influx stays closed until you create it (docker/README.md)"
	@grep -qsE '^IRON_VOX_TOKEN=.+' $(ENV_FILE) $(DOCKER_ENV) \
		|| { $(ERR) "IRON_VOX_TOKEN is empty in $(ENV_FILE) and $(DOCKER_ENV) - make env-tokens writes one"; exit 1; }
	@if grep -qsE '^DEVICE_URL=.+' $(ENV_FILE) $(DOCKER_ENV); then \
		grep -qsE '^API_READ_TOKEN=.+' $(ENV_FILE) $(DOCKER_ENV) \
			|| { $(ERR) "DEVICE_URL is set but API_READ_TOKEN is empty in $(ENV_FILE) and $(DOCKER_ENV)"; exit 1; }; \
	fi
	@$(SUB) "stack env ok"

.PHONY: stack-up
stack-up: check-stack-env web-build ## Build and start the web, telemetry and notification services
	@$(MSG) "Starting the stack"
	@$(COMPOSE) $(if $(wildcard $(ENV_FILE)),--env-file $(ENV_FILE)) --env-file $(DOCKER_ENV) up -d --build --wait --remove-orphans
	@$(SUB) "web     http://localhost:8080"
	@$(SUB) "influx  http://localhost:8086"
	@$(OK) "Stack is up"

backup-init: ## Create the backup repository (needs RESTIC_PASSWORD and a destination)
	@grep -qE '^RESTIC_PASSWORD=.+' $(DOCKER_ENV) || { $(ERR) "RESTIC_PASSWORD is empty in $(DOCKER_ENV)"; exit 1; }
	@grep -qE '^(BACKUP_DIR|RESTIC_REPOSITORY)=.+' $(DOCKER_ENV) \
		|| { $(ERR) "set BACKUP_DIR or RESTIC_REPOSITORY in $(DOCKER_ENV)"; exit 1; }
	@$(COMPOSE_ENV) run --rm --build iron-guard init

backup: ## Take one backup now
	@$(COMPOSE_ENV) exec -T iron-guard iron-guard backup

backup-list: ## List the stored backups
	@$(COMPOSE_ENV) exec -T iron-guard iron-guard list

restore: ## Overwrite both databases from a backup: make restore SNAPSHOT=<id|latest> CONFIRM=yes
	@test -n "$(SNAPSHOT)" || { $(ERR) "SNAPSHOT is missing, see make backup-list"; exit 1; }
	@test "$(CONFIRM)" = yes || { $(ERR) "restore overwrites both databases; add CONFIRM=yes"; exit 1; }
	@$(COMPOSE_ENV) stop iron-vox worker
	@$(COMPOSE_ENV) run --rm iron-guard restore $(SNAPSHOT) --confirm
	@$(COMPOSE_ENV) up -d iron-vox worker
	@$(OK) "Restored $(SNAPSHOT)"

.PHONY: stack-down
stack-down: ## Stop the stack, keeping the Influx data
	@$(MSG) "Stopping the stack"
	@$(COMPOSE) down
	@$(OK) "Stack is down - data volumes kept"

.PHONY: stack-ps
stack-ps: ## Show what the stack is doing
	@$(COMPOSE) ps

.PHONY: stack-logs
stack-logs: ## Follow stack logs (ctrl-c to stop)
	@$(COMPOSE) logs -f --tail 50

.PHONY: stack-env
stack-env: ## Write docker/.env from the example, with fresh secrets
	@test ! -f $(DOCKER_ENV) || { $(ERR) "$(DOCKER_ENV) already exists - refusing to overwrite"; exit 1; }
	@$(MSG) "Creating $(DOCKER_ENV)"
	@cp $(DOCKER_DIR)/.env.example $(DOCKER_ENV)
	@sed -i "s|^POSTGRES_PASSWORD=.*|POSTGRES_PASSWORD=$$(openssl rand -hex 32)|" $(DOCKER_ENV)
	@sed -i "s|^INFLUX_PASSWORD=.*|INFLUX_PASSWORD=$$(head -c 18 /dev/urandom | base64 | tr -d '/+=')|" $(DOCKER_ENV)
	@sed -i "s|^INFLUX_ADMIN_TOKEN=.*|INFLUX_ADMIN_TOKEN=$$(head -c 32 /dev/urandom | base64 | tr -d '/+=')|" $(DOCKER_ENV)
	@$(SUB) "password and admin token generated"
	@$(SUB) "scoped write and read tokens come after the first start - see docker/README.md"
	@grep -qxF '.env' .gitignore 2>/dev/null && $(SUB) "$(DOCKER_ENV) is gitignored" || $(WARN) "add .env to .gitignore"

.PHONY: stack-tokens
stack-tokens: ## List Influx tokens and their permissions, values hidden
	@$(MSG) "Influx tokens"
# The token column is masked on purpose: this target exists to confirm that each
# scoped token carries exactly one permission, not to hand out credentials.
	@$(COMPOSE) exec -T influxdb influx auth list \
		| awk -F'\t' 'BEGIN { OFS = "\t" } { if (NR > 1 && NF >= 3) $$3 = "<hidden>"; print }'

.PHONY: stack-reset
stack-reset: ## Destroy the stack AND the Influx data (make stack-reset CONFIRM=yes)
	@test "$(CONFIRM)" = "yes" || { $(ERR) "this deletes the Influx volume and every token - rerun with CONFIRM=yes"; exit 1; }
	@$(WARN) "destroying the Influx volume, its data and every token"
	@$(COMPOSE) down -v
	@$(OK) "Stack and data removed - the next stack-up re-bootstraps Influx"

# ==============================================================================
# Kubernetes
# ==============================================================================

K8S_VERSION   := 1.33.6
K8S_DIRS      := deploy/base $(patsubst %/,%,$(wildcard deploy/overlays/*/))

.PHONY: k8s-check
k8s-check: ## Render the Kubernetes base and overlays and validate them
	@$(MSG) "Validating Kubernetes manifests"
	@for dir in $(K8S_DIRS); do \
		$(SUB) "$$dir"; \
		out=$$(kustomize build $$dir) || exit 1; \
		printf '%s\n' "$$out" | kubeconform -strict -summary -kubernetes-version $(K8S_VERSION) - || exit 1; \
	done
	@$(OK) "Manifests valid"

.PHONY: k8s-influx-tokens
k8s-influx-tokens: ## Print the influx-scoped-tokens Secret for the cluster in the current kube context
	@scripts/k8s-influx-tokens.sh

.PHONY: k8s-test
k8s-test: ## Run the stack on a throwaway k3d cluster and probe it (heavy: three image builds)
	@$(MSG) "Kubernetes smoke test"
	@GEN_CARGO="$(GEN_CARGO)" scripts/k8s-smoke.sh
	@$(OK) "Smoke test passed"

.PHONY: release
release: ## Pin deploy/base to a release and print the commit and tag commands (make release VERSION=1.2.3)
	@echo "$(VERSION)" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$$' || { $(ERR) "pass VERSION=X.Y.Z"; exit 1; }
	@test "$$(git rev-parse --abbrev-ref HEAD)" = main || { $(ERR) "releases are cut from main"; exit 1; }
	@git diff --quiet && git diff --cached --quiet || { $(ERR) "the tree has uncommitted changes"; exit 1; }
	@! git rev-parse -q --verify "refs/tags/v$(VERSION)" >/dev/null || { $(ERR) "v$(VERSION) already exists"; exit 1; }
	@git fetch -q origin main && test "$$(git rev-parse HEAD)" = "$$(git rev-parse origin/main)" || { $(ERR) "main differs from origin/main; pull or push first"; exit 1; }
	@for image in iron-vox iron-guard aquarium-web; do \
		sed -i "/name: ghcr.io\/robertmon-dev\/$$image$$/{n;s/newTag: .*/newTag: v$(VERSION)/}" deploy/base/kustomization.yaml; \
	done
	@test "$$(grep -c 'newTag: v$(VERSION)$$' deploy/base/kustomization.yaml)" = 3 || { $(ERR) "could not pin all three images in deploy/base/kustomization.yaml"; exit 1; }
	@$(OK) "deploy/base pinned to v$(VERSION)"
	@$(SUB) "git commit -am \"chore(release): v$(VERSION)\""
	@$(SUB) "git tag v$(VERSION) && git push --atomic origin main v$(VERSION)"

# ==============================================================================
# Device smoke test
# ==============================================================================

.PHONY: smoke
smoke: ## Probe a flashed device over HTTP (make smoke IP=192.168.1.50)
	@test -n "$(IP)" || { $(ERR) "pass an address: make smoke IP=192.168.1.50"; exit 1; }
	@$(MSG) "Smoke test against $(IP)"
	@$(SUB) "unsigned -> expecting 401"
	@code=$$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 http://$(IP)/api/telemetry); \
	[ "$$code" = "401" ] || { $(ERR) "got $$code instead of 401"; exit 1; }
	@$(SUB) "wrong key -> expecting 401"
	@$(LOAD_ENV) code=$$(IP=$(IP) DEVICE_KEY=wrong $(DEVICE_REQUEST) --status GET /api/telemetry); \
	[ "$$code" = "401" ] || { $(ERR) "got $$code instead of 401"; exit 1; }
	@$(SUB) "query token -> expecting 401"
	@$(LOAD_ENV) code=$$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://$(IP)/api/events?token=$$API_TOKEN"); \
	[ "$$code" = "401" ] || { $(ERR) "a query token still authorizes: $$code"; exit 1; }
	@$(SUB) "signed -> expecting 200 and a snapshot"
	@$(LOAD_ENV) IP=$(IP) $(DEVICE_REQUEST) GET /api/telemetry | python3 -m json.tool
	@$(SUB) "read key cannot write -> expecting 403"
	@$(LOAD_ENV) code=$$(IP=$(IP) DEVICE_KEY=$$API_READ_TOKEN $(DEVICE_REQUEST) --status PUT /api/sump-light '{"on":false}'); \
	[ "$$code" = "403" ] || { $(ERR) "the read key wrote: $$code"; exit 1; }
	@$(SUB) "SSE -> expecting decrypted telemetry"
	@$(LOAD_ENV) IP=$(IP) timeout 5 $(DEVICE_REQUEST) GET /api/events | head -c 400; echo
	@$(SUB) "override: unsigned -> expecting 401"
	@code=$$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -X PUT \
	  -H 'Content-Type: application/json' -d '{"target":{"profile":"off"}}' \
	  http://$(IP)/api/lighting/override); \
	[ "$$code" = "401" ] || { $(ERR) "got $$code instead of 401"; exit 1; }
	@$(SUB) "override: level above 100 -> expecting 400"
	@$(LOAD_ENV) code=$$(IP=$(IP) $(DEVICE_REQUEST) --status PUT /api/lighting/override \
	  '{"target":{"channels":{"red_pct":150,"green_pct":0,"blue_pct":0,"white_pct":0}}}'); \
	[ "$$code" = "400" ] || { $(ERR) "channel validation is broken: $$code"; exit 1; }
	@$(SUB) "override: set moonlight -> expecting 200"
	@$(LOAD_ENV) IP=$(IP) $(DEVICE_REQUEST) PUT /api/lighting/override \
	  '{"target":{"profile":"moonlight"},"duration_s":60}' | python3 -m json.tool
	@$(SUB) "override: telemetry reports override_active -> expecting true"
	@$(LOAD_ENV) IP=$(IP) $(DEVICE_REQUEST) GET /api/telemetry \
	  | python3 -c 'import json,sys; d=json.load(sys.stdin)["lighting"]; sys.exit(0 if d["override_active"] else 1)' \
	  || { $(ERR) "the override never reached telemetry"; exit 1; }
	@$(SUB) "override: delete -> expecting 204"
	@$(LOAD_ENV) code=$$(IP=$(IP) $(DEVICE_REQUEST) --status DELETE /api/lighting/override); \
	[ "$$code" = "204" ] || { $(ERR) "got $$code instead of 204"; exit 1; }
	@$(SUB) "sump light on for 60 s -> expecting 200"
	@$(LOAD_ENV) code=$$(IP=$(IP) $(DEVICE_REQUEST) --status PUT /api/sump-light '{"on":true,"duration_s":60}'); \
	[ "$$code" = "200" ] || { $(ERR) "got $$code instead of 200"; exit 1; }
	@$(SUB) "sump light off -> expecting 200"
	@$(LOAD_ENV) code=$$(IP=$(IP) $(DEVICE_REQUEST) --status PUT /api/sump-light '{"on":false}'); \
	[ "$$code" = "200" ] || { $(ERR) "got $$code instead of 200"; exit 1; }
	@$(OK) "Smoke test passed"
	@$(WARN) "still manual: secrets in log, slot limit, sensor hot-unplug, 15-min heap drift"

.PHONY: telemetry
telemetry: ## Pretty-print one telemetry snapshot (make telemetry IP=...)
	@test -n "$(IP)" || { $(ERR) "pass an address: make telemetry IP=192.168.1.50"; exit 1; }
	@$(LOAD_ENV) IP=$(IP) $(DEVICE_REQUEST) GET /api/telemetry | python3 -m json.tool

.PHONY: events
events: ## Follow the SSE stream (make events IP=...)
	@test -n "$(IP)" || { $(ERR) "pass an address: make events IP=192.168.1.50"; exit 1; }
	@$(MSG) "SSE stream from $(IP) (Ctrl-C to quit)"
	@$(LOAD_ENV) IP=$(IP) $(DEVICE_REQUEST) GET /api/events

# ==============================================================================
# Clean
# ==============================================================================

.PHONY: clean
clean: ## Remove cargo build artifacts
	@$(MSG) "Cleaning artifacts"
	@cargo clean
	@$(OK) "Clean complete"

.PHONY: clean-idf
clean-idf: ## Also drop the ESP-IDF build tree (forces a full reconfigure)
	@$(WARN) "the next build will rebuild the whole ESP-IDF - several minutes"
	@$(MSG) "Dropping the ESP-IDF build tree"
	@rm -rf target/$(TARGET)/*/build/esp-idf-sys-*
	@$(OK) "Clean complete"
