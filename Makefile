COMPOSE ?= docker compose

.DEFAULT_GOAL := help

.PHONY: help up down logs test-api lint-api lint-web build-web test-e2e smoke smoke-stack backup check ci

help: ## Hien thi danh sach cac target kha dung
	@grep -E '^[a-zA-Z0-9_-]+:.*?## .*$$' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  %-12s %s\n", $$1, $$2}'

up: ## Khoi dong stack container o che do nen
	$(COMPOSE) up -d

down: ## Dung cac container (giu nguyen volumes va du lieu)
	$(COMPOSE) down

logs: ## Xem log he thong theo thoi gian thuc
	$(COMPOSE) logs -f

test-api: ## Chay test API Rust (can DATABASE_URL voi user duoc tao database; hoac dung: make ci JOB=api)
	cd apps/api && cargo test --locked

lint-api: ## Kiem tra API Rust: rustfmt va clippy strict (0 warning)
	cd apps/api && cargo fmt --check && cargo clippy --locked --all-targets --all-features -- -D warnings

lint-web: ## Kiem tra frontend: ESLint (0 warning), Prettier, tsc
	npm --prefix apps/web run lint
	npm --prefix apps/web run format:check
	npm --prefix apps/web run typecheck

build-web: ## Bien dich frontend SPA cho production
	npm --prefix apps/web run build

test-e2e: ## Chay kiem thu giao dien E2E Playwright
	cd apps/web && npx playwright test

smoke: ## Chay bo kiem thu smoke test API va quy trinh nghiep vu
	bash scripts/e2e-smoke.sh

smoke-stack: ## Smoke test stack docker compose dang chay (nginx + backend Rust + Reverb), xem scripts/stack-smoke.py
	@set -a; [ -f .env ] && . ./.env; set +a; \
	STACK_WEB_URL=http://localhost:$${FRONTEND_PORT:-3000} STACK_API_URL=http://localhost:$${API_PORT:-8000} \
	STACK_REVERB=localhost:$${REVERB_PORT:-8080} python3 scripts/stack-smoke.py

backup: ## Chay sao luu database va storage volume vao thu muc backups
	bash infra/backup/backup.sh

check: lint-api test-api lint-web build-web ## Chay toan bo cac buoc kiem tra (lint-api, test-api, lint-web, build-web)

ci: ## Chay CI Forgejo o local (can forgejo-runner va Docker); mot job: make ci JOB=api
	forgejo-runner exec --env-file /dev/null -i -self-hosted $(if $(JOB),-j $(JOB))
