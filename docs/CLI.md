# Command-line reference

`kit` sets up and operates a Kitsune installation. Use the binary from the
matching published release for its pinned API and web images.
[Install the release CLI](DEPLOYMENT.md#install-the-release-cli)

## Manage an installation

Commands that take `--directory` default to the current directory. Use an
explicit path when you manage more than one instance.

| Command                                                       | Use                                                                                                                                                                               |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `kit version`                                                 | Show the CLI version, OpenAPI version, and latest bundled database migration                                                                                                      |
| `kit config set-origin <url>`                                 | Save the default Kitsune platform URL for this user                                                                                                                               |
| `kit init [directory]`                                        | Guide directory, profile, web port, and origin selection in a terminal, pull matching images, and write the instance files                                                        |
| `kit up --directory <directory>`                              | Start services, apply configuration saved by `kit`, and wait for readiness. Use `--wait-seconds` to extend the default 120-second wait                                            |
| `kit status --directory <directory>`                          | List service containers and their current state                                                                                                                                   |
| `kit profile status`, `kit profile set <profile>`             | Read or save Lean or Scale for an existing installation. Run `kit up` to apply changes. [Change the performance profile](DEPLOYMENT.md#change-the-performance-profile) |
| `kit logs --directory <directory>`                            | Read service logs. Repeat `--service` to select multiple services. Use `--tail` to choose the number of lines, `--since 15m` to limit by time, or `--follow` to stream new output |
| `kit metrics set --port <port>`, `kit metrics disable`         | Configure the loopback Prometheus listener. Run `kit up` to apply the change                                                                                                       |
| `kit doctor --directory <directory>`                          | Check API and PostgreSQL readiness and report whether first-run setup is required                                                                                                 |
| `kit admin create --directory <directory>`                    | Create the first administrator and organization. Pass the password on standard input                                                                                              |
| `kit admin token create`, `list`, `revoke`                     | Manage tokens for a local account. Supply the password and any MFA code on standard input. `create` saves the token in a new private file. |
| `kit down --directory <directory>`                            | Stop the instance and retain its containers, logs, and data                                                                                                                       |
| `kit backup --directory <directory> --output <new-directory>` | Snapshot a running Compose instance into a private directory with a checksum manifest                                                                                             |
| `kit restore <backup> --directory <new-directory>`            | Verify a backup and restore it into a separate Compose project. Start the restored project with `kit up`                                                                          |

For example, run an independent local rehearsal on port 3100.

```sh
kit init ./rehearsal --yes --profile lean --port 3100
kit up --directory ./rehearsal --wait-seconds 180
kit status --directory ./rehearsal
kit doctor --directory ./rehearsal
```

Set `--public-origin https://ctf.example.org` on initialization when serving
public HTTPS. Edit and reload the Caddyfile on your host using the upstream
printed by `kit init`. For images already loaded on a development machine,
pass `--skip-pull` along with the two image references.
[Deployment guide](DEPLOYMENT.md#create-an-instance)

Use the same release of `kit` to restore a backup. For an isolated recovery
check, select an unused local port with `--port`. The restore uses the images
recorded in the backup. Pass `--skip-pull` when those images are already
available locally. [Backups and restoration](DEPLOYMENT.md#backups-and-restoration)

### Manage API tokens

Use a local account with the required permissions. Each command signs in,
performs the operation, and signs out. Provide the password on the first line
of standard input. For an account with MFA, provide its TOTP or recovery code
on the second line. Use `--directory` or the [saved platform URL](#choose-the-platform-url).

```sh
kit admin token create --organization foxden --email owner@example.org \
  --name 'Challenge host' --event "$event_id" --scope challenge_manage \
  --scope instance_manage --expires-in-days 14 --output ./agent.token \
  < "$credentials_file"
kit admin token list --organization foxden --email owner@example.org \
  < "$credentials_file"
kit admin token revoke --organization foxden --email owner@example.org \
  --id "$token_id" < "$credentials_file"
```

Use a fresh code for each invocation with MFA. `create` refuses an existing
output path. It prints the token ID and saves the bearer value only to the
specified file. Keep the token and any input credential file private.

## Validate and link challenge sources

For platform-side source commands, pass `--ssh` and the platform instance
path to operate from the challenge VPS. For `release publish`, `--ssh`
selects the challenge VPS and `--directory` selects its publisher.
[Live-event recovery runbook](CHALLENGE_RELEASES.md#recover-during-an-event)

| Command                                            | Use                                                                                                                                                   |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `kit challenge validate`                           | Resolve a local Git branch or exact commit, validate the event and challenge manifests, and print JSON. Pass `--previous-commit` to compare revisions |
| `kit orchestrate event create`, `list`, `state`      | Create a draft, list events, or change the lifecycle. Read an API token on standard input and print JSON. [Set up an event](CHALLENGE_RELEASES.md#create-the-event-and-agent-token) |
| `kit orchestrate source link`                        | Link a Git release branch to an event UUID. Accepts an HTTPS or SSH `--remote` or a local `--repository`                                              |
| `kit orchestrate source refresh`                     | Fetch the selected branch from the linked repository into the instance mirror                                                                         |
| `kit orchestrate source check`                       | Validate the mirrored branch and report its exact commit                                                                                              |
| `kit orchestrate source webhook`                     | Set the numeric GitHub repository ID and read the webhook signing secret from standard input                                                          |
| `kit orchestrate source answer`                      | Read the protected exact answer for a manifest secret reference from standard input                                                                   |
| `kit orchestrate import`                             | Preview the event's Git import or apply a reviewed commit. Pass `--publish` to make eligible entries visible. Reads a `challenge_manage` token from standard input |
| `kit orchestrate release publish`                  | Preview the exact linked commit and publish its pinned managed workload. Reads a scoped API token from standard input                                 |
| `kit orchestrate release status`                   | Read the current published workload receipt. Reads an API token from standard input                                                                   |
| `kit orchestrate source watch`                       | Keep an event's API-side Git mirror current on the platform host                                                                                      |
| `kit orchestrate init`                             | Create the challenge host's private directory, API connection, and Git mirror. Supports `--ssh` from the platform host                             |
| `kit orchestrate init --browser-origin <url>`      | Set the dedicated HTTPS base for wildcard browser connections. `--browser-listen` selects the loopback upstream                                      |
| `kit orchestrate bandwidth`                        | Inspect or set the relay's KiB/s ceiling per direction per new connection. Supports `--ssh` from the platform host                                  |
| `kit orchestrate secret set`, `list`, `remove`      | Manage protected Compose values by challenge. Use `--preview` for the preview store and `--ssh` from the platform host. `set` reads standard input    |
| `kit orchestrate doctor`                           | Check the linked event, compare both mirrors, and verify declared Compose engines. Supports `--ssh` from the platform host                             |
| `kit orchestrate up`                               | Start and enable the resident challenge agent. Reads an API token on first start. Supports `--ssh` from the platform host                             |
| `kit orchestrate down`                             | Stop and disable the agent while retaining its configuration. Supports `--ssh` from the platform host                                                 |
| `kit orchestrate restart`                          | Restart the installed challenge agent with its saved API token. Supports `--ssh` from the platform host                                                |
| `kit orchestrate logs --lines <n>`                  | Read the installed agent's recent service journal. Supports `--ssh` from the platform host                                                             |
| `kit orchestrate run`                              | Process API jobs in the foreground. `--once` processes at most one job                                                                                |
| `kit orchestrate publication list`, `status`, `retry` | Inspect publication jobs or requeue an eligible failure from either VPS. `status` and `retry` take `--job`. Reads a scoped API token from standard input |
| `kit orchestrate agents --event <uuid>`            | List challenge agents, last check-ins, and engine availability. Reads an event token with `instance_manage` from standard input                        |
| `kit orchestrate agent pause`, `resume`            | Set whether a host accepts new workloads. Takes `--agent` and `--event`. Reads an event token with `instance_manage` from standard input |
| `kit orchestrate build`                            | Build and upload a challenge image from a pinned Git commit, then print immutable OCI references                                                      |
| `kit orchestrate instance start`, `status`, `stop` | Request, inspect, or stop your own on-demand lease through the platform API. Reads your event token from standard input                               |
| `kit orchestrate instance connect`                 | Open a local TCP port to your ready instance through its configured relay. Reads your event token from standard input                                 |
| `kit orchestrate challenge instances`              | List a challenge's managed instances through the platform API from either VPS. Reads an event token with `instance_manage` from standard input       |
| `kit orchestrate challenge stats`                  | Show lifecycle counts, including unhealthy gateways, and event-wide occupancy for the pools in the challenge's current release                       |
| `kit orchestrate challenge logs`                   | Capture recent logs for a managed instance on its assigned challenge host. Reads an event token with `instance_manage` from standard input            |
| `kit orchestrate challenge start`                  | Start a shared stack from the challenge's current release. Reads an event token with `instance_manage` from standard input                           |
| `kit orchestrate challenge replicas --count <n>`  | Set the desired size of a shared challenge. Reads an event token with `instance_manage` from standard input                                           |
| `kit orchestrate challenge stop`                   | Stop the shared stack, or pass `--instance` to stop a single private lease or shared replica. Reads an event token with `instance_manage` from standard input |
| `kit orchestrate pool limits`, `set`, `reset`      | Read, set, or clear live slot, queue, and standby settings. Use `set --warm-capacity <n>` to override the standby target. Reads an event token with `event_manage` from standard input |
| `kit orchestrate pool autoscale set`, `status`, `disable` | Configure or inspect the pool's external capacity signal. Reads an event token with `event_manage` from standard input                           |
| `kit orchestrate preview`                          | Start a disposable Compose project from a pinned revision, check the declared route, and clean up the project                                         |

### Choose the platform URL

Run this once on a workstation or before initializing a challenge host.

```sh
kit config set-origin https://ctf.example.org
```

This writes `~/.config/kitsune/kit.toml` or `$XDG_CONFIG_HOME/kitsune/kit.toml`
when `XDG_CONFIG_HOME` is absolute. The file stores the URL. Commands read
their API tokens separately.

```toml
api_origin = "https://ctf.example.org"
```

`kit admin token` and the `kit orchestrate` API commands read the URL from the
current initialized Kitsune directory first, then from the user config. Use
`--directory` to select a specific platform or challenge host directory.
Agent initialization saves the resolved URL in the new directory, where the
resident service reads it on every start.
`kit orchestrate import` and `kit orchestrate release status` use the same URL lookup.

For example, validate the local `release` branch and check a linked event
after refreshing its mirror.

```sh
kit challenge validate --repository ./event-source --branch release
kit orchestrate source refresh --directory ./my-event --event "$event_id"
kit orchestrate source check --directory ./my-event --event "$event_id"
```

Use `kit up` after linking a source or changing the webhook or answer settings.
[Challenge delivery tutorial](CHALLENGE_RELEASES.md#set-up-challenge-delivery)

## Database and development commands

`kit migrate` applies the migrations embedded in the binary to the database
identified by `KITSUNE__DATABASE_URL` or `DATABASE_URL`. It is independent of
instance startup. If the variables are absent, it reads the same keys from a
checkout's `.env`. The API in a standard `kit` instance migrates the database
at startup.

`kit seed` uses the same configuration to write deterministic development
fixtures. Run it only against a development database, since every seeded
account shares a fixed practice password.
[Run a seeded development stack](REFERENCE.md#run-a-disposable-seeded-stack)

`kit openapi --output web/openapi.json` regenerates the checked-in schema.
Use it from a development checkout when API types or operations change.
[Development workflow](REFERENCE.md#work-on-kitsune-locally)
