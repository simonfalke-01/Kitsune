# Runtime and developer reference

Kitsune runs a Next.js web app and a Rust API backed by PostgreSQL. The
browser and integrations use the same API. Start a local event with the
quick start or use this reference to choose runtime settings and find
the source behind a feature. [Quick start](QUICKSTART.md)

## Feature availability

| Capability                                      | What this checkout provides                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Jeopardy                                        | Web and API workflows for event creation, registration, challenge authoring, answers, hints, manual review, surveys, writeups, and live standings. [Organizer guide](ORGANIZERS.md)                                                                                                                                             |
| Player and staff identity                       | Local registration and sign-in, sessions, verification and recovery with SMTP, TOTP and recovery codes, passkeys, OIDC, SAML, accounts, permissions, and scoped grants. [Player guide](PLAYERS.md)                                                                                                                              |
| Integrations and realtime                       | Personal API tokens, OAuth client credentials, OpenAPI, WebSockets, SSE, and in-app announcements. [API guide](API.md)                                                                                                                                                                                                          |
| Competition operations                          | API liveness and PostgreSQL readiness, JSON logs, immutable audit, submission history, scoreboard concealment, image export, and team administration. [Deployment guide](DEPLOYMENT.md)                                                                                                                                         |
| Challenge files and services                    | External download links and organizer-hosted connections work today. File picker metadata stays in a browser draft. Managed uploads and S3 delivery are planned. [Challenge guide](CHALLENGES.md)                                                                                                                               |
| Git releases and instances                      | The CLI validates committed manifests and reports changes. The database and submission path support ready per-entrant instances and flag rotation. Git sync, builds, previews, publishing, provisioning, and lifecycle controls remain in development. [Challenge releases](CHALLENGE_RELEASES.md)                              |
| King of the Hill, Attack/Defense, and workshops | Core engines and persisted mode state are present. Full scheduling, gameplay, and web operation for these modes remain in development. [Mode engines](#extensions-and-mode-engines)                                                                                                                                             |
| Automation and webhooks                         | The browser provides an in-memory graph draft, simulated trace, and JSON review. Rust libraries provide graph execution and signed webhook dispatch primitives. Server scheduling, durable runs, and operator-managed outbound webhook delivery remain in development. [Automation drafts](ORGANIZERS.md#try-automation-drafts) |
| Plugins and presentation                        | Signed verifier components have a library host and WIT contract. Event and presentation editors expose browser-local drafts. Plugin installation and marketplace workflows, published presentation settings, and signed theme packages remain in development. [Extension contracts](#extensions-and-mode-engines)               |
| Deployment and migration                        | Compose, public HTTPS through Caddy, host deployment, and PostgreSQL backup and restoration are documented. Portable CTFd import/export and packaged Podman, Kubernetes, Helm, and Terraform platform deployments remain roadmap work. [Deployment guide](DEPLOYMENT.md)                                                        |
| Optional services                               | PostgreSQL is required. SMTP, Redis, and NATS JetStream have server adapters. Discord delivery and the full Prometheus, OpenTelemetry, and Grafana stack remain roadmap work. [Deployment configuration](DEPLOYMENT.md#2-configure-the-platform)                                                                                |

The design contract and milestone ledger describe upcoming implementation
and acceptance gates. The CTFd matrix records product requirements.
[Milestones](plan/MILESTONES.md) · [Feature requirements](reference/ctfd-feature-parity.md)

## Configure the runtime

The API reads defaults, `kit.toml`, an optional `config.*` file, and
environment overrides in that order. Nested environment keys use
double underscores. For example, `KITSUNE__FEATURES__SMTP=true` overrides
the SMTP default without changing any other flag. Read the deployment
guide for database, origin, cookies, scale, relay, and secret settings.
[Platform configuration](DEPLOYMENT.md#2-configure-the-platform)

| Profile | Feature defaults                                                                                                                                   |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `lean`  | Enables Jeopardy. The server uses its in-process cache and event bus unless Redis and NATS are configured                                          |
| `full`  | Turns on all profile feature flags. Supply settings for external services and use the availability table to check the corresponding implementation |

Recognized keys under `[features]` are `jeopardy`, `koth`,
`attack_defense`, `workshop`, `orchestration`, `automation`,
`external_auth`, `marketplace`, `plugins`, `discord`, `smtp`, and
`s3`. In the current server, feature switches directly control
external authentication, SMTP configuration, and initialization of the
plugin host. PostgreSQL remains the system of record in both profiles.

```toml
profile = "lean"
listen = "127.0.0.1:3001"
public_origin = "http://localhost:3000"

[features]
external_auth = true
```

This example keeps the base profile while allowing the operator to add
providers. Persist the API data directory for installation keys.
Set the frontend's `KITSUNE_API_ORIGIN` to the API address at build
and runtime. Set `KITSUNE_PUBLIC_DEMO=true` on the web server to allow
the public preview with example data. Leave the default for installations
that should require sign-in.

## Use the operator CLI

From the checkout, build the `kit` binary with the pinned Rust toolchain.
Use it from `target/release/kit` or place it on your PATH.

```sh
SQLX_OFFLINE=true cargo build --release --locked -p kitsune-cli
./target/release/kit version
./target/release/kit challenge validate --help
```

| Command                                 | Behavior                                                                                                                                |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `kit version`                           | Prints the installed CLI and OpenAPI versions                                                                                           |
| `kit seed`                              | Migrates and populates a local practice database with the deterministic Foxden Invitational                                             |
| `kit challenge validate`                | Validates an exact local Git commit or branch tip and emits JSON. Add `--previous-commit` for an added, changed, and removed comparison |
| `kit openapi --output web/openapi.json` | Regenerates the OpenAPI 3.1 JSON consumed by the web client. This maintenance command is hidden from the default help listing           |

For seeding, use a separate development database. The CLI reads
`KITSUNE__DATABASE_URL` or `DATABASE_URL` from the environment first
and falls back to the checkout's `.env`. Sign in using the organization
key `foxden`, the owner address `owner@kitsune.test`, and the development
password printed by the command. Every seeded account shares that password.
Re-running the command reconciles the fixed dataset. The event has fixed
dates for its sample results. Follow the quick start with a fresh database
when you want to submit new solves and exercise live gameplay.
[Practice deployment](DEPLOYMENT.md#rehearse-on-a-separate-database)

## Work on Kitsune locally

Install PostgreSQL 17 or later, the pinned Rust toolchain, Node.js 26 or
later, and pnpm 10.13.1. The host build guide lists native build
dependencies. Create a dedicated local database and fill in the URLs
in the root `.env` using `.env.example`. The example uses port 54329.
Set the port to match your own database. If you use `just`, it loads that
file for its recipes. [Host-based deployment](DEPLOYMENT.md#host-based-deployment)

```sh
pnpm install --frozen-lockfile
SQLX_OFFLINE=true just serve
```

Start the web app in a second terminal and point it at the API port
from `KITSUNE__LISTEN`. Open the web app on localhost port 3000.

```sh
KITSUNE_API_ORIGIN=http://127.0.0.1:3001 just dev
```

Use `/_kitchen` in development to inspect the React Aria component
catalog. The design contract is the source for appearance, interaction,
themes, and extension slots. [Design contract](design/INTERFACE_CONTRACT.md)

When the API changes, generate the contract and then the TypeScript
definitions before running client checks.

```sh
SQLX_OFFLINE=true just openapi
pnpm --dir web generate:api
pnpm check
pnpm test
```

Use `just format` for the workspace formatters and `just lint` for
Rust formatting, Clippy, web lint, and type checks. The full
`just test` run includes backend integration tests. The CI workflow
documents its PostgreSQL service and dependency setup. Some backend
adapter tests use Testcontainers. [CI workflow](../.github/workflows/ci.yml)

## Extensions and mode engines

The `GameMode` contract separates initial state, commands, transitions,
and the public projection. Jeopardy awards points for accepted answers.
The King of the Hill engine models ownership of an objective and awards
points to its holder on a tick. The Attack/Defense engine models round
state and an attack, defense, and SLA ledger. The workshop engine records
lesson completion and progress without competitive points. For example,
a workshop step can record that an entrant completed a lesson with no
new score entries. Event creation initializes the selected first-party
state. PostgreSQL uses a version check to persist transitions with their
score, audit, and outbox effects. [Game mode contract](../crates/kitsune-core/src/modes.rs)

The automation library validates typed directed graphs and provides a
runner with a supplied action executor. A signed webhook dispatcher,
egress policy, Redis cache, and NATS event bus live in the same crate.
The in-browser draft uses its own simpler sequence. For example, a
`challenge.solved` trigger can route a test event to a simulated
notification step. [Automation library](../crates/kitsune-automation/src/lib.rs)

A verifier component exports the `challenge-verifier-plugin` WIT world.
It receives answer bytes, bounded context JSON, and authored configuration
JSON, and returns `correct` or `incorrect`. For example, a component can
check a toy answer using a verifier setting supplied in the challenge
configuration. The library checks the component's SHA-256 digest and
Ed25519 manifest signature against a trust store and enforces execution
budgets. The built-in server initializes an empty plugin trust store
when the feature is enabled. The sample component and host tests show
the library path. [WIT contract](../wit/kitsune-plugin.wit) · [Sample verifier](../plugins/foxfire-verifier/component.wat) · [Plugin host](../crates/kitsune-plugins/src/lib.rs)
