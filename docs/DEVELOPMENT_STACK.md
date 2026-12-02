# Develop against the infrastructure

These recipes use a disposable development environment from a Kitsune
checkout. For an event installation, use the
[release CLI](DEPLOYMENT.md#install-the-release-cli).

## Run a native API and web build

Install PostgreSQL 17 or later, the pinned Rust toolchain, Node.js 26 or
later, pnpm 10.13.1, and the tools required by
[local development](REFERENCE.md#work-on-kitsune-locally).

Create a dedicated local PostgreSQL role and database. Use development-only
credentials. The example assumes a Linux checkout and a local PostgreSQL
service.

```sh
sudo -u postgres createuser --pwprompt kitsune_dev
sudo -u postgres createdb --owner=kitsune_dev kitsune_dev
SQLX_OFFLINE=true cargo build --release --locked -p kitsune-server -p kitsune-cli
pnpm install --frozen-lockfile
just book
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 pnpm --dir web build
```

Set `KITSUNE__DATABASE_URL` to the local database URL. Percent-encode any
reserved characters in the password. Run the built API and web processes in
separate terminals.

```sh
KITSUNE__LISTEN=127.0.0.1:3001 \
KITSUNE__PUBLIC_ORIGIN=http://localhost:3000 \
  ./target/release/kitsune-server
```

```sh
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 \
  pnpm --dir web start --hostname 127.0.0.1 --port 3000
```

Use the same `KITSUNE_API_ORIGIN` at build time and runtime. Next.js compiles
its proxy rewrites at build time. It uses the runtime origin for server
requests. Check readiness at `http://localhost:3000/ready` and the book at
`http://localhost:3000/docs`.

## Test SMTP delivery

Use a dedicated relay or mail sink with mailboxes you control. For example,
set the following keys in the local API process environment, using the host
and trusted TLS certificate of your development relay.

```dotenv
KITSUNE__FEATURES__SMTP=true
KITSUNE__SMTP__RELAY=smtp.example.org
KITSUNE__SMTP__PORT=587
KITSUNE__SMTP__SECURITY=start_tls
KITSUNE__SMTP__FROM=ctf@example.org
```

For an authenticated relay supply `KITSUNE__SMTP__USERNAME` and
`KITSUNE__SMTP__PASSWORD` together. Use a protected environment file for
local credentials. A Compose service can import the file through an
`env_file` override. For example, create `compose.smtp-dev.yml` in
`deploy/compose` with the absolute path to your private environment file.

```yaml
services:
  api:
    env_file:
      - /path/to/smtp-dev.env
```

```sh
docker compose -f docker-compose.yml -f compose.smtp-dev.yml up -d api
```

Test registration and account recovery against the development instance.
Confirm delivered links use its configured public origin. The recovery
endpoint returns a generic response. Check the actual mailbox to verify
delivery. [SMTP configuration](CONFIGURATION.md#smtp)

## Test a manually mounted Git source

For a test API run directly from a checkout, set an environment-specific
`kit.toml` in the server's working directory. Use the UUID of an existing
development event and a local repository the API process can read.

```toml
[challenge_sources."018f42ca-7e30-7fc1-a67d-abcd12345678"]
repository = "/path/to/dev-source"
branch = "release"
```

For a signed GitHub push fixture, add the numeric `github_repository_id` to
the same table. The corresponding API environment variable is
`KITSUNE_GIT_WEBHOOK_018F42CA7E307FC1A67DABCD12345678`. For a fixture with
`verification.secret: PAPER_TRAIL_FLAG`, use
`KITSUNE_IMPORT_018F42CA7E307FC1A67DABCD12345678_PAPER_TRAIL_FLAG`.
Substitute the test UUID as uppercase hexadecimal without hyphens. Keep
test signing values and answers in a private file read by the API process.

For the Compose development stack, mount the local Git mirror and server
configuration read-only and use a protected environment file.

```yaml
services:
  api:
    working_dir: /data
    env_file:
      - /path/to/challenge-dev.env
    volumes:
      - /path/to/kit.toml:/data/kit.toml:ro
      - /path/to/dev-source:/challenge-source:ro
```

Set `repository = "/challenge-source"` in the mounted configuration. The API
image runs as UID 10001. Give it read access and configure Git to trust that
specific folder through `safe.directory=/challenge-source` when using a
mirror owned by a different UID.
[CLI-managed challenge sources](CHALLENGE_RELEASES.md#configure-a-git-source)

## Rehearse recovery between development stacks

This exercise verifies that database state and API installation secrets are
recoverable together. Use a development Compose project where the source
database has an organizer and at least one event. Run from
`deploy/compose`, and make sure the database migrations have completed.
The commands use the checkout's Compose environment file.

```sh
umask 077
docker compose exec -T db pg_dump -Fc -U kitsune -d kitsune > practice.dump
docker compose exec -T api tar -C /data -cf - secrets > practice-secrets.tar
docker compose exec -T db pg_restore --list < practice.dump
tar -tf practice-secrets.tar
```

Use the PostgreSQL user and database set in the source project. These files
contain protected development data. Keep them together and keep access
restricted.

Create `compose.restore-dev.yml` beside the source manifest. Docker Compose
2.30 or later supports the port overrides below. Choose unused ports.

```yaml
services:
  db:
    ports: !override ["127.0.0.1:15432:5432"]
  web:
    ports: !override ["127.0.0.1:13000:3000"]
  api:
    environment:
      KITSUNE__PUBLIC_ORIGIN: http://localhost:13000
```

Use the same application images and a different Compose project name.
Verify that the project name, ports, and named volumes identify the
new rehearsal project before restoring. Keep its API stopped during
recovery, and use a fresh destination database.

```sh
restore_compose() {
  docker compose --project-name kitsune-restore \
    -f docker-compose.yml -f compose.restore-dev.yml "$@"
}

restore_compose up -d --wait db
restore_compose exec -T db pg_restore --exit-on-error --no-owner \
  -U kitsune -d kitsune < practice.dump
restore_compose run --rm --no-deps -T api tar -C /data -xf - < practice-secrets.tar
restore_compose up -d --wait
```

Open `http://localhost:13000/ready`, sign in to the recovered organizer
account, and compare the event list and standings. For real installations, see
[the recovery workflow](DEPLOYMENT.md#backups-and-restoration).
