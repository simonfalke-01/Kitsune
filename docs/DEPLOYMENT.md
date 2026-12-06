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

## Install the release CLI

Use a Linux x86-64 host with Docker Engine and Docker Compose 2.30 or later.
The host needs outbound access to GHCR and the registries for the dependency
images. Download `kit-linux-x86_64.tar.gz` and `SHA256SUMS` from the same
published release and verify the archive before installing it.
[Kitsune releases](https://github.com/simonfalke-01/Kitsune/releases)

```sh
sha256sum --check SHA256SUMS
tar -xzf kit-linux-x86_64.tar.gz
install -Dm0755 kit "$HOME/.local/bin/kit"
kit version
```

Put `$HOME/.local/bin` on your path. If the release packages are private,
authenticate Docker with `docker login ghcr.io` before initializing Kitsune.
The release binary supplies the matching API and web image digests. The web
image includes this book at `/docs` and forwards API traffic to the API service.

## Create an instance

Run `kit init` in a terminal to choose the instance directory, performance
profile, web port, and public HTTPS origin. You can also pass those choices
as flags. Both profiles run one API and one web container.

| Profile | Services | Use |
| --- | --- | --- |
| Lean | Web, API, and PostgreSQL. The API uses its built-in cache and event bus | Local practice and single-node events |
| Scale | Lean services plus Redis and NATS JetStream on the private Compose network | Rehearse shared rate limits and persisted realtime events |

This example selects Scale and sets the public origin. For a local-only rehearsal,
use `--profile lean` and omit `--public-origin`.

```sh
kit init ./my-event --yes --profile scale --port 3000 \
  --public-origin https://ctf.example.org
kit up --directory ./my-event
kit doctor --directory ./my-event
```

`kit init` creates a new directory. It contains the Compose files, `kit.toml`,
a private `.env` with the generated database password, and a private
`.challenge.env` for [challenge source settings](CHALLENGE_RELEASES.md#set-up-challenge-delivery).
Use a different directory and a free port for each installation. The
host exposes the web listener on loopback. PostgreSQL, the API, and Scale
services use the Compose network.

When testing images already loaded on the host, supply both `--api-image` and
`--web-image` with `--skip-pull`. The web image must use
`KITSUNE_API_ORIGIN=http://api:3001` at build time.
[Developer references](REFERENCE.md#work-on-kitsune-locally)

## Change the performance profile

`kit profile status` shows the profile saved for the next start. Change it
with `kit profile set`, then run `kit up` to apply it. The API restarts when
its adapter settings change. Use a maintenance window during an event.

```sh
kit profile status --directory ./my-event
kit profile set scale --directory ./my-event
kit up --directory ./my-event
kit doctor --directory ./my-event
```

Switch back with `kit profile set lean` followed by `kit up`. The Lean
profile removes the Redis and JetStream containers and retains their volumes
for a later switch back to Scale. PostgreSQL keeps the competition data under
both profiles. After switching, use `kit status` to verify the services and
`kit doctor` to verify platform readiness.

## Bootstrap the organizer

Create the first administrator after `kit doctor` reports readiness.
Use a single-line password of 12 to 128 characters stored in your password
manager. The CLI reads it from standard input. In Bash, you can enter it at a
silent prompt.

```bash
read -r -s -p 'Owner password: ' kit_owner_password
printf '\n'
printf '%s\n' "$kit_owner_password" | kit admin create --directory ./my-event \
  --organization-name 'Lantern Invitational' --organization-slug lantern \
  --display-name 'Event Organizer' --email organizer@example.org
unset kit_owner_password
kit doctor --directory ./my-event
```

Use the organization slug `lantern` when signing in. Configure the host
proxy before signing in at a public origin. For a local-only installation,
open `http://localhost:3000` or use the port you selected.

## Public hostname and TLS

Point the public hostname at the host. Allow the inbound ports your Caddy
installation uses for HTTPS and certificate issuance, typically TCP 80 and
443. After creating the administrator, edit and reload the Caddyfile on
your host. Configure the hostname from `--public-origin` to forward to the
loopback listener printed by `kit init`, such as `http://127.0.0.1:3000`.

Preserve the browser host and origin and support WebSocket upgrades and
long-lived Server-Sent Events. The API uses the configured public origin for
its cookie and authentication flows. Check `https://ctf.example.org/ready`
through the live proxy, then sign in, open the event, and confirm realtime
updates in a player session. [Realtime API](API.md#consume-realtime-changes)

## Configure staff and optional features

Enroll a passkey or TOTP on the final competition origin. Save TOTP recovery
codes separately. Use **Admin → Access** to grant scoped permissions to
named staff accounts. Typical grants are `challenge_manage` to authors,
`event_manage` to event operators, `submission_manage` to reviewers, and
`audit_read` to auditors. Verify each grant using a staff account before
registration opens. [Manage accounts and permissions](ORGANIZERS.md#manage-accounts-and-permissions)

The installed CLI configures the [deployment profile](#change-the-performance-profile), public origin, Git source,
webhook signing key, and protected challenge answers.
[Set up challenge orchestration](CHALLENGE_RELEASES.md#set-up-challenge-delivery)

SMTP settings,
external identity provider enablement, and metrics collector configuration
have no setup commands in the current CLI. You can find server-side settings
in the [configuration reference](CONFIGURATION.md). If your event requires
an identity provider, keep a local administrator recovery path and verify
the callback, account mapping, and sign-in on a staging copy.

## Prepare the event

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

### Rehearse on a separate instance

Create a fresh instance with `kit init`, a new directory and port, and the
same performance profile you plan to use for the event. Check its readiness
with `kit doctor`. Use the [quick start](QUICKSTART.md) to create a test
organizer and event. Keep rehearsal data and secrets separate from the
live installation.

For development fixtures, see the
[seeded development stack](REFERENCE.md#run-a-disposable-seeded-stack).

## Run and close the competition

### Before opening

- Run `kit doctor --directory ./my-event`, then test sign-in on the public origin. Check that a logged-out request to `/challenges` redirects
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

## Operate and recover

### Health, logging, and capacity

| Signal                        | Check                                                                                                                                             |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| API liveness                  | `GET /health` reports the API process                                                                                                             |
| Database readiness            | `GET /ready` checks PostgreSQL. Check optional services separately                                                                                |
| Browser realtime              | Confirm an authenticated WebSocket upgrade from the public origin. The browser can use `/api/v1/realtime/sse?format=message` if the upgrade fails |
| Submission latency and errors | Monitor the submission endpoint at the proxy, along with request IDs in API logs                                                                  |
| Database saturation           | Track open connections, slow transactions, locks, disk usage, and backup lag                                                                      |
| Realtime capacity             | Track connections, reconnects, and delivery latency. Check JetStream and Redis when enabled                                                       |

Start with the installed CLI when a service fails. `kit status` lists the
instance containers and their state. `kit logs` shows service output.
Use `--follow` to stream logs and Ctrl+C to leave the log viewer.

```sh
kit status --directory ./my-event
kit logs --directory ./my-event --tail 100 --service api
kit doctor --directory ./my-event
```

The API writes structured JSON logs to stdout. To expose Prometheus metrics
on the platform host, select a metrics port in `kit init` or use `--metrics-port`
in scripts. For an existing instance, set or change the port with `kit`.

```sh
kit metrics set --directory ./my-event --port 9091
kit up --directory ./my-event
```

Scrape `http://127.0.0.1:9091/metrics` locally, or forward the listener through
your private collector infrastructure. Keep the metrics port out of the public
Caddy configuration. To remove the listener, run `kit metrics disable` and
`kit up` for the same directory. When restoring to a different host, choose a
free port with `kit restore --metrics-port`.

Start with these queries. The API histogram measures time to response headers.
Realtime dispatch measures from event creation to the server's stream write
or yield. Verify browser delivery separately when measuring user-visible lag.

| Signal | PromQL |
| --- | --- |
| API p99 by read or write | `histogram_quantile(0.99, sum by (le, kind) (rate(kitsune_http_response_seconds_bucket[5m])))` |
| Request errors by route | `sum by (route) (rate(kitsune_http_requests_total{status="5xx"}[5m]))` |
| Open realtime subscriptions | `sum by (transport) (kitsune_realtime_connections)` |
| Managed workloads waiting for a claim | `kitsune_runtime_queued_instances` |
| Occupied workload slots | `kitsune_runtime_reserved_instances` |
| Workloads awaiting cleanup | `kitsune_runtime_stopping_instances` |
| Unassigned standbys ready | `kitsune_runtime_warm_ready_instances` |
| Unassigned standbys starting | `kitsune_runtime_warm_starting_instances` |
| Server dispatch p99 by transport | `histogram_quantile(0.99, sum by (le, transport) (rate(kitsune_realtime_dispatch_seconds_bucket[5m])))` |
| Submitted answers by outcome | `sum by (outcome) (rate(kitsune_submissions_total[5m]))` |

The runtime gauges group persisted counts by provider across the installation.
Reservations include resources awaiting cleanup. Check
`kitsune_runtime_metrics_available` for a successful database snapshot. For
scoped event-pool occupancy, use `kit orchestrate challenge stats`.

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
to one API and one web container. The multi-node diagram shows how those shared
services fit behind a load-balanced API origin. Provisioning extra replicas
and a load balancer through the installed CLI is pending. Kubernetes and Nomad
are tracked as independent deployment targets. [Milestones](plan/MILESTONES.md)

Use `kit status --directory ./my-event` to confirm Redis and NATS started
with a Scale instance. In staging, verify that browser clients reconnect
after a service restart and receive fresh standings.

### Backups and restoration

Use `kit backup` while the API and PostgreSQL are running. Choose a new output
directory outside the instance. The backup keeps the PostgreSQL snapshot,
installation keys, Kitsune configuration, challenge secrets, and Git mirrors
together. The manifest records the release, image references, profile, and
file checksums. `kit backup` restricts access to the directory. Encrypt the
bundle before storing it off the host.

```sh
kit backup --directory ./my-event --output ./pre-event-backup
```

Rehearse using a trusted backup and the matching release of `kit`. Restore
creates a new instance with its own Compose project and database password.
The default origin is local HTTP. Use an unused port while the original runs.

```sh
kit restore ./pre-event-backup --directory ./recovery --port 3100
kit up --directory ./recovery
kit doctor --directory ./recovery
```

Sign in and check the catalog, submissions, and scoreboard before switching
traffic. When returning the instance to public service, pass the intended
`--public-origin` to `kit restore` and update the host Caddyfile with the
reported upstream. Retain the original instance until you verify recovery.
An earlier database snapshot omits writes after its recovery point.

The restored Scale project starts with fresh Redis and JetStream storage.
Store external service data separately. The mounted Git mirrors retain
their committed contents. Refresh requires access to their original local
repository paths.

### Updates and rollback

The release CLI, web, API, and orchestrator use one version. Before adopting
a release, check its notes, record the version with `kit version`, and
rehearse against a backup. `kit migrate` applies the schema embedded in that
binary to a database supplied as `KITSUNE__DATABASE_URL` or `DATABASE_URL`.
It does not switch the deployment's image references. Installed-CLI upgrade
and rollback commands are pending. Plan recovery using the matching
application versions and the pre-upgrade database and secret bundle.

### Stop a rehearsal instance

```sh
kit down --directory ./my-event
```

The database and API volumes are preserved. Start the same instance again
with `kit up --directory ./my-event`.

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
