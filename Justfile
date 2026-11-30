set dotenv-load := true

default:
  @just --list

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

seed:
  cargo run -p kitsune-cli -- seed
