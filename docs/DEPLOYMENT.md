# Deploy and run a Kitsune competition

On a single host, the Kitsune stack runs Next.js, the API, and PostgreSQL.
For public HTTPS, configure Caddy on the host to forward traffic to the
loopback web listener. For local use, open that listener directly.
[Quick start](QUICKSTART.md)

```mermaid
flowchart TB
    accTitle: Single-host Kitsune deployment
    accDescr: Public HTTPS reaches host Caddy, which forwards to the loopback Next.js listener. Next.js forwards API and realtime traffic to the Kitsune API on the private Compose network. The API connects to PostgreSQL.
    public["Players and organizers"]
    subgraph host["Deployment host"]
        local["Local browser"]
        caddy["Caddy (managed on the host)"]
        subgraph compose["Kitsune Compose project"]
            web["Next.js web"]
            api["Kitsune API"]
            db[("PostgreSQL")]
            web -->|"API and realtime on api:3001"| api
            api -->|"db:5432"| db
        end
    end
    public -->|"HTTPS port 443"| caddy
    caddy -->|"127.0.0.1:3000"| web
    local -->|"localhost:3000"| web
```

The diagram uses the default web port. The CLI-created stack keeps the API
and database ports inside Compose. With Lean, the API runs its cache and event
bus in process. The Scale profile adds private Redis and NATS JetStream
services. [Scale API and web nodes](#scale-api-and-web-nodes)

| Capability                                                                               | Deployment status                                                                                                                                                                |
| ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Jeopardy                                                                                 | Available through the player and organizer web app. Start here for a live competition                                                                                            |
| Local accounts, passkeys, and TOTP                                                       | Available on the main stack. Use the real browser origin when configuring them                                                                                                   |
| Email verification and recovery                                                          | Configure SMTP and test both flows before opening registration                                                                                                                   |
| OIDC and signed SAML sign-in                                                             | Enable external auth and configure providers in Settings                                                                                                                         |
| Git-authored challenge sources                                                           | Validate with `kit challenge validate`. Managed build, preview, publication, and runtime provisioning are under implementation. [Challenge release guide](CHALLENGE_RELEASES.md) |
| King of the Hill, Attack/Defense, and workshops                                          | Core mode support exists. Event operation beyond the Jeopardy workflow is under implementation                                                                                   |
| File uploads, S3, Discord, migration, automation execution, plugin installs, and Grafana | Track availability in the [milestone ledger](plan/MILESTONES.md) before making these dependencies for an event                                                                   |
| Rootless Podman, Helm, Terraform, and raw Kubernetes platform deployment                 | The repository currently ships Compose recipes and a host-based setup. The other platform targets are tracked in milestone 13. [Milestones](plan/MILESTONES.md)                  |

## 1. Start the stack

### Create a local stack with `kit`

Install Docker with the Compose plugin (version 2.30 or later). From a published
Kitsune release, download `kit-linux-x86_64.tar.gz` and `SHA256SUMS` to the
same directory, then run the commands below. If the image packages are
private, run `docker login ghcr.io` before initializing the instance.

```sh
sha256sum --check SHA256SUMS
tar -xzf kit-linux-x86_64.tar.gz
install -Dm0755 kit "$HOME/.local/bin/kit"
kit init ./my-event
kit up --directory ./my-event
kit doctor --directory ./my-event
```

Keep `$HOME/.local/bin` on your PATH. The release binary supplies the
matching GHCR image digests. `kit init` pulls both images before creating the
instance directory. For images already loaded locally, pass `--skip-pull`
with `--api-image` and `--web-image` to select their tags or digests. Build
the web image with `KITSUNE_API_ORIGIN=http://api:3001`.

Run `kit init` in a terminal for guided setup. Choose the new instance
directory, web port, and whether to configure a public HTTPS origin. Choose
**Lean** for the built-in cache and event bus or **Scale** to run Redis and
NATS JetStream alongside Kitsune. The scale services use private Compose
network addresses and persistent volumes. `kit up` starts the services
selected during setup and waits for them to be healthy.

For a scripted scale installation, pass the choices directly:

```sh
kit init ./my-event --yes --profile scale --port 3000
kit up --directory ./my-event
```

CI builds images for pull requests and main. Publishing a GitHub release with
the tag `v<version>` pushes both images to GHCR and attaches the binary and
checksums to the release. The tag must match the Cargo workspace and web
package versions. A manual workflow run produces a test artifact in Actions
without pushing any Docker images.

`kit init` writes `kit.toml`, `compose.yaml`, a private `.env` with a
generated database password, and a private `.challenge.env` for
[challenge source settings](CHALLENGE_RELEASES.md#set-up-challenge-delivery).
Pick a new directory for each installation.
Pick a free web port with `kit init --port` if port 3000 is occupied. The
generated stack keeps database and API ports inside the Compose network and
binds the web port to loopback.

For public HTTPS, add `--public-origin https://ctf.example.org` when running
`kit init`. The CLI enables secure cookies and reports the loopback web
upstream. After completing first-run setup, edit and reload the Caddyfile on
your host. Configure the public hostname to use that upstream.

Create the first administrator after the instance is ready. Pipe the owner
password from your password manager or use a silent shell prompt. For example,
in Bash:

```bash
read -r -s -p 'Owner password: ' kit_owner_password
printf '\n'
printf '%s\n' "$kit_owner_password" | kit admin create --directory ./my-event \
  --organization-name 'Example CTF' --organization-slug example-ctf \
  --display-name 'Event Organizer' --email organizer@example.org
unset kit_owner_password
kit doctor --directory ./my-event
```

Use the organization slug and the new credentials to sign in at the
configured origin. Local instances use `http://localhost:3000` by default.

### Single host with Docker Compose

Use a host with Docker Engine, BuildKit, and the Docker Compose plugin. Allow
outbound registry access for the first build. Keep TCP 5432, 3000, and 3001
private. PostgreSQL and web ports in the example bind to loopback. The API
is reachable inside the Compose network.

From the repository root, create the Compose environment file on a fresh checkout:

```sh
cd deploy/compose
umask 077
cp -n .env.example .env
```

Generate a password with `openssl rand -hex 32` and save it as
`POSTGRES_PASSWORD` in `.env`. Hex characters work directly in the PostgreSQL
connection URL assembled by Compose. The database volume retains the password
from its initialization. Change the PostgreSQL role password as part of any
later credential rotation.

```sh
docker compose config --quiet
docker compose up -d --build --wait
docker compose ps
curl --fail --silent --show-error http://localhost:3000/ready
```

Open [first-run setup](http://localhost:3000/setup) using `localhost` so the
browser origin matches the example configuration. Watch startup logs with
`docker compose logs -f db api web`. A cold image build takes longer than
starting prebuilt images.

### Public hostname and TLS

Point the public hostname at the host and allow inbound TCP 80 and 443 for
Caddy and certificate issuance. Configure these values in `deploy/compose/.env`
before the first public launch:

```dotenv
KITSUNE__PUBLIC_ORIGIN=https://ctf.example.org
KITSUNE__SECURE_COOKIES=true
```

Complete first-run setup on loopback before enabling public ingress, or
restrict access to `/setup` at your edge until your organizer account exists.
Sign in again at the public hostname after changing origin and cookie policy.

```sh
docker compose up -d --build --wait
docker compose ps
```

Edit and reload your host's Caddyfile for the public hostname. Set the upstream
to the loopback web listener at `127.0.0.1:3000`. The host proxy handles TLS and
any redirect from HTTP to HTTPS. Verify `https://ctf.example.org/ready` before
sharing the hostname with players.

### Host-based deployment

Install PostgreSQL 17 or later, Node.js 26 or later, pnpm 10.13.1, and the Rust
toolchain pinned in `rust-toolchain.toml`. The API build also needs a native
linker, `pkg-config`, and OpenSSL development headers. On Debian-family hosts,
install `build-essential`, `pkg-config`, `libssl-dev`, and `ca-certificates`.

Create an empty PostgreSQL database and a dedicated role that can run
migrations. On a host with a local PostgreSQL service:

```sh
sudo -u postgres createuser --pwprompt kitsune
sudo -u postgres createdb --owner=kitsune kitsune
```

Set `KITSUNE__DATABASE_URL` to the resulting connection URL. Percent-encode
credentials if they include URL delimiters. For a remote database, use
verified TLS and keep the database on a private network.

Build from the repository root:

```sh
SQLX_OFFLINE=true cargo build --release --locked -p kitsune-server -p kitsune-cli
pnpm install --frozen-lockfile
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 pnpm --dir web build
```

Run the API and web processes separately. Supply `KITSUNE__DATABASE_URL` through
a protected environment file before starting the API.

```sh
KITSUNE__LISTEN=127.0.0.1:3001 \
KITSUNE__DATA_DIR=/var/lib/kitsune \
KITSUNE__PUBLIC_ORIGIN=https://ctf.example.org \
KITSUNE__SECURE_COOKIES=true \
  ./target/release/kitsune-server
```

```sh
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 \
  pnpm --dir web start --hostname 127.0.0.1 --port 3000
```

Use the same `KITSUNE_API_ORIGIN` at build time and runtime. The generated
Next.js rewrite table uses the build value for browser traffic. Server-side
fetches use the runtime value. They must both reach the API.

Run each process as a dedicated unprivileged account under a supervisor.
For systemd, point these services at the built checkout at `/opt/kitsune`.
Create the two service users and protected environment files first. Put the
database URL, public origin, cookie policy, and API listen address in
`/etc/kitsune/api.env`. Put `KITSUNE_API_ORIGIN` in `/etc/kitsune/web.env`.
Change `/usr/bin/node` if Node.js is installed elsewhere.

```ini
# /etc/systemd/system/kitsune-api.service
[Unit]
Description=Kitsune API
After=network-online.target

[Service]
User=kitsune-api
WorkingDirectory=/opt/kitsune
EnvironmentFile=/etc/kitsune/api.env
Environment=KITSUNE__DATA_DIR=/var/lib/kitsune
StateDirectory=kitsune
StateDirectoryMode=0700
ExecStart=/opt/kitsune/target/release/kitsune-server
Restart=on-failure
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
```

```ini
# /etc/systemd/system/kitsune-web.service
[Unit]
Description=Kitsune web frontend
After=kitsune-api.service

[Service]
User=kitsune-web
WorkingDirectory=/opt/kitsune/web
EnvironmentFile=/etc/kitsune/web.env
ExecStart=/usr/bin/node node_modules/next/dist/bin/next start --hostname 127.0.0.1 --port 3000
Restart=on-failure
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
```

Give the web account read access to the application build and write access to
its Next.js runtime cache. Enable and start the services after installing
the units.

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now kitsune-api kitsune-web
```

### Existing HTTPS proxy

Forward the browser host to the web service. Preserve the `Origin` header
and WebSocket upgrade semantics. Disable response buffering for SSE and allow
long-lived reads. The browser origin must match `KITSUNE__PUBLIC_ORIGIN`.

Example Nginx configuration. Put the `map` and `server` blocks in the `http`
context and supply your certificate and key files.

```nginx
map $http_upgrade $kitsune_connection {
    default upgrade;
    '' close;
}

server {
    listen 443 ssl;
    server_name ctf.example.org;
    ssl_certificate /etc/nginx/tls/fullchain.pem;
    ssl_certificate_key /etc/nginx/tls/privkey.pem;

    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_http_version 1.1;
        proxy_set_header Host $http_host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $kitsune_connection;
        proxy_read_timeout 1h;
    }

    location = /api/v1/realtime/sse {
        proxy_pass http://127.0.0.1:3000;
        proxy_http_version 1.1;
        proxy_set_header Host $http_host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Connection "";
        proxy_buffering off;
        proxy_read_timeout 75s;
    }
}
```

## 2. Configure the platform

See the accepted keys, value types, and defaults in the
[Configuration reference](CONFIGURATION.md).

Kitsune reads built-in defaults, `kit.toml`, any supported `config.*` in the
working directory, and then environment variables. API environment keys use
the `KITSUNE__` prefix and `__` between nested fields.

| Setting                                        | Default                 | Deployment use                                                                                                             |
| ---------------------------------------------- | ----------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `profile`                                      | `lean`                  | Start with Jeopardy defaults. `full` enables advanced feature defaults and still needs configuration for external services |
| `features`                                     | From profile            | Override individual switches with names such as `KITSUNE__FEATURES__SMTP=true`                                             |
| `database_url`                                 | Local PostgreSQL        | Set the final database URL before the API starts                                                                           |
| `database_max_connections`                     | `20` per API node       | Keep the sum of pools within the database connection budget                                                                |
| `listen`                                       | `0.0.0.0:3000`          | Use a private address and port appropriate for the topology                                                                |
| `data_dir`                                     | `data`                  | Persist generated installation secrets. The Compose path is `/data`                                                        |
| `auto_migrate`                                 | `true`                  | Apply embedded schema migrations before serving. Run one migrator during an upgrade                                        |
| `public_origin`                                | `http://localhost:3000` | Use the precise browser scheme, hostname, and optional port                                                                |
| `secure_cookies`                               | `false`                 | Enable for HTTPS                                                                                                           |
| `redis_url`, `redis_namespace`                 | Absent, `kitsune`       | Shared cache and rate-limit state                                                                                          |
| `nats_url`, `nats_namespace`                   | Absent, `kitsune`       | Cross-node JetStream event fanout                                                                                          |
| `oidc_trusted_origins`, `saml_trusted_origins` | Empty                   | Exact HTTPS identity-provider origins for explicitly trusted egress                                                        |
| `smtp`                                         | Absent                  | Relay, port, transport security, sender, and optional credentials                                                          |

The web app requires a session by default. To run a public preview with
demo data, set the separate web-server environment variable
`KITSUNE_PUBLIC_DEMO=true` at runtime.

### First administrator and staff

1. Open `/setup` on the competition origin. Enter the organization name,
   organization slug, display name, email, and a password of 12–128 characters.
2. Sign out and sign back in to confirm the host and cookies work. Enroll a
   passkey or TOTP for each organizer from the account security view. Save
   TOTP recovery codes separately.
3. In **Admin → Access**, create named staff accounts and grant the required
   organization, event, or team roles. Give challenge authors
   `challenge_manage`, event operators `event_manage`, manual reviewers
   `submission_manage`, and auditors `audit_read` as their duties require.
   Verify permissions using each staff account.
4. Keep a local administrator recovery path when enabling an external
   provider. Integrations can create scoped OAuth clients in **Admin →
   Settings** or use scoped personal API tokens from account security.

### Email verification and recovery

Enable SMTP before depending on email delivery. For a host install, use
`kit.toml` for the non-secret settings:

```toml
[features]
smtp = true

[smtp]
relay = "smtp.example.org"
port = 587
security = "start_tls"
from = "Kitsune <ctf@example.org>"
timeout_seconds = 10
```

Inject `KITSUNE__SMTP__USERNAME` and `KITSUNE__SMTP__PASSWORD` together for an
authenticated relay. For a Compose install, put the equivalent environment
variables in a protected file outside the checkout, such as
`/etc/kitsune/api.env`:

```dotenv
KITSUNE__FEATURES__SMTP=true
KITSUNE__SMTP__RELAY=smtp.example.org
KITSUNE__SMTP__PORT=587
KITSUNE__SMTP__SECURITY=start_tls
KITSUNE__SMTP__FROM=ctf@example.org
```

Create `compose.site.yml` beside `docker-compose.yml` to load the file:

```yaml
services:
  api:
    env_file:
      - /etc/kitsune/api.env
```

Add the override to your Compose commands. Include any active profiles.

```sh
docker compose -f docker-compose.yml -f compose.site.yml up -d api
```

The project `.env` supplies interpolation for the Compose manifest. The
service's `env_file` passes these application settings into the API container.

Test registration and recovery using mailboxes you control. Check that both
messages arrive and their links use the public HTTPS origin. The recovery
endpoint returns a generic result, so request success alone does not verify
delivery.

### External sign-in

Set `KITSUNE__FEATURES__EXTERNAL_AUTH=true` in the API environment. In
**Admin → Settings**, add the OIDC issuer and client credentials, or add a
SAML provider using a metadata URL or XML. Register the callback URL or use
the service-provider metadata and ACS address shown by Kitsune with the IdP.
Use signed SAML assertions. Test a new user and an existing local account
before publishing the organization and provider instructions. Passkeys are
bound to the configured origin, including any port, so test on the final
hostname.

## 3. Prepare the event

1. In **Admin → Events**, create a **Jeopardy** event with a stable event key,
   description, start and end times, and **Draft** or **Scheduled** as the
   initial state. The time fields use the operator browser's time zone. Verify
   the resulting time from a player account. Dates bound participation and
   submissions. Use **Admin → Live** to change the event state.
2. Choose individual, team, or hybrid participation. Set a team-size limit
   for team play. Configure any divisions and brackets under the selected
   event. Verify who can enter each division and how standings are filtered.
3. In **Admin → Challenges**, select the event and choose **Create challenge**.
   Set a title, category, description, answer rules, scoring, attempt limits,
   optional hints and costs, and visibility. Set **Published** or a tested
   visibility window for the final challenge set. File upload infrastructure
   is still under implementation. Use working links to controlled file hosting
   and test them with a player account if the event needs downloads.
4. In **Team**, rehearse creating and joining a roster using an invite code.
   Have the captain register the team so the roster can agree on its
   placement. For individual participation, test the registration panel
   with a player who has no team. [Player guide](PLAYERS.md#join-a-roster-and-register)
5. Prepare the competition rules and support channel. Include the registration
   deadline, time zone, team limits, flag format, hint costs, scoring rules,
   and instructions for contacting organizers. Use **Admin → Announcements**
   for changes players need during the event.

### Challenge services and files

For a Jeopardy challenge that needs a separate service today, run it under
organizer control on separate infrastructure and author a remote-service
challenge with its connection. Keep the service network, database, credentials,
and storage isolated from the Kitsune control plane and from other challenges.
Expose only the player-facing endpoint. Give each event a distinct instance
or namespace. Test readiness, connection instructions, and teardown before
sharing the route. Use reviewed images and resource limits for challenge
workloads.

Git source validation is available for committed `event.yml` and
`challenge.yml` declarations. The CLI reports changed challenges and
validates delivery declarations against provider pools. Use the authoring
guide for the exact command and manifest formats. [Validate a challenge release](CHALLENGE_RELEASES.md)

### Rehearse on a separate database

For a practice stack, run the CLI from a checkout with a local database URL:

```sh
SQLX_OFFLINE=true cargo run --release --locked -p kitsune-cli -- seed
```

`kit seed` uses `KITSUNE__DATABASE_URL` or `DATABASE_URL` and can read the
checkout's `.env`. It creates the Foxden Invitational with deterministic
teams, challenges, and solve history. Every seeded account shares a fixed
development password. Keep the seeded database and installation separate
from real competitions. The example API image ships the server binary.

## 4. Rehearse, run, and close the competition

### Before opening

- Check `/health`, `/ready`, `/setup` from a fresh install, and login on the
  public origin. Check that a logged-out request to `/challenges` redirects
  to login. Confirm the browser can open a WebSocket or receive the SSE
  fallback.
- As a player, register and submit one rejected and one correct answer on a
  staging copy. Check any attempt limits, hint charges, scoreboard updates,
  and team attribution. Have an organizer review a manual submission and
  publish a test announcement.
- Test a player-facing download and any organizer-hosted challenge endpoint
  from outside the hosting network. Check browser and mobile views, team
  invitation handling, and accessibility for the routes players will use.
- Rehearse backup and restore. Check sustained submission latency and open
  realtime connections at your planned concurrency against a staging stack.
  Scale using measured behavior from that rehearsal.
- Take a pre-event backup and verify that the published content and schedule
  match your event plan.

### During the event

- In **Admin → Live**, choose **Live** and apply **Change state** when the
  competition opens. Confirm submissions work as a player. Use **Paused**
  to suspend competition, and **Live** to resume.
- Use **Freeze scoreboard** to conceal new score entries from public
  standings while submissions and scoring continue. Use **Hide scoreboard**
  to hide the public board. Verify what players see with an ordinary account.
- Use **Submissions** for attempt history, **Reviews** for pending manual
  answers and participant content, **Teams** for roster corrections, and
  **Audit** for administrative changes. Use **Announcements** for outages,
  rule clarifications, and time changes.

### After the event

- Move the event to **Ended**. Check final standings and unfreeze or reveal
  the public board according to your rules. Capture the final scoreboard or
  save the authorized ranked-scoreboard response for your records.
- Back up the database and installation secrets. Preserve staff actions and
  the event content according to your retention policy. Close any
  organizer-hosted challenge endpoints and remove their resources after the
  retention window.

## 5. Operate and recover

### Health, logging, and capacity

| Signal                        | Check                                                                                                                                             |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| API liveness                  | `GET /health` reports the API process                                                                                                             |
| Database readiness            | `GET /ready` checks PostgreSQL. Check optional services separately                                                                                |
| Browser realtime              | Confirm an authenticated WebSocket upgrade from the public origin. The browser can use `/api/v1/realtime/sse?format=message` if the upgrade fails |
| Submission latency and errors | Monitor the submission endpoint at the proxy, along with request IDs in API logs                                                                  |
| Database saturation           | Track open connections, slow transactions, locks, disk usage, and backup lag                                                                      |
| Realtime capacity             | Track connections, reconnects, and delivery latency. Check JetStream and Redis when enabled                                                       |

API logs are structured JSON written to stdout. Set `RUST_LOG` for module
verbosity and use `docker compose logs --since 15m api web` or your
supervisor's journal for diagnosis. The current stack exposes health and
readiness. Set `KITSUNE__METRICS_LISTEN=127.0.0.1:9091` for a Prometheus
collector on the same host. Scrape `/metrics` on that port. On Compose,
bind the metrics port inside the API container and keep it on the private
collector network. The browser-facing API serves its normal routes on a
separate listener.

Start with these queries. The API histogram measures time to response headers.
Realtime dispatch measures from event creation to the server's stream write
or yield. Verify browser delivery separately when measuring user-visible lag.

| Signal | PromQL |
| --- | --- |
| API p99 by read or write | `histogram_quantile(0.99, sum by (le, kind) (rate(kitsune_http_response_seconds_bucket[5m])))` |
| Request errors by route | `sum by (route) (rate(kitsune_http_requests_total{status="5xx"}[5m]))` |
| Open realtime subscriptions | `sum by (transport) (kitsune_realtime_connections)` |
| Server dispatch p99 by transport | `histogram_quantile(0.99, sum by (le, transport) (rate(kitsune_realtime_dispatch_seconds_bucket[5m])))` |
| Submitted answers by outcome | `sum by (outcome) (rate(kitsune_submissions_total[5m]))` |

OpenTelemetry and Grafana provisioning are tracked in milestone 05.
[Milestones](plan/MILESTONES.md)

### Scale API and web nodes

Enable Redis and NATS JetStream before introducing a second API node. They
handle shared cache, rate limits, and event fanout. Sessions and durable
application state remain in PostgreSQL. Use a consistent namespace per
installation, with separate credentials and namespaces between staging and
production.

```mermaid
flowchart TB
    accTitle: Shared services in a multi-node Kitsune deployment
    accDescr: The web tier sends requests to a load-balanced private API origin. Each API node connects directly to the same PostgreSQL, Redis, and NATS JetStream services.
    web["Next.js web tier"] --> origin["Load-balanced API origin"]
    subgraph private["Private network"]
        subgraph replicas["API replicas"]
            api1["Kitsune API 1"]
            api2["Kitsune API 2"]
        end
        origin --> replicas
        db[("PostgreSQL")]
        redis[("Redis")]
        nats[("NATS JetStream")]
        replicas --> db & redis & nats
    end
```

On one host, `kit init --profile scale` provisions Redis and JetStream next
to one API and one web container. For a multi-node deployment, provision
the additional replicas and API load balancer separately.

To try the adapters on a single Compose host, create `compose.scale.yml`
beside `docker-compose.yml`:

```yaml
services:
  api:
    environment:
      KITSUNE__REDIS_URL: redis://redis:6379
      KITSUNE__NATS_URL: nats://nats:4222
```

```sh
docker compose --profile scale up -d redis nats
docker compose -f docker-compose.yml -f compose.scale.yml --profile scale up -d
```

For multiple hosts, point every replica at the same PostgreSQL, Redis, and
JetStream deployment. Provision identical installation secrets in each API
node's data directory before starting it and configure the same public
origin. Use a stable load-balanced API origin at web build and runtime. Budget
PostgreSQL connection limits across replicas and reserve headroom for upgrades
and recovery. Verify that an action on one replica updates a client connected
through another before increasing traffic.

### Backups and restoration

Keep PostgreSQL backups, API installation secrets, deployment configuration,
and the exact app revision together. The installation secrets include
`secrets/cookie.key` and `secrets/saml-signing.json` inside `data_dir`. The
cookie key also protects persisted authentication material. Keep both files
confidential and provision them as a pair. A credential archive has the same
sensitivity as the original files.

From the directory containing the Compose manifest:

```sh
umask 077
docker compose exec -T db sh -c 'pg_dump -Fc -U "$POSTGRES_USER" -d "$POSTGRES_DB"' > competition.dump
docker compose exec -T api tar -C /data -cf - secrets > competition-api-secrets.tar
docker compose exec -T db pg_restore --list < competition.dump
tar -tf competition-api-secrets.tar
```

Encrypt the artifacts and copy them off the host. Take backups before opening
the event and before upgrades. Use WAL archiving or managed point-in-time
recovery when the event needs a smaller recovery window.

Rehearse recovery on an isolated stack. With its API stopped, restore into an
empty database and provision the matching API secrets before starting it.
Use the app revision that produced the backup.

```sh
pg_restore --exit-on-error --no-owner --dbname="$KITSUNE_RESTORE_DATABASE_URL" competition.dump
```

For a fresh, isolated Compose project, start only PostgreSQL first. These
commands restore the dump to that project's database and extract the archived
secret files into its API volume. Confirm you are targeting the isolated
database and volume before running them.

```sh
docker compose up -d --wait db
docker compose exec -T db sh -c 'pg_restore --exit-on-error --no-owner -U "$POSTGRES_USER" -d "$POSTGRES_DB"' < competition.dump
docker compose run --rm --no-deps -T api tar -C /data -xf - < competition-api-secrets.tar
docker compose up -d api web
```

Run the health, sign-in, challenge, submission, and scoreboard checks on
the restored stack before switching traffic. Import existing production
configuration separately through your secret delivery path. Keep the rehearsal
isolated from live mail, identity callbacks, and notifications.

### Updates and rollback

Deploy an exact git revision or image digest, including the matching generated
OpenAPI schema. Rehearse against a database copy. Back up the database and
installation secrets and drain the old application before applying any
incompatible migration. With the new release's `kit` binary, set
`KITSUNE__DATABASE_URL` to the target database and run `kit migrate`. For an
installation that uses startup migration, start one new API replica and wait
for readiness. Bring up the matching web build and other API replicas after
the schema is current. Verify login and a representative event read before
returning traffic.

For a rollback across a schema change, restore the pre-upgrade backup to an
empty database and deploy the previous API and web versions with the matching
installation secrets. Restoring an older backup loses writes after its
recovery point. Record or reconcile those writes before returning a live
competition to service.

### Troubleshooting

| Symptom                                                  | Check                                                                                                                     |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| API reports database connection errors                   | Check the database health, connection URL, user, and reused volume password                                               |
| Next.js shows API unavailable                            | Compare the web build and runtime API origin. Try `/ready` directly through both the API and web servers                  |
| Login works on one host only                             | Verify the browser URL, cookie security, and identical installation secrets on all replicas                               |
| Realtime stays reconnecting                              | Check the exact browser origin, upgrade forwarding, SSE buffering, and the shared event bus                               |
| Recovery email never arrives                             | Check that the SMTP feature and relay are both configured in the running API. Confirm sender authorization and relay logs |
| Flag submissions are rejected before checking the answer | Check event state, opening and closing times, registration, team placement, challenge visibility, and attempt limits      |
| Two API nodes show stale differences                     | Confirm a shared PostgreSQL database, Redis, and JetStream with consistent namespaces                                     |

For development verification, run Rust formatting, Clippy, workspace tests
with PostgreSQL and Docker, and the web lint, typecheck, tests, and build.
CI also checks that code-generated OpenAPI and TypeScript stay synchronized.
[CI workflow](../.github/workflows/ci.yml)
