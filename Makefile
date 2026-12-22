.DEFAULT_GOAL := help
.PHONY: help setup setup-app setup-ext run \
        build-ext package-ext install-ext watch-ext test test-app test-ext dmg release \
        analyze format check clean

APP := apps/flask
EXT := extensions/vscode-flask-bridge
EXT_STAGE := $(CURDIR)/target/ext-stage

help: ## Lista os comandos
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}'

setup: setup-app setup-ext ## Instala todas as dependências

setup-app: ## Baixa as dependências Rust do app Flask
	cd $(APP) && cargo fetch

setup-ext: ## pnpm install da extensão VS Code
	cd $(EXT) && pnpm install

run: ## Roda o app Flask no macOS
	cd $(APP) && cargo run

build-ext: ## Compila a extensão VS Code
	cd $(EXT) && pnpm run build

# Empacota num diretório limpo com `npm install --omit=dev` porque o vsce não entende o node_modules do pnpm.
package-ext: build-ext ## Empacota a extensão em target/ext-stage/flask-bridge.vsix
	rm -rf $(EXT_STAGE) && mkdir -p $(EXT_STAGE)
	cp $(EXT)/package.json $(EXT_STAGE)/ && cp -R $(EXT)/out $(EXT_STAGE)/out
	cd $(EXT_STAGE) && npm install --omit=dev --no-package-lock --silent \
		&& npx --yes @vscode/vsce package --skip-license --allow-missing-repository -o flask-bridge.vsix

install-ext: package-ext ## Instala/atualiza a extensão no VS Code com a build local
	code --install-extension $(EXT_STAGE)/flask-bridge.vsix --force
	@echo "Recarregue o VS Code (Developer: Reload Window) para ativar a nova versão."

watch-ext: ## Compila a extensão em modo watch
	cd $(EXT) && pnpm exec tsc -p tsconfig.json --watch

test: test-app test-ext ## Testes unitários (app + extensão)

test-app: ## Testes do app (unitários + integração contra VM Service e bridge reais em processo)
	cd $(APP) && cargo test

dmg: ## Gera target/dist/Flask-<versão>.dmg (assina se FLASK_SIGN_IDENTITY estiver definido)
	$(APP)/packaging/macos/build-dmg.sh

release: ## Builda o .dmg (e o .vsix se a extensão mudou), cria a tag v<versão> e publica a release (gh)
	scripts/release.sh

test-ext: ## Testes da extensão (vitest)
	cd $(EXT) && pnpm test

analyze: ## clippy no app
	cd $(APP) && cargo clippy --all-targets -- -D warnings

format: ## cargo fmt no app
	cd $(APP) && cargo fmt

check: analyze test ## Análise + testes

clean: ## Limpa artefatos de build
	cd $(APP) && cargo clean
	rm -rf $(EXT)/out
