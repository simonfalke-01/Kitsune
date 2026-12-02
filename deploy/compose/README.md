# Docker Compose for Kitsune development

These checkout-based recipes run PostgreSQL, the Kitsune API, and Next.js
for development. For event deployments, start with the release CLI.
[Deployment guide](../../docs/DEPLOYMENT.md)

## Start locally

For a disposable stack with the Foxden fixture, run `just start` from
the repository root. `just stop` deletes that project's database and
volumes. Use the following commands to build a local development stack
with data you can keep between sessions. [Seeded development stack](../../docs/REFERENCE.md#run-a-disposable-seeded-stack)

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

## Inspect and stop the development stack

```sh
docker compose ps
docker compose logs -f db api web
docker compose exec -T db sh -c 'pg_isready -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
docker compose down
```

- Preserve `db-data` for PostgreSQL and `api-data` for installation secrets.
  Back up the database and API
  secrets as a pair. [Backup and restoration](../../docs/DEPLOYMENT.md#backups-and-restoration)
- The `scale` profile starts Redis and NATS JetStream. Apply the API
  environment override to use them. [Scale API and web nodes](../../docs/DEPLOYMENT.md#scale-api-and-web-nodes)
- Install SMTP or identity providers when the competition needs them.
  [Server configuration](../../docs/CONFIGURATION.md)
- Run `kit seed` from a checkout pointed at a separate practice database.
  [Seeded development stack](../../docs/REFERENCE.md#run-a-disposable-seeded-stack)
- Rehearse new revisions on a database copy before upgrading the event.
  [Updates and rollback](../../docs/DEPLOYMENT.md#updates-and-rollback)

## Files

| File                 | Purpose                                                         |
| -------------------- | --------------------------------------------------------------- |
| `docker-compose.yml` | Database, API, and web baseline with the `scale` profile        |
| `Dockerfile.api`     | Offline SQLx compilation and non-root API runtime               |
| `Dockerfile.web`     | Pinned pnpm build and non-root Next.js runtime                  |
| `.env.example`       | Database credentials and public origin template                 |

Keep `KITSUNE_API_ORIGIN` aligned between the web image build and runtime.
The default is `http://api:3001` inside the Compose network.
