# Example Compose deployment

A runnable single-host deployment of Kitsune: PostgreSQL, the Rust API server,
and the Next.js frontend, with an optional Caddy profile for automatic TLS.
This is an example topology; `docs/DEPLOYMENT.md` covers hardening, backups,
scaling, and upgrades for real deployments.

## Quickstart

```sh
cd deploy/compose
cp .env.example .env        # fill in POSTGRES_PASSWORD and the public origin
docker compose up -d --build
```

Then open `http://localhost:3000` and complete first-run setup at `/setup`
(organization, admin email, password). The API applies database migrations on
boot; the web container proxies `/api`, `/oauth`, `/health`, and `/ready` to
the API, so only port 3000 is exposed.

## With TLS

Set `PUBLIC_HOSTNAME=ctf.example.org`, `KITSUNE__PUBLIC_ORIGIN=https://ctf.example.org`,
and `KITSUNE__SECURE_COOKIES=true` in `.env`, point DNS at the host, then:

```sh
docker compose --profile tls up -d --build
```

Caddy terminates TLS on 80/443 and proxies to the web service. Web and
database ports stay bound to loopback.

## Layout

| File | Purpose |
|---|---|
| `docker-compose.yml` | db, api, web services; `tls` profile adds Caddy; `scale` profile adds Redis and NATS |
| `Dockerfile.api` | multi-stage Rust build (`SQLX_OFFLINE=true`, committed `.sqlx` cache), slim runtime |
| `Dockerfile.web` | pnpm install + `next build` with `KITSUNE_API_ORIGIN` as a build arg, then `next start` |
| `Caddyfile` | automatic-HTTPS reverse proxy for the `tls` profile |
| `.env.example` | secrets and public-origin template; copy to `.env` |

## Operations

```sh
docker compose ps                          # health of all services
docker compose logs -f api                 # API logs (RUST_LOG controls verbosity)
docker compose exec api kitsune-server --help 2>/dev/null || true
docker compose exec db pg_isready -U "$POSTGRES_USER"
docker compose down                        # stop
docker compose down -v                     # stop and delete all data (destructive)
```

- **Backups:** `docker compose exec db pg_dump -U kitsune kitsune > backup.sql`.
  Also back up the `api-data` volume, which holds the cookie master key in
  `/data`; losing it invalidates all sessions.
- **Upgrades:** rebuild and recreate — `docker compose pull && docker compose up -d --build`.
  Migrations are forward-only and apply on API boot; test against a database
  copy first (see `docs/DEPLOYMENT.md` 7.8).
- **Seeding a demo instance:** `docker compose exec api kit seed` if you build
  the CLI into the image, or run `just seed` from a checkout pointed at the
  same database. Seed credentials are for local development only.
- **Scaling out:** enable the `scale` profile and set `KITSUNE__REDIS_URL` and
  `KITSUNE__NATS_URL` on the api service, then run multiple `api` replicas
  behind a load balancer (`docker compose up -d --scale api=3`).

## Notes

- `KITSUNE_API_ORIGIN` is compiled into the web image's rewrite table as
  `http://api:3001` (container-to-container). Keep the runtime env in sync.
- The example images are not hardened or size-optimized; production images
  should use a standalone Next.js output and a distroless runtime. The
  topology, env contract, and healthchecks are the part meant to carry over.
