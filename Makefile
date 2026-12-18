.DEFAULT_GOAL := help
.PHONY: help setup setup-app setup-ext setup-fixture run run-fixture \
        build-ext watch-ext test test-app test-ext dmg \
        analyze format check clean

APP := apps/flask
EXT := extensions/vscode-flask-bridge
FIXTURE := fixtures/sample_app

help: ## Lista os comandos
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}'

setup: setup-app setup-ext setup-fixture ## Instala todas as dependências

setup-app: ## Baixa as dependências Rust do app Flask
	cd $(APP) && cargo fetch

setup-ext: ## pnpm install da extensão VS Code
	cd $(EXT) && pnpm install

setup-fixture: ## flutter pub get do sample_app
	cd $(FIXTURE) && flutter pub get

run: ## Roda o app Flask no macOS
	cd $(APP) && cargo run

run-fixture: ## Roda o sample_app (app inspecionado) no macOS
	cd $(FIXTURE) && flutter run -d macos

build-ext: ## Compila a extensão VS Code
	cd $(EXT) && pnpm run build

watch-ext: ## Compila a extensão em modo watch
	cd $(EXT) && pnpm exec tsc -p tsconfig.json --watch

test: test-app test-ext ## Testes unitários (app + extensão)

test-app: ## Testes do app (unitários + integração contra VM Service e bridge reais em processo)
	cd $(APP) && cargo test

dmg: ## Gera target/dist/Flask-<versão>.dmg (assina se FLASK_SIGN_IDENTITY estiver definido)
	$(APP)/packaging/macos/build-dmg.sh

test-ext: ## Testes da extensão (vitest)
	cd $(EXT) && pnpm test

analyze: ## clippy no app e flutter analyze no fixture
	cd $(APP) && cargo clippy --all-targets -- -D warnings
	cd $(FIXTURE) && flutter analyze

format: ## cargo fmt no app e dart format no fixture
	cd $(APP) && cargo fmt
	dart format $(FIXTURE)/lib

check: analyze test ## Análise + testes

clean: ## Limpa artefatos de build
	cd $(APP) && cargo clean
	cd $(FIXTURE) && flutter clean
	rm -rf $(EXT)/out
