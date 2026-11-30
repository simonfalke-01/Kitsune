# Deployment

This guide covers a single-host Kitsune deployment: PostgreSQL, the Rust API
server, and the Next.js web frontend behind a TLS-terminating reverse proxy.
Orchestrated targets (Compose, Helm, Nomad) are tracked as milestone 13 work
and are not shipped yet.

## Requirements

| Component | Version |
|---|---|
| PostgreSQL | 17 or newer |
| Node.js | 26 or newer (pinned by `engines.node`) |
| pnpm | 10.13.1 (pinned by `packageManager`) |
| Rust | Stable toolchain pinned by `rust-toolchain.toml` |

Redis and NATS are optional. A lean-profile deployment boots without them and
uses in-process defaults; add them only when you scale past one API node.

## 1. Database

Provision a PostgreSQL instance and an empty database. The server applies all
embedded migrations on boot (`auto_migrate` defaults to true), so the database
must start empty or at a known Kitsune schema version.

```sh
docker run -d --name kitsune-pg \
  -e POSTGRES_USER=kitsune -e POSTGRES_PASSWORD=<password> -e POSTGRES_DB=kitsune \
  -p 127.0.0.1:5432:5432 postgres:17-alpine
```

Point the server at it with `database_url` (see configuration below).

## 2. API server

Build and run the server binary.

```sh
cargo build --release -p kitsune-server
KITSUNE__DATABASE_URL=postgres://kitsune:<password>@127.0.0.1:5432/kitsune \
KITSUNE__LISTEN=127.0.0.1:3001 \
KITSUNE__PUBLIC_ORIGIN=https://ctf.example.org \
KITSUNE__SECURE_COOKIES=true \
  ./target/release/kitsune-server
```

### Configuration

Configuration layers, later sources winning: built-in defaults, `kit.toml` or
`config.*` in the working directory, then environment variables. Environment
keys use the `KITSUNE__` prefix with a double underscore separator, for example
`KITSUNE__DATABASE_URL`.

| Key | Default | Purpose |
|---|---|---|
| `profile` | `lean` | `lean` boots with no external services; `full` enables every subsystem |
| `features` | profile default | Per-feature overrides when present |
| `database_url` | `postgres://kitsune:kitsune@127.0.0.1:5432/kitsune` | PostgreSQL connection string |
| `listen` | `0.0.0.0:3000` | API bind address |
| `database_max_connections` | `20` | Pool size |
| `data_dir` | `data` | Stores the generated cookie master key; back it up and keep it private |
| `secure_cookies` | `false` | Set `true` when serving over HTTPS |
| `auto_migrate` | `true` | Applies embedded migrations on boot |
| `public_origin` | `http://localhost:3000` | External origin used in emails, OAuth, and SAML |
| `oidc_trusted_origins` | empty | Trusted OIDC redirect origins |
| `saml_trusted_origins` | empty | Trusted SAML assertion origins |
| `redis_url` | absent | Enables the scaled Redis cache adapter |
| `redis_namespace` | `kitsune` | Key namespace for multi-tenant Redis |
| `nats_url` | absent | Enables JetStream cross-node realtime fanout |
| `nats_namespace` | `kitsune` | JetStream subject namespace |
| `smtp` | absent | Outbound email; the platform degrades with an explicit warning instead of blocking boot when it is missing |

The cookie master key is generated into `data_dir` on first boot. Losing it
invalidates every session, passkey challenge, and API token derived from it.

## 3. Web frontend

The frontend is a standalone Next.js server that proxies API traffic to the
API server. `KITSUNE_API_ORIGIN` must be set consistently at build time (it is
compiled into the rewrite table) and at runtime (it drives server-side
fetches).

```sh
pnpm install --frozen-lockfile
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 pnpm --dir web build
KITSUNE_PUBLIC_DEMO=false KITSUNE_API_ORIGIN=http://127.0.0.1:3001 pnpm --dir web start
```

`KITSUNE_PUBLIC_DEMO` defaults to enabled, which serves the platform shell to
unauthenticated visitors. Set it to `false` in every real deployment so the
login gate and server-side session bootstrapping take effect.

## 4. Reverse proxy

Terminate TLS in front of both processes. A typical topology routes one public
host through the Next.js server and lets its rewrites forward `/api`, `/oauth`,
`/health`, and `/ready` to the API. WebSocket and SSE upgrade headers must
pass through for realtime updates.

```nginx
server {
    listen 443 ssl;
    server_name ctf.example.org;

    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto https;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
    }
}
```

Set `KITSUNE__SECURE_COOKIES=true` and `KITSUNE__PUBLIC_ORIGIN` to the public
HTTPS origin. Use the `/health` and `/ready` endpoints for load-balancer
probes.

## 5. First-run setup

With the stack running, complete setup once through `https://<host>/setup` or
`POST /api/v1/setup` with an organization name, slug, administrator email, and
a 12 to 128 character password. That account owns the organization and can
create events, challenges, and further organizers. No external services are
required to reach this point.

## 6. Verification

The same gates CI runs should pass on the deployment candidate.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features        # needs a reachable PostgreSQL
cargo run -p kitsune-cli -- openapi --output web/openapi.json
pnpm lint
pnpm check
pnpm test
pnpm build
```

## Operational notes

- **Backups:** PostgreSQL is the source of truth. Back up the database and the
  `data_dir` cookie key together.
- **Upgrades:** migrations are forward-only and apply automatically on boot;
  run the new binary against a copy of the database first. Generated API
  artifacts (`web/openapi.json`, `web/src/lib/api/schema.d.ts`) must match the
  shipped server, which the CI diff check enforces.
- **Scaling:** a second API node requires `redis_url` and `nats_url` so caches
  and realtime events stay coherent across nodes.
- **Email:** the platform boots without SMTP and degrades with an explicit
  warning. Configure SMTP before you rely on account recovery email.
