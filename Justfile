set dotenv-load := true

development_stack := "env POSTGRES_USER=kitsune POSTGRES_PASSWORD=kitsune-development POSTGRES_DB=kitsune KITSUNE__PUBLIC_ORIGIN=http://localhost:3000 KITSUNE__SECURE_COOKIES=false docker compose --env-file /dev/null --project-name kitsune-dev --file deploy/compose/docker-compose.yml --file deploy/compose/docker-compose.dev.yml"

default:
  @just --list

[doc("Start and seed a disposable PostgreSQL, API, and web stack")]
start:
  {{development_stack}} up --detach --wait db
  {{development_stack}} run --build --rm --no-deps seed
  {{development_stack}} up --detach --build --wait api web

[doc("Remove the disposable development stack and permanently delete its data")]
stop:
  {{development_stack}} down --volumes --remove-orphans

dev:
  pnpm --dir web dev

serve:
  cargo run -p kitsune-server

test:
  cargo test --workspace
  pnpm test

format:
  cargo fmt --all
  pnpm format

lint:
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --all-features -- -D warnings
  pnpm lint
  pnpm check


load:
  cargo run --manifest-path tests/load/Cargo.toml --release

build:
  cargo build --workspace --all-features
  pnpm build

openapi:
  cargo run -p kitsune-cli -- openapi --output web/openapi.json

[doc("Build the mdBook documentation for the local web app")]
book:
  sh docs/build-book.sh

seed:
  cargo run -p kitsune-cli -- seed
