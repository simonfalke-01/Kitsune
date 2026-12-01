# Kitsune on Docker Compose

This example runs PostgreSQL, the Kitsune API, and the Next.js web server on
one host. Caddy, Redis, and NATS JetStream are available through profiles.
The competition runbook covers host installs, event preparation, public
rehearsals, and recovery. [Deployment guide](../../docs/DEPLOYMENT.md)

## Start locally

For a disposable stack with the Foxden fixture, run `just start` from
the repository root. `just stop` deletes that project's database and
volumes. Use the following commands for a fresh installation with data you
can keep. [Seeded development stack](../../docs/REFERENCE.md#run-a-disposable-seeded-stack)

From `deploy/compose` on a fresh checkout:

```sh
umask 077
cp -n .env.example .env
```

Set `POSTGRES_PASSWORD` in `.env` to a generated hex password from
`openssl rand -hex 32`. Then build and start the services:

```sh
docker compose config --quiet
docker compose up -d --build --wait
docker compose ps
curl --fail --silent --show-error http://localhost:3000/ready
```

Open [setup](http://localhost:3000/setup) to create the organization and first
administrator. The API applies database migrations during startup. The web
and database host ports bind to loopback. Application traffic reaches the API
over the Compose network.

## Open the public site

Complete first-run setup before exposing the installation. Point DNS at the
host and allow inbound TCP 80 and 443. Set these values in `.env`:

```dotenv
PUBLIC_HOSTNAME=ctf.example.org
KITSUNE__PUBLIC_ORIGIN=https://ctf.example.org
KITSUNE__SECURE_COOKIES=true
```

```sh
docker compose --profile tls up -d --build --wait
curl --fail --silent --show-error https://ctf.example.org/ready
```

Caddy obtains the certificate and forwards HTTPS to the web server. Share
the HTTPS origin with players. Use the configured hostname for login,
passkeys, WebSocket connections, and email links.

## Operations

```sh
docker compose ps
docker compose logs -f db api web
docker compose exec -T db sh -c 'pg_isready -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
docker compose down
```

- Preserve `db-data` for PostgreSQL, `api-data` for installation secrets, and
  `caddy-data` for active certificate state. Back up the database and API
  secrets as a pair. [Backup and restoration](../../docs/DEPLOYMENT.md#backups-and-restoration)
- The `scale` profile starts Redis and NATS JetStream. Apply the API
  environment override to use them. [Scale API and web nodes](../../docs/DEPLOYMENT.md#scale-api-and-web-nodes)
- Install SMTP or identity providers when the competition needs them.
  [Platform configuration](../../docs/DEPLOYMENT.md#2-configure-the-platform)
- Run `kit seed` from a checkout pointed at a separate practice database.
  [Practice deployment](../../docs/DEPLOYMENT.md#rehearse-on-a-separate-database)
- Rehearse new revisions on a database copy before upgrading the event.
  [Updates and rollback](../../docs/DEPLOYMENT.md#updates-and-rollback)

## Files

| File                 | Purpose                                                         |
| -------------------- | --------------------------------------------------------------- |
| `docker-compose.yml` | Database, API, and web baseline with `tls` and `scale` profiles |
| `Dockerfile.api`     | Offline SQLx compilation and non-root API runtime               |
| `Dockerfile.web`     | Pinned pnpm build and non-root Next.js runtime                  |
| `Caddyfile`          | Public HTTPS reverse proxy                                      |
| `.env.example`       | Database credentials and public origin template                 |

Keep `KITSUNE_API_ORIGIN` aligned between the web image build and runtime.
The default is `http://api:3001` inside the Compose network.
