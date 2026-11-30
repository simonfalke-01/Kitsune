# Deployment

This guide covers a single-host Kitsune deployment: PostgreSQL, the Rust API
server, and the Next.js web frontend behind a TLS-terminating reverse proxy.
A runnable containerized variant of the same topology ships as an example in
[`deploy/compose/`](../deploy/compose/README.md) (`docker compose up --build`
with PostgreSQL, API, web, and an optional TLS profile). Helm, Nomad, and
Terraform targets are tracked as milestone 13 work and are not shipped yet.

## Requirements

| Component | Version |
|---|---|
| PostgreSQL | 17 or newer |
| Node.js | 26 or newer (pinned by `engines.node`) |
| pnpm | 10.13.1 (pinned by `packageManager`) |
| Rust | Stable toolchain pinned by `rust-toolchain.toml` |

Redis and NATS are optional. A lean-profile deployment boots without them and
uses in-process defaults; add them only when you scale past one API node.

## 0. Containerized single host (example)

If you prefer containers over bare processes, `deploy/compose/` ships a
runnable example of this same topology: PostgreSQL, the API, and the web
frontend, with a `tls` profile that adds Caddy for automatic HTTPS and a
`scale` profile that adds Redis and NATS. Start from
[`deploy/compose/README.md`](../deploy/compose/README.md):

```sh
cd deploy/compose && cp .env.example .env
docker compose up -d --build          # add --profile tls for HTTPS
```

The sections below remain the reference for hardening, backups, scaling, and
upgrades; the compose file only automates the single-host baseline.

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

## 7. Real-world deployment scenarios

The single-host guide above is the baseline. The sections below cover what a
real deployment adds: hardening, process supervision, managed data services,
scaling, identity, observability, and event-day operations.

### 7.1 Production hardening checklist

Run this before exposing the platform to the internet or to players:

- Serve everything over HTTPS only. Set `KITSUNE__PUBLIC_ORIGIN` to the public
  `https://` origin and `KITSUNE__SECURE_COOKIES=true` on the API.
- Set `KITSUNE_PUBLIC_DEMO=false` on the web build so unauthenticated visitors
  get the login gate instead of the platform shell.
- Bind the API to loopback (`KITSUNE__LISTEN=127.0.0.1:3001`) and let the
  reverse proxy be the only public listener. The same applies to the Next.js
  server (`PORT=3000` on loopback).
- Put the database on a private network or a unix socket; never publish
  PostgreSQL publicly.
- Rotate the database password out of `.env` into a secret manager or a
  systemd `EnvironmentFile` with `0600` permissions. `.env` is for local
  development only.
- Keep `data_dir` private and backed up (see 7.3). Losing the cookie master
  key invalidates all sessions and API tokens.
- Configure a reverse-proxy rate limit on `/api/v1/auth/login`,
  `/api/v1/auth/recovery`, and `/api/v1/setup`.
- Forward websocket upgrades (`/api/v1/realtime/ws`) with `Upgrade` /
  `Connection` headers, or live standings and presence stop updating.

### 7.2 Process supervision with systemd

Run both processes as systemd services so they restart on failure and start on
boot. Example units:

```ini
# /etc/systemd/system/kitsune-api.service
[Unit]
Description=Kitsune API server
After=network.target postgresql.service

[Service]
WorkingDirectory=/opt/kitsune
EnvironmentFile=/etc/kitsune/api.env
ExecStart=/opt/kitsune/target/release/kitsune-server
Restart=on-failure
RestartSec=2
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=/opt/kitsune/data

[Install]
WantedBy=multi-user.target
```

```ini
# /etc/systemd/system/kitsune-web.service
[Unit]
Description=Kitsune web frontend
After=network.target kitsune-api.service

[Service]
WorkingDirectory=/opt/kitsune/web
EnvironmentFile=/etc/kitsune/web.env
ExecStart=/usr/bin/pnpm start
Restart=on-failure
RestartSec=2
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
```

`api.env` holds `KITSUNE__DATABASE_URL`, `KITSUNE__LISTEN`,
`KITSUNE__PUBLIC_ORIGIN`, `KITSUNE__SECURE_COOKIES=true`, `RUST_LOG=info` (or
`kitsune_api=debug` while diagnosing). `web.env` holds `KITSUNE_API_ORIGIN`,
`KITSUNE_PUBLIC_DEMO=false`, and `PORT`/`HOSTNAME` for loopback binding. Use
`systemctl enable --now kitsune-api kitsune-web`.

### 7.3 Managed database and backups

For anything beyond a toy event, use a managed PostgreSQL (RDS, Cloud SQL,
Aurora, Neon, Supabase) or at least a well-run self-managed instance:

- PostgreSQL 17+, with `auto_migrate` left at `true` so schema upgrades apply
  on boot.
- Enable continuous archiving (WAL) and point-in-time recovery. Test a
  restore quarterly, not the day of the event.
- Take a base backup before every upgrade and before the event starts.
- Size `database_max_connections` to the database's limit minus headroom for
  your tooling; each API node opens its own pool. Start at 10 per node on
  small managed instances.
- Back up `data_dir` alongside the database. A database restore without the
  cookie key forces every user to log in again mid-event.

### 7.4 Scaling past one API node

The API is stateless except for sessions, cache, and realtime fanout:

1. Add Redis (`redis_url`, `redis_namespace`) for shared cache and session
   state.
2. Add NATS JetStream (`nats_url`, `nats_namespace`) so realtime events
   (`/api/v1/realtime/ws`) fan out across nodes.
3. Run two or more `kitsune-server` replicas behind the reverse proxy with
   `KITSUNE__LISTEN` on each host's loopback or pod address.
4. Keep `KITSUNE__SECURE_COOKIES=true` and the same `data_dir` cookie key on
   every node (ship it from your secret manager; do not let each node generate
   its own).
5. The Next.js frontend is stateless after build; run one replica per API
   replica or a single web tier in front of all API nodes. `KITSUNE_API_ORIGIN`
   must point at a load-balanced API address, consistently at build time and
   runtime.

### 7.5 Identity and email in production

- Local accounts work out of the box via `/setup`. Add OIDC and/or SAML
  providers through the admin Settings pages (`identity_manage` permission);
  set `oidc_trusted_origins` / `saml_trusted_origins` to the exact redirect
  origins your IdP uses.
- Configure `smtp` before relying on email verification or account recovery.
  Without it the server boots but those flows warn and fail closed.
- OAuth clients for machine access are managed under Settings as well.

### 7.6 Observability

- Liveness and readiness: `GET /health` and `GET /ready` on the API (proxied
  through the web origin at `/health` and `/ready`). Use them for load
  balancer and systemd probes. `/ready` reports dependency-level readiness, so
  alert on it, not just `/health`.
- Logs: the server logs structured `tracing` output to stdout; control
  verbosity with `RUST_LOG` (default `info`). Ship stdout to your log
  aggregator; do not log to files on the host.
- There is no Prometheus endpoint yet; rely on proxy metrics, database
  metrics, and `/ready` for capacity signals.
- During an event, watch database connections, websocket connection count,
  and submission latency. The admin Live page shows platform health and the
  audit log shows every administrative action.

### 7.7 Event-day runbook

1. Days before: deploy the release to a staging copy of the production
   database, run the verification gates from section 6, and rehearse a
   restore.
2. Load content: create the event and challenges in the admin UI, or seed a
   practice instance with `just seed` (`kit seed`) — it creates the `foxden`
   organization, the `owner@kitsune.test` account, demo teams, one event, and
   a deterministic solve history including challenges the owner team has not
   solved. Seed credentials are for local development only; change them
   before any shared instance.
3. Go-live: flip the event to `live` from admin Live operations; the scoreboard
   and realtime updates follow automatically.
4. During: use Announcements for player-facing updates, Submissions and Audit
   to investigate, and Reviews for manual grading. Freeze the scoreboard from
   the event controls if scoring must pause; the UI states frozen state
   explicitly.
5. After: export the scoreboard image from the Scoreboard page, take a final
   database backup, and archive the audit log.

### 7.8 Upgrades and rollback

- Migrations are forward-only and applied on boot. Never run two different
  versions against the same database at once; during a rolling upgrade keep
  the schema compatible or drain old nodes first.
- Upgrade order: database backup, new API binary (it migrates on boot), then
  the web build. Regenerate `web/openapi.json` and
  `web/src/lib/api/schema.d.ts` from the new server so the client matches.
- Rollback is a database restore to the pre-upgrade backup plus the previous
  binaries; the cookie key in `data_dir` must come from the same backup set.

### 7.9 Sizing reference

| Scale | API nodes | Database | Redis/NATS |
|---|---|---|---|
| Workshop, < 100 players | 1 | 2 vCPU / 4 GB | not needed (lean profile) |
| Club CTF, 100-500 players | 1-2 | 4 vCPU / 8 GB | recommended |
| Public CTF, 500-5000 players | 2-4 | 8 vCPU / 16 GB+ | required |
| Multi-region or > 5000 players | 4+ behind LB | managed cluster | required, multi-region NATS |

Memory is dominated by the Next.js server and the database connection pool;
the API binary itself is small. Realtime websockets are the first resource to
saturate under load — watch `/ready` and connection counts.
