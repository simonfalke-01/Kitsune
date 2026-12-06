# Set up challenge orchestration

## Set up challenge delivery

Start Kitsune and [create the destination event with `kit`](#create-the-event-and-agent-token).
Put the challenge definitions
in a Git repository you control and pick a release branch. Use the same
repository and branch for local validation, the server's Git source, and
GitHub push delivery.

1. Put an [event manifest](#event-manifest-fields) at the root of the
   repository and list each [challenge manifest](#challenge-manifest-fields)
   in it. For an initial test, use the content-only example below.
2. Commit the files and validate the release branch from your checkout with
   `kit challenge validate --repository . --branch release`. Correct any
   file or field reported in the output before proceeding.
3. [Link the Git source with `kit`](#link-a-git-source-with-kit) and supply
   any [protected answers](#supply-exact-answers-to-the-api).
4. To validate pushes automatically, [set up the GitHub
   webhook](#queue-validation-from-a-github-push). Check the delivered commit
   under **Admin → Challenges → Git validation**.
5. For a Compose workload, [run a publisher](#publish-compose-workloads-from-pushes)
   or [publish the mirrored release branch on demand](#publish-a-compose-workload).
6. Use [the CLI import preview](#import-with-kit) to check the
   mirrored commit. Import the records as drafts or pass `--publish` for
   eligible challenges. Publish the workload release before importing a
   shared or on-demand challenge you want to make visible.

| Goal                             | Delivery mode | What operators can do today                                                                                                                                  |
| -------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Publish a text challenge         | `content`     | Import from Git. Host player downloads separately and add their links to the challenge description                                                           |
| Give players access to a service | `external`    | Deploy the service on infrastructure you control, verify it from a player network, and set `delivery.connection` to the resulting endpoint before committing |
| Declare a shared stack           | `shared`      | Preview and publish the pinned Compose release, then import the challenge with publication enabled                                                           |
| Declare a per-entrant stack      | `on_demand`   | Preview and publish the pinned Compose release, then import the challenge with publication enabled                                                           |

The Compose agent can [build OCI images from a pinned commit](#build-a-challenge-image)
before previewing a release. It can also [start and connect to on-demand instances](#rehearse-an-on-demand-instance)
and [run shared stacks](#start-and-stop-a-shared-stack).
Kitsune publishes pool capacity recommendations through Prometheus. Managed
HTTP workloads can also [open directly in the browser](#enable-browser-access).
Native provider autoscalers are pending.
Native Kubernetes and Nomad deployment remain planned. Use `external` for player-facing services you need to
run today. The [milestone ledger](plan/MILESTONES.md#06-declarative-challenge-deployment)
tracks the managed setup path and its installed CLI commands.

## Create the event and agent token

Start a [platform instance](DEPLOYMENT.md#create-an-instance) and use
`kit admin create` for its first administrator. Run these commands from the
instance directory, or [save the platform URL](CLI.md#choose-the-platform-url)
on your workstation. Set `credentials_file` to the private input file for
your [local account](CLI.md#manage-api-tokens). Replace the organization and
email in the examples with yours.

```sh
kit admin token create --organization foxden --email owner@example.org \
  --name 'Event setup' --scope event_manage --expires-in-days 1 \
  --output ./setup.token < "$credentials_file"
kit orchestrate event create --name 'Foxden CTF' --slug foxden-ctf \
  --participation team --mode jeopardy < ./setup.token
```

Copy `id` from the returned draft event into `event_id`. Issue the event token
for the resident agent. Pass its private file to `kit orchestrate up` on the
challenge VPS or to `up --ssh` from the platform VPS. For pool settings and
other administrative changes, use a separate event token with `event_manage`.

```sh
kit admin token create --organization foxden --email owner@example.org \
  --name 'Challenge host' --event "$event_id" --scope challenge_manage \
  --scope instance_manage --expires-in-days 14 --output ./agent.token \
  < "$credentials_file"
```

Revoke the setup token by the ID printed during creation if you will not use it
again. When source, capacity, and routing checks pass, use `kit orchestrate
event state --event "$event_id" --state live` with an event manager's token on
standard input.

## Recover during an event

Use the saved Kitsune URL from either the platform or challenge directory.
For commands that act on the challenge host, run them there or pass `--ssh`
and the publisher's absolute `--directory` on that host. API commands use
event-scoped tokens supplied on standard input.

| Observation | Command to run | Verify recovery |
| --- | --- | --- |
| A release stopped publishing | Use `publication list` and `publication status` under `kit orchestrate`. Fix the reported build or preview issue. Use `publication retry` if the failed commit is still at the release tip. | Match the successful job's `release_id` and `source_commit` to `release status`. Check an existing player connection. |
| An agent stopped checking in | Use `kit orchestrate agents` to identify the host. Check its journal with `kit orchestrate logs`, then use `doctor` and `restart` on that host. | Look for `connected` in `agents` and reconnect to the original lease. |
| The agent reports `engine_unreachable` | Use `kit orchestrate doctor` on the affected host. Restore the engine, then use `challenge instances` to check queued work. | Confirm the agent returns to `connected` and check that the original lease IDs are ready. |
| A gateway reports `unhealthy` | Use `kit orchestrate challenge instances` to find the instance ID, then run `challenge logs`. For a shared replica that needs replacement, use `challenge stop --instance` with its ID. | Check `challenge stats` for recovery or for a replacement to become ready. |
| A stopped instance reports `cleanup_failed` | Use `kit orchestrate logs` on the assigned challenge host and fix the reported cleanup error. The agent retries after a short delay. | Confirm the instance reaches its terminal state and the pool frees its slot. |
| A pool is saturated | Use `kit orchestrate challenge stats` and `pool limits`. If the pool has spare host capacity, adjust `pool set` or change the shared target with `challenge replicas`. | Compare reserved slots and queue depth with the effective limits. A stopping workload keeps its slot through cleanup. |

## Check a challenge pull request

In the challenge repository, run `kit challenge validate` against the proposed
merge commit and compare it with the target branch's commit. This checks
committed manifests and reports added, changed, and removed challenges in JSON.
You can require the check before merging into your release branch.

For GitHub Actions, set the repository variable `KITSUNE_RELEASE_TAG` to the
published version used by your Kitsune platform. Add this workflow to the
challenge repository after the target branch has a valid `event.yml`.

```yaml
name: Challenge validation
on: pull_request
permissions:
  contents: read
jobs:
  validate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
          persist-credentials: false
      - name: Install kit
        env:
          GH_TOKEN: ${{ github.token }}
          KIT_TAG: ${{ vars.KITSUNE_RELEASE_TAG }}
        shell: bash
        run: |
          : "${KIT_TAG:?Set the KITSUNE_RELEASE_TAG repository variable}"
          mkdir "$RUNNER_TEMP/kitsune"
          cd "$RUNNER_TEMP/kitsune"
          gh release download "$KIT_TAG" --repo simonfalke-01/Kitsune \
            --pattern kit-linux-x86_64.tar.gz --pattern SHA256SUMS
          sha256sum --check SHA256SUMS
          tar -xzf kit-linux-x86_64.tar.gz kit
      - name: Check the proposed release
        env:
          BASE_COMMIT: ${{ github.event.pull_request.base.sha }}
        shell: bash
        run: |
          "$RUNNER_TEMP/kitsune/kit" challenge validate --repository . \
            --commit "$GITHUB_SHA" --previous-commit "$BASE_COMMIT"
```

Use this check for unreviewed contributions. Run image builds and runtime
previews after review, on the dedicated challenge build host. A signed push on
the release branch can then [queue publication](#publish-compose-workloads-from-pushes).

## Build a challenge image

In `challenge.yml`, list each image key, its committed context directory, and
the Dockerfile relative to that context under `delivery.builds`. For example,
`{ image: gateway, context: gateway, dockerfile: Dockerfile }` builds the
`gateway` directory beside the challenge manifest.

Run the build on a host with Docker Buildx and an existing `docker-container`
builder. Give the builder access to an OCI registry namespace you control and
configure registry authentication under the account running `kit`. Use a
dedicated builder and its own network and resource policy for challenge authors.

```sh
kit orchestrate build --repository ./event-source --commit "$commit" \
  --challenge relay --builder challenge-builder --registry registry.example.org/event \
  > relay-images.json
kit orchestrate preview --repository ./event-source --commit "$commit" \
  --challenge relay --built-images relay-images.json
```

The command uploads the image and prints the Git commit and immutable OCI
references as JSON. Build inputs come from the commit tree. Uncommitted files
and changes do not enter the context. Set `image: gateway` in the Compose
service to use the declared build key. Pass the same `--built-images` receipt
to `kit orchestrate release publish` for manual publication. The API independently
reconstructs the pinned workload before recording the release.

For automatic publication, pass both `--build-builder challenge-builder` and
`--build-registry registry.example.org/event` to `kit orchestrate init`.
When a signed push queues a challenge with `delivery.builds`, the agent builds
and pushes the declared images, tests the Compose workload using the digests,
then reports them to the API. A build or preview failure preserves the last
published release.

## Preview a Compose workload

Use a Linux host that can reach the runtime's private bridge network. Commit
the event, challenge, and Compose workload files, then pass the full commit
and challenge ID to the CLI:

```sh
kit orchestrate preview --repository ./event-source \
  --commit "$commit" --challenge relay
```

### Try a digest-pinned Compose challenge

Create another Git checkout with these three files. It serves the default
Caddy test page on the internal route. The manual answer rule keeps the
example independent of deployment secrets.

`event.yml`

```yaml
version: 1
pools:
  - { id: preview, provider: docker, enabled: true, max_active: 1, max_queued: 0 }
challenges:
  - { manifest: relay/challenge.yml }
```

`relay/challenge.yml`

```yaml
version: 1
id: relay
name: Relay
category: Warmup
description: Describe the page displayed by the test service.
scoring: { kind: static, points: 100 }
verification: { kind: manual }
delivery:
  mode: shared
  provider: docker
  workload: compose.yaml
  service: gateway
  port: 8080
  readiness: { type: http, path: / }
```

`relay/compose.yaml`

```yaml
services:
  gateway:
    image: docker.io/library/caddy@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0
    command: ['caddy', 'file-server', '--listen', ':8080', '--root', '/usr/share/caddy']
```

Commit all three files, then validate and preview that commit from the
checkout. A successful run confirms that the preview passed and the
temporary project was removed.

```sh
git add event.yml relay/challenge.yml relay/compose.yaml
git commit -m 'Add the Relay preview'
commit=$(git rev-parse HEAD)
kit challenge validate --commit "$commit"
kit orchestrate preview --commit "$commit" --challenge relay
```

### What the preview checks

Use image references with SHA-256 digests and project-local named volumes.
Give the services disposable test data and explicit environment values.
Preview uses pinned images and [its own secret values](#configure-compose-workload-secrets).
It rejects host mounts, published ports, external networks, and privileged
containers. The CLI starts a fresh Compose project, checks the declared
service port and HTTP or TCP readiness rule, then removes the containers,
network, and volumes. If cleanup fails, the CLI reports where it retained
the preview files.

For a multi-service workload, the CLI probes the declared gateway on its
private address. The preview has its own Compose project and publishes no
host ports.

```mermaid
flowchart TB
    accTitle: Disposable challenge preview on a Compose host
    accDescr: The kit CLI reads a pinned Git revision, starts an isolated Compose project, and checks the challenge gateway over its private network. The gateway forwards to the challenge app, which uses its own PostgreSQL and Redis. The CLI removes the preview project and its volumes when finished.
    git["Pinned Git commit"] --> kit["kit orchestrate preview"]
    subgraph project["Temporary Compose project"]
        gateway["Challenge Caddy"]
        app["Challenge Next.js app"]
        db[("Challenge PostgreSQL")]
        redis[("Challenge Redis")]
        gateway --> app
        app --> db & redis
    end
    kit -->|"HTTP or TCP readiness check"| gateway
```

## Configure Compose workload secrets

Declare the names under `delivery.secrets` in `challenge.yml`. List each name
under `secrets` on the Compose services that use it. Kitsune creates the
top-level Compose secret definitions and mounts each file read-only at
`/run/secrets/<NAME>` in those services. This service uses a declaration of
`delivery.secrets: [RELAY_KEY]`.

```yaml
services:
  gateway:
    image: gateway
    secrets: [RELAY_KEY]
```

Here `image: gateway` is the build key from `delivery.builds`. The service
reads `/run/secrets/RELAY_KEY`. Choose a distinct test value for previews.
Run these commands on the challenge host, or add `--ssh user@challenge-host`
and pass its publisher path from the platform host.

```sh
kit orchestrate secret set --directory ./publisher --challenge relay \
  --name RELAY_KEY --preview < "$test_value_file"
kit orchestrate secret set --directory ./publisher --challenge relay \
  --name RELAY_KEY < "$runtime_value_file"
kit orchestrate secret list --directory ./publisher --challenge relay
```

Each value is a single nonblank UTF-8 line of up to 4,096 bytes. For a manual
preview, pass `--directory ./publisher` to `kit orchestrate preview`. Manual and automatic
publication use the same preview store. Each agent that runs the challenge
needs its runtime values. The release stored by the API contains the
references. The agent copies the values into the private Compose project
and removes those copies when it cleans up the project. Before sending a
log snapshot to Kitsune, the agent redacts exact matches of mounted values.

Replace a value by running `set` again or remove it with `secret remove`.
For previews, use `--preview` with either operation. Newly created projects
use the updated store. Existing projects retain the values they started with
until they stop, including warm standbys already provisioned.

## Publish a Compose workload

Configure the [platform and challenge hosts](#publish-compose-workloads-from-pushes).
Use a private event API token with `challenge_manage` and `instance_manage`.
Run the preview and publication on the challenge host. The agent keeps
serving ready leases during publication. Each publisher runs one preview
or publication at a time. If the command reports a busy publisher, retry
after the current preview or publication finishes.

```sh
kit orchestrate release publish --directory ./publisher \
  --commit "$commit" --challenge relay < "$operator_token_file"
```

Read the release from either host using its initialized directory. On a
workstation, save the URL with `kit config set-origin` and omit `--directory`.

```sh
kit orchestrate release status --directory ./my-event --event "$event_id" \
  --challenge relay < "$operator_token_file"
```

From the platform VPS, add `--ssh kit@challenge.example.org` to
`kit orchestrate release publish` and pass the publisher's absolute path on
that host. If you pass `--built-images`, the receipt path is also on the
challenge host. For a failed signed-push job, use
[publication retry](#retry-a-failed-publication) while the resident agent runs.

Use the full commit ID at the tip of the linked branch. The publisher starts
a disposable preview and submits the digest of the artifact after readiness
and cleanup succeed. The API trusts the scoped publisher to run the preview
and independently checks the artifact against the mirrored commit. The
publication receipt identifies the saved commit, release ID, and artifact
digest. The saved workload includes provider, route, schedule, and pinned
image references. Manage catalog visibility in **Admin → Challenges**.
Start and inspect published Compose workloads through the resident [challenge agent](#rehearse-an-on-demand-instance).

A failed preview preserves the current release. A late publisher cannot
replace a newer release. To restore an earlier workload, revert its changes
in a new commit, refresh the mirror, and publish the new commit.

### Publish Compose workloads from pushes

Run the CTF platform and its API on one VPS. Run the agent and the local
Compose engine on the challenge VPS. Install the same release of `kit` on
both hosts. Each host fetches its own mirror of the same release branch.

### On the platform VPS

1. [Start Kitsune and create an event](#create-the-event-and-agent-token).
2. [Link the Git source](#link-a-git-source-with-kit) and [configure the GitHub
   webhook](#queue-validation-from-a-github-push). Use `kit up` to apply the
   source and signing secret. Start the platform mirror watcher under your
   service supervisor.
3. Use the [agent token](#create-the-event-and-agent-token) scoped to the event
   with `challenge_manage` and `instance_manage`.

```sh
kit orchestrate source watch --directory ./my-event --event "$event_id"
```

### On the challenge VPS

Use the same event UUID, Git remote, and release branch as on the platform.
Configure Git credentials and the container engine for the account that runs
the agent. The service commands use the account's systemd user manager. Keep
that manager running after the account logs out and at system startup.

```sh
kit config set-origin https://ctf.example.org
kit orchestrate init ./publisher \
  --event "$event_id" --remote https://github.com/example/event-source.git \
  --branch release
kit orchestrate doctor --directory ./publisher < "$operator_token_file"
kit orchestrate up --directory ./publisher < "$operator_token_file"
```

To initialize from the platform VPS, run `kit orchestrate init` from the
initialized platform directory and add `--ssh`. It stores the platform's
public URL in the new publisher on the challenge host. The challenge
account needs the same `kit` version on its noninteractive `PATH`, Git
credentials, and a running systemd user manager.

```sh
cd ./my-event
kit orchestrate init /srv/kitsune/publisher --ssh kit@challenge.example.org \
  --event "$event_id" --remote https://github.com/example/event-source.git \
  --branch release --runtime-provider docker \
  --relay-origin https://relay.example.org
kit orchestrate doctor --directory /srv/kitsune/publisher \
  --ssh kit@challenge.example.org < "$operator_token_file"
kit orchestrate up --directory /srv/kitsune/publisher \
  --ssh kit@challenge.example.org < "$operator_token_file"
```

`up` saves the event token in the agent's private directory and enables the user
service. Use `up --replace-token` with a new token on standard input to rotate
it. To manage the user service from the platform VPS, use `--ssh` with the
challenge account and the publisher's absolute path on that host. The SSH
account needs `kit` on its noninteractive `PATH`.

```sh
kit orchestrate down --directory /srv/kitsune/publisher --ssh kit@challenge.example.org
kit orchestrate up --directory /srv/kitsune/publisher --ssh kit@challenge.example.org
```

For an agent incident, read the agent journal and check its connection before
restarting. The restart uses the saved API token. Relay connections on that
host close during the restart, and players can reconnect to their ready leases
after the agent returns.

```sh
kit orchestrate logs --directory /srv/kitsune/publisher \
  --ssh kit@challenge.example.org --lines 100
kit orchestrate doctor --directory /srv/kitsune/publisher \
  --ssh kit@challenge.example.org < "$operator_token_file"
kit orchestrate restart --directory /srv/kitsune/publisher \
  --ssh kit@challenge.example.org
```

Run `kit orchestrate agents --event "$event_id"` with the event token to
confirm the agent has checked in. Use `kit orchestrate challenge logs` for a
specific workload's output.

Initialization saves the platform URL in `./publisher/publisher.json`. The
agent connects outbound to that HTTPS API. The platform receives
GitHub webhooks and queues jobs. The agent claims those jobs, fetches Git, and
reports results after checking the private Compose endpoint.
For manual releases, link the Git source and use `kit orchestrate release publish`.
The resident agent can start and stop those workloads without a GitHub webhook.

```mermaid
flowchart LR
    accTitle: Challenge publication across two hosts
    accDescr: The platform receives a signed push, reads its own Git mirror, and queues work. The challenge agent claims work over HTTPS, reads its separate mirror, and runs a disposable Compose preview.
    git["Git host"]
    subgraph platform["Platform VPS"]
        proxy["Host Caddy"] --> web["Kitsune web"] --> api["Kitsune API"]
        api --> mirror["Platform Git mirror"]
    end
    subgraph challenge["Challenge VPS"]
        agent["Kitsune challenge agent"] --> local["Agent Git mirror"]
        agent --> compose["Compose engine"]
    end
    git -->|"Signed push"| proxy
    mirror -->|"Fetch release branch"| git
    local -->|"Fetch release branch"| git
    agent -->|"Claim jobs and report results over HTTPS"| proxy
```

Push a new commit to the linked branch after both hosts are running. For the
first rehearsal, use the [digest-pinned Compose example](#try-a-digest-pinned-compose-challenge).

A signed push whose exact commit validates at the mirrored tip queues previews
for the Compose challenges declared in that revision. The publisher checks
readiness and cleans up each preview before Kitsune records the release.
If the branch advances or a preview fails, the current release stays available.
Push a corrected commit when the source needs changes. For a failure you can
fix on the host, retry the job from the CLI after applying the fix.

Keep the same publisher directory and local runtime on restart so the agent can
remove an interrupted preview. Once an abandoned claim expires, the API can
lease the job again. For a foreground run, use `kit orchestrate run`. Pass
`--once` to process at most one job.

```sh
kit orchestrate publication list --directory ./my-event --event "$event_id" \
  < "$operator_token_file"
kit orchestrate release status --directory ./my-event --event "$event_id" \
  --challenge relay < "$operator_token_file"
```

Job history includes the commit, challenge ID, attempts, and either the release
ID or a failure reason. Match `source_commit` to the pushed commit and confirm
that the job's `release_id` matches the ID returned by `kit orchestrate release status`.

### Retry a failed publication

From either initialized directory, use the event UUID and the failed job ID
from `kit orchestrate publication list`. Use an event token with
`challenge_manage` and `instance_manage`.

```sh
kit orchestrate publication status --event "$event_id" --job "$failed_job" \
  < "$operator_token_file"
kit orchestrate publication retry --event "$event_id" --job "$failed_job" \
  < "$operator_token_file"
kit orchestrate publication status --event "$event_id" --job "$retry_job" \
  < "$operator_token_file"
```

Use the ID returned by `retry` as `retry_job`. The new job points back to the
failed job in `retry_of`. Repeating the command with the original ID returns
the same retry. The running agent takes the retry through the normal build
and preview checks. The job must match the configured repository and the
mirrored release branch tip. Active player leases keep their pinned release.

| Symptom                          | Check                                                                                                                                    |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| GitHub reports `401`             | Check the repository's numeric ID, the shared signing secret, and that `kit up` applied the webhook configuration                        |
| GitHub reports `204`             | Check that the delivery is a push to the linked branch and that it contains a commit                                                     |
| Validation cannot see the commit | Run `kit orchestrate source refresh`, check the remote credentials, and compare the reported commit from `kit orchestrate source check`      |
| The publisher reports `403`      | Check the token's event restriction and its `challenge_manage` and `instance_manage` scopes                                              |
| `preview_failed`                 | Read the publisher log, confirm the runtime can pull the pinned images, and reproduce the readiness check with `kit orchestrate preview` |
| `build_failed`                   | Check Buildx and registry credentials in the agent log. Fix the host problem and retry the job, or push a commit that corrects the build. |

The API reference covers [job history, retries, claims, and outcomes](API_ENDPOINTS.md).

## Rehearse an on-demand instance

On the challenge host, add `--runtime-provider docker` to `kit orchestrate init`
and start the agent with `kit orchestrate up`. Set `--agent-name 'East challenge host'`
during initialization to label this host in diagnostics. Use the same event token scopes as
for publication. Keep the initialized directory across restarts so the agent
can resume or clean up the Compose projects it claimed.

To enable participant connections, also pass `--relay-origin https://relay.example.org`
and optionally `--relay-listen 127.0.0.1:3400` to `kit orchestrate init`. The
agent prints its local upstream. Edit and reload the challenge host's Caddyfile
to forward the HTTPS relay hostname to that upstream with WebSocket upgrades.
Use a port for each agent on a shared host.

### Set a relay bandwidth ceiling

Add `--bandwidth-kib-per-second 256` to `kit orchestrate init` to set a limit
when configuring the relay. From either VPS, use the publisher directory on
the challenge host to inspect, change, or clear the limit.

```sh
kit orchestrate bandwidth --directory ./publisher
kit orchestrate bandwidth --ssh operator@challenge.example.org \
  --directory /srv/kitsune/publisher --kib-per-second 256
kit orchestrate bandwidth --directory ./publisher --unlimited
```

The default is unlimited. Each new relay connection gets its own upload and
download allowance. At `256`, a connection can send and receive 256 KiB/s in
each direction, with a small burst at the start or after idle time. The cap
covers relayed TCP, each forwarded HTTP request, and WebSocket traffic
through the browser relay. Changes apply to new connections
immediately. Active connections keep their original allowance until they
close or the lease is revoked.

### Start and connect to a lease

Give a challenge `delivery.mode: on_demand` and
`verification: { kind: instance_flag }`. Its declared gateway service receives
`KITSUNE_INSTANCE_FLAG`. Publish the release before importing a new challenge
with the publish option enabled. Make the event live for a player rehearsal.

Use a participant's event API token with `challenge_read` and `submission_create`
from either host. On a workstation, save the platform URL before running these
commands. On either VPS, run them from its initialized Kitsune directory.
Pass the catalogue challenge UUID. The `start`, `status`, and `stop` commands
act on the caller's lease. In team events, teammates share the same lease.
Players can also start and stop that lease in the challenge details and copy
the relay command when it becomes ready. [Player instructions](PLAYERS.md#use-a-managed-instance)

```sh
kit config set-origin https://ctf.example.org
kit orchestrate instance start \
  --event "$event_id" --challenge "$challenge_id" < "$participant_token_file"
kit orchestrate instance status \
  --event "$event_id" --challenge "$challenge_id" < "$participant_token_file"
kit orchestrate instance stop \
  --event "$event_id" --challenge "$challenge_id" < "$participant_token_file"
```

The [API reference](API_ENDPOINTS.md) also covers these operations.
The agent starts a private project from the assigned release and reports ready
after the gateway passes its readiness check. The API accepts flags from the
owning competitor until the lease expires or is stopped. The current rehearsal
leases last up to one hour. They release capacity after the agent confirms
containers, networks, and volumes are gone.

When the lease is ready, run `connect` on your workstation and keep it open.
Use the printed loopback address in any TCP client. For HTTP challenges, open
that address in your browser. The CLI obtains a short-lived ticket for each
connection. The relay checks ownership through the platform API and closes
connections when the lease stops, expires, or the ticket expires.

```sh
kit orchestrate instance connect \
  --event "$event_id" --challenge "$challenge_id" --local-port 8080 \
  < "$participant_token_file"
```

The relay reaches only the gateway service and port from the pinned release.
The runtime keeps the workload ports private.

```mermaid
flowchart LR
    accTitle: Participant access to a private challenge instance
    accDescr: The participant CLI requests an access ticket from the platform API, then connects to the relay hostname on the challenge host. Caddy forwards the WebSocket to the loopback relay. The relay checks the ticket with the platform and dials the declared container service on its private network.
    local["Participant TCP client"] -->|"Loopback"| kit["kit orchestrate instance connect"]
    kit -->|"Request ticket"| api["Platform API"]
    kit -->|"WebSocket over HTTPS"| host["Challenge host Caddy"]
    host --> relay["Loopback relay"]
    relay -->|"Check current ownership"| api
    relay -->|"Pinned service and port"| service["Private instance gateway"]
```

### Enable browser access

Add `browser: true` under `delivery` for a shared or on-demand workload with
HTTP readiness. Verify the declared service serves HTTP and accepts the
public per-instance hostname. Publish the updated release through the normal
preview workflow.

Use a separate domain for workload traffic. For example, the platform can run
at `ctf.example.org` and the browser relay can use `play.example.net`. Prepare
wildcard DNS for `*.play.example.net` and a matching HTTPS certificate on the
challenge host.

```sh
kit config set-origin https://ctf.example.org
kit orchestrate init ./publisher \
  --event "$event_id" --remote https://github.com/example/event-source.git \
  --branch release --runtime-provider docker \
  --relay-origin https://relay.example.org \
  --browser-origin https://play.example.net --browser-listen 127.0.0.1:3401
kit orchestrate up --directory ./publisher < "$operator_token_file"
```

Use the upstream printed by `kit` in the challenge host's Caddyfile. Forward
the wildcard HTTPS host to the browser listener and preserve the request's
`Host` header. The TCP relay hostname uses its own loopback listener.
Edit and reload the host Caddyfile on the challenge VPS.

When a ready release supports browser access, **Open challenge** opens its
lease hostname in a new tab. Kitsune checks the player session, registration,
and lease before forwarding to the declared service. Each hostname has its
own browser access cookie. Stopping the lease, signing out, or expiration
revokes access. After ten minutes, use **Open challenge** again to renew browser
access while the lease remains active. WebSocket upgrades use the same checks.

```mermaid
flowchart LR
    player["Player browser"] -->|"Open challenge"| platform["Kitsune platform"]
    platform -->|"Short-lived form POST"| tls["Challenge VPS wildcard HTTPS"]
    tls -->|"Preserve Host"| relay["Loopback browser relay"]
    relay -->|"Check session and lease"| platform
    relay -->|"Pinned service and port"| workload["Private HTTP gateway"]
```

### Check a multi-service workload

Declare Caddy as the gateway, forwarding to the Next.js service by its
Compose service name. Have the app connect to PostgreSQL and Redis by their
Compose service names. Pin all four images by digest and give the two stores
separate project-local named volumes. Enable Redis persistence if its state
should survive a restart. Use an app readiness route that checks both stores
and declare that path in `delivery.readiness` so Kitsune probes it through
Caddy.

Publish the release, then import it with publication enabled. Rehearse with
two registered competitors and a pool that allows two active leases.

1. Start both leases and open a separate `kit orchestrate instance connect`
   session for each owner. Check that each session reaches its own app through
   Caddy. Write a value through the first app and confirm that the second app
   still sees its original PostgreSQL and Redis values.
2. Use **Admin → Challenges → Instances** or `kit orchestrate challenge
   instances` to confirm that both leases are ready. On the challenge host,
   restart the test services with the existing project volumes attached.
   Confirm that both stores retain the first lease's state after readiness
   recovers.
3. Stop the leases and check that the agent reports them stopped before you
   start another. Stop removes the project's containers, network, and volumes.
   A new lease starts with freshly initialized stores.

## Inspect and stop managed instances

In the web interface, choose the event, open **Admin → Challenges**, and select
the challenge. The **Instances** section shows the owner, status, pool, pinned
release, and expiry. Use **Stop instance** to revoke access and request cleanup.
Use **Refresh** to check whether cleanup has finished.

The summary shows activity for the selected challenge across its releases.
Expand **Event pool capacity** to see how many slots and queue entries the
whole event uses in each pool of the current release. A reserved slot may
belong to a workload that is starting, ready, unhealthy, or stopping. A
queued request can use a free slot, or wait within the configured backlog.

Run the equivalent commands from the platform VPS or challenge VPS. Set
`runtime_directory` to the directory created by `kit init` on the platform VPS
or `kit orchestrate init` on the challenge VPS. The CLI reads the saved
platform URL. You can omit `--directory` when you run the command from
that directory. Use a catalogue challenge UUID and an event-scoped organizer
token with `instance_manage`.

```sh
kit orchestrate challenge instances --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" < "$operator_token_file"

kit orchestrate challenge stats --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" < "$operator_token_file"

kit orchestrate challenge stop --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" --instance "$instance_id" \
  < "$operator_token_file"
```

From a workstation, run `kit config set-origin https://ctf.example.org` once
and omit `--directory` from the examples. The participant commands use the
same [platform URL settings](CLI.md#choose-the-platform-url).

Take the instance UUID from `instances[].id`. Pass `--before` with the
`next_before` value to read the next page when one exists. Once a stop request
succeeds, the platform denies new connections and flag submissions for that
instance. The assigned challenge agent removes the workload and its data.
The pool retains the capacity reservation until cleanup succeeds. Repeating
the same stop request is safe. When cleanup fails, inventory reports
`cleanup_failed` for the stopping instance. Check the assigned agent's journal
with `kit orchestrate logs`. The agent can retry after 15 seconds and uses the
same workload assignment.

The statistics response timestamps the database snapshot in `observed_at`.
`pools[].accepts_requests` describes admission capacity under the current
release. It can be true while the challenge host is offline. Use
`kit orchestrate doctor` from the agent directory to check the provider
connection. The [API reference](API_ENDPOINTS.md) covers these operations.

### Check gateway health

The running Docker or Podman agent rechecks each workload's pinned HTTP or TCP
gateway. Two failed checks mark the instance **Unhealthy** and suspend access
through the relay. A successful check restores the same instance. Assigned
instances retain their data and pool reservation during a gateway outage.
Checks normally run about 15 seconds apart. A disconnected agent or an engine
that cannot be inspected leaves the last reported state visible.

Read the current counts with `kit orchestrate challenge stats` or refresh
**Admin → Challenges → Instances**. If the instance stays unhealthy, use
**Logs** or `kit orchestrate challenge logs` to inspect it. For a shared
challenge with replicas, the relay continues to use its ready replicas.

### Check challenge host availability

From either VPS, list challenge agents using an event token with `instance_manage`.

```sh
kit orchestrate agents --event "$event_id" < "$operator_token_file"
```

Each resident agent checks its container engine and reports about every 10 seconds.
A report older than 45 seconds marks the host offline. On the organizer
**Instances** view, refresh to see these warnings alongside the workload's
last known state. Pass `--before` with `next_before` to read another page of
agents.

| Observation | Recovery |
| --- | --- |
| `offline` | Check the challenge host's network and run `kit orchestrate logs` and `restart` on the challenge VPS or over SSH. Wait for a fresh check-in. |
| `engine_unreachable` | Run `kit orchestrate doctor` to check the provider connection. Restore the container engine on that host. The agent resumes queued work when the engine returns. |
| Agent `connected` and workload `unhealthy` | Use `kit orchestrate challenge logs` for the affected instance. Check `kit orchestrate challenge stats` while the gateway recovers. |

An agent with an unreachable engine waits before claiming more instance
work. If the engine drops during provisioning, the operation can resume on
the same host with its capacity reservation. Cleanup must succeed before the
platform frees the slot. Kitsune hands out warm instances only while their
agent has a fresh check-in and can reach its engine.

For a shared challenge, the relay prefers ready replicas on agents with a
fresh, successful engine check for new connections. If every agent loses that
status, the relay can still use a replica last reported ready. Existing
connections and tickets remain pinned to their selected replicas and continue
to use the workload's normal access and readiness checks.

### Prepare a challenge host for maintenance

Use the agent UUID from `kit orchestrate agents`. Run the commands from either
VPS with an event token that has `instance_manage`.

```sh
kit orchestrate agent pause --event "$event_id" --agent "$agent_id" < "$operator_token_file"
kit orchestrate agents --event "$event_id" < "$operator_token_file"
kit orchestrate agent resume --event "$event_id" --agent "$agent_id" < "$operator_token_file"
```

In **Admin → Live → Challenge hosts**, turn **Accept new workloads** off or on
for the same host. Refresh the host list to check its assignment count.

While placement is paused, the host serves and cleans up existing leases.
Idle standbys are retired and new requests go to another enabled host or wait
within the pool's backlog. The assignment count includes standbys and workloads
awaiting cleanup. Wait for `active_assignments` to reach zero before taking
the host offline. For shared workloads, stop individual replicas after you
have ready capacity on another host. Check publication jobs before stopping a
publisher. The placement setting persists across restarts. Resume it after
maintenance and confirm the host is `connected`.

## Set live pool limits

Publish a managed release with a named pool in `event.yml`. Use a token scoped
to the event with `event_manage`. From either initialized VPS, set the cap on
occupied slots and the backlog beyond free slots. See the current occupancy and
effective limits with `kit orchestrate challenge stats` and an `instance_manage`
token, or open **Event pool capacity** in the challenge admin view.

```sh
kit orchestrate pool set --event "$event_id" --pool compose-east \
  --max-active 4 --max-queued 8 < "$event_token_file"
kit orchestrate pool limits --event "$event_id" --pool compose-east \
  < "$event_token_file"
kit orchestrate pool reset --event "$event_id" --pool compose-east \
  < "$event_token_file"
```

Each release uses the lower of its pinned limits and the live limits for the
pool. Until you reset the live settings, they also apply to new releases that
use the same pool ID. Set both limits to zero to pause admission and startup.
Already admitted work keeps its reservation or queue entry until its normal
lifecycle ends. Agents can still clean up workloads and resume provisioning they
already claimed. Reset the limits before queued requests expire to let agents
claim them again.

### Keep standbys ready

Set `warm_capacity` in `event.yml` or override it from either VPS. Provide an
event token with `event_manage` and configure the challenge agent with a relay.

```sh
kit orchestrate pool set --event "$event_id" --pool compose-east \
  --max-active 8 --max-queued 4 --warm-capacity 2 < "$event_token_file"
```

The agent starts unassigned on-demand stacks from the current releases up to
five minutes before their opening. An eligible player's request can take a
matching standby as soon as it is ready. Each standby is assigned once. Its
network, volumes, and flag stay with that lease until cleanup.

Standbys count toward the pool's active slots. The agent starts queued work
first and removes idle standbys if they hold slots needed by other challenges.
The slots stay reserved until cleanup succeeds. An idle agent replenishes the
standby target when demand leaves room. This works even with a zero backlog
limit when an unassigned standby can give up its slot.

`kit orchestrate challenge stats` and **Event pool capacity** in the organizer
web view show the target and the ready and starting counts. Use
`--warm-capacity 0` to retire standbys. Omit the flag when setting limits to
use the release's target. Changing the target preserves assigned workloads.

### Publish an autoscaling signal

Enable [the private Prometheus listener](DEPLOYMENT.md#health-logging-and-capacity) on
the platform host. From either VPS, choose a published pool and supply an
event token with `event_manage`.

```sh
kit orchestrate pool autoscale set --event "$event_id" --pool compose-east \
  --min-slots 1 --max-slots 8 < "$event_token_file"
kit orchestrate pool autoscale status --event "$event_id" --pool compose-east \
  < "$event_token_file"
kit orchestrate pool autoscale disable --event "$event_id" --pool compose-east \
  < "$event_token_file"
```

The recommendation uses unexpired queued demand, slots still occupied, and
standbys eligible for the current opening window. Its ceiling is the lowest
applicable limit across the configured scaling maximum, current or occupied
release pools, and live pool settings. When the event ends, the recommendation
falls with cleanup and reaches zero when no resources are reserved.

Use `state` and `recommended_slots` to check the result. If a lower cap is
already below occupancy, or releases use the same pool ID with different
providers, Kitsune withholds the recommendation. Wait for cleanup or restore
the prior limit. Use a distinct pool ID for each provider when migrating
workloads. Admission, ownership, and teardown still run through Kitsune.

An external controller can consume the recommendation using the event UUID,
pool ID, and provider labels. This query deduplicates API replicas and discards
samples whose database observation is older than 60 seconds. Replace the
sample labels with those of the target pool.

```promql
max(
  kitsune_runtime_pool_recommended_slots{event_id="EVENT_UUID",pool_id="compose-east",provider="docker"}
  and on (job,instance,event_id,pool_id,provider)
  (time() - kitsune_runtime_pool_observed_timestamp_seconds{event_id="EVENT_UUID",pool_id="compose-east",provider="docker"} < 60)
)
```

Set the Prometheus scrape interval below the freshness window. Use the signal
for infrastructure that can drain occupied workers before scale-down. The
configured bounds are in workload slots. Divide by the number of usable slots
per worker and round up if the controller expects a worker count. Apply limits
and downscale stabilization on the controller too.

- For Kubernetes HPA, expose the query through an external metrics adapter
  and use an `AverageValue` target equal to the number of slots per worker.
  With KEDA, use the Prometheus trigger with `metricType: AverageValue` and
  the same threshold. Set `ignoreNullValues: "false"` so a missing
  recommendation reports an error. [Kubernetes HPA](https://kubernetes.io/docs/concepts/workloads/autoscaling/horizontal-pod-autoscale/) [KEDA Prometheus trigger](https://keda.sh/docs/2.18/scalers/prometheus/) [KEDA metric types](https://keda.sh/docs/2.18/reference/scaledobject-spec/#triggers)
- For Nomad Autoscaler, pass a worker-count query to the `pass-through`
  strategy. Use an instant query and `on_check_error = "fail"` to preserve
  capacity when the check fails. Configure the infrastructure target and
  cooldown in Nomad. [Nomad pass-through strategy](https://developer.hashicorp.com/nomad/tools/autoscaling/plugins/strategy/pass-through) [Nomad scaling policy](https://developer.hashicorp.com/nomad/tools/autoscaling/policy)

The Compose rehearsal verifies this signal through Prometheus. Native
Kubernetes and Nomad workload execution and controller integration remain
pending.

## Read instance logs

In **Admin → Challenges → Instances**, select **Logs** next to an assigned
workload. The panel opens while the challenge agent collects output.
Select **Refresh** for a new snapshot. From either VPS, use the same
directory and organizer token as for inventory.

```sh
kit orchestrate challenge logs --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" --instance "$instance_id" \
  < "$operator_token_file"
```

The CLI returns JSON with `output` and `truncated`. The agent captures up to
100 recent lines per Compose service and returns at most 32 KiB. The platform
strips control characters and redacts direct occurrences of the Kitsune-generated
instance flag. Keep other credentials out of challenge logs.

The request goes to the assigned agent through its existing connection to the
platform API. Audit history records who requested the logs and for which
instance. A delivered result is removed from the capture queue. Abandoned
requests expire after 25 seconds. If capture times out, run
`kit orchestrate doctor` on the challenge VPS and verify that the workload
is still present before retrying.

## Start and stop a shared stack

Use `delivery.mode: shared` for a workload everyone in the event connects
to. Publish and import its managed release using the same Git workflow as
for on-demand challenges. Use a protected exact answer or manual
verification. The agent starts the shared stack without injecting an
instance flag.

The agent requests a shared stack up to five minutes before its opening when
the event and challenge are scheduled or live. Publish the challenge in the
catalogue and start the agent before that window. The opening time is the latest
of the event start, the challenge visibility start, and the release's
`opens_at`. The gateway becomes available when the event is live and the
agent has checked readiness.

In **Admin → Challenges → Instances**, use **Start shared stack** to queue
the current release immediately or resume automatic startup. **Pause shared
startup** and **Stop shared stack** keep it off until an organizer starts it.
Use **Refresh** to see which release is serving players. The same controls
work from the platform VPS and challenge VPS with an event-scoped token
granting `instance_manage`.

```sh
kit orchestrate challenge start --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" < "$operator_token_file"
kit orchestrate challenge stop --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" < "$operator_token_file"
```

Start requests reserve space in the release's pool. A repeated start returns
an existing instance when the desired size is already queued or running.
A failed replica can be retried after the agent cleans it up. Select
**Retry replica** or run `kit orchestrate challenge start`.

Registered players who can see the live challenge can use
`kit orchestrate instance connect` with their participant tokens. The agent
cleans up when an organizer stops the challenge, the release retires, or
the event ends.

### Stop one shared replica

In **Admin → Challenges → Instances**, select **Stop replica** on the affected
row. From either VPS, list the replicas with `kit orchestrate challenge instances`
and copy the affected instance's UUID. Use an event token with `instance_manage`.

```sh
kit orchestrate challenge stop --event "$event_id" --challenge "$challenge_id" \
  --instance "$instance_id" < "$operator_token_file"
```

Kitsune revokes access to that replica and keeps ready siblings serving.
The assigned agent deletes its containers and data before releasing its slot.
While the challenge remains eligible for automatic startup, the scheduler
uses the saved target and the latest release to replace missing capacity.
Stopping the only ready replica interrupts the challenge until another is ready.

### Set the shared replica count

From either VPS, set the desired replica count with an `instance_manage` token.
In **Admin → Challenges → Instances**, the **Set replicas** control changes the
same target. **Serving** counts gateways accepting new connections. **Staged**
counts ready replicas of a release waiting to open or take over the route.

```sh
kit orchestrate challenge replicas --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" --count 2 < "$operator_token_file"
kit orchestrate challenge stats --directory "$runtime_directory" \
  --event "$event_id" --challenge "$challenge_id" < "$operator_token_file"
```

The target starts at one and is bounded by the release's declared capacity and
the platform maximum of 16. Each replica uses one active pool slot and has its
own containers, network, and local volumes. Replicate workloads that can serve
players independently. Local state stays with the replica that created it.
New TCP connections go to a ready replica, and each established connection
stays on the replica it selected. Lowering the target keeps ready replicas
first, giving priority to hosts with a fresh, successful engine check. It
revokes access to removed replicas. The assigned agents delete their local
volumes before the pool frees those slots. **Stop shared stack** stops all
replicas and pauses startup while retaining the target.

Allow enough free pool slots to stage every replacement replica alongside the
serving release. Kitsune keeps the current release serving until the new
release opens and its full target is ready on agents with fresh, successful
engine checks. Cutover revokes the old relay tickets and requests cleanup.
If capacity is tight or a replacement replica fails, the current release
keeps serving. Use **Retry replica** after cleanup to retry the failed startup.

## Run release validation

Authors can run `kit challenge validate` against a local Git checkout or bare
mirror with a Git version that supports `--no-lazy-fetch`. Resolve a local
release branch or pass a full commit ID. The command
reads the Git tree at that commit, so stage and commit the proposed changes
before running it. It reports the commit, delivery mode, compatible pools, and
schedule for each challenge. Pass `--previous-commit` to see added, changed, and
removed challenge IDs.

```sh
kit challenge validate --repository ./event-source --branch release
kit challenge validate --repository ./event-source \
  --commit "$PROPOSED_COMMIT" --previous-commit "$PUBLISHED_COMMIT"
```

The report contains `source.commit` and a `source.challenges` object
keyed by challenge ID. Without a comparison, `changes` is null. With
`--previous-commit`, `changes.added`, `changes.changed`, and
`changes.removed` list the affected challenge IDs. For example, a file
change to an existing `paper-trail` attachment appears under
`changes.changed` even if its manifest stays identical.

## Validate a content-only example

Start in an empty local Git repository with `event.yml` at its root.
The event manifest can omit runtime pools when it has only content or
external challenges.

```sh
git init -b release event-source
cd event-source
mkdir paper-trail
```

```yaml
version: 1
challenges:
  - manifest: paper-trail/challenge.yaml
```

Put this declaration in `paper-trail/challenge.yaml` and create
`paper-trail/dispatch.txt` with the fictional dispatch that players read.
This example names a secret as its verification input. The validator
reads the name from Git and checks its syntax.

```yaml
version: 1
id: paper-trail
name: Paper Trail
category: Warmup
description: Read the dispatch and identify the repeated word.
attachments: [dispatch.txt]
scoring: { kind: static, points: 100 }
verification: { kind: secret, secret: PAPER_TRAIL_FLAG }
delivery: { mode: content }
```

For a practice dispatch, use the two lines below. The second revision can
change the time without changing the answer, which is `lantern`.

```text
A lantern at dawn.
Leave the lantern by the door.
```

Commit the three files and run the validator from the source repository.
Then revise the dispatch, commit that change, and compare the two commits.

```sh
git add event.yml paper-trail/challenge.yaml paper-trail/dispatch.txt
git commit -m 'Add Paper Trail challenge'
previous_commit=$(git rev-parse HEAD)
kit challenge validate --commit "$previous_commit"

# After editing paper-trail/dispatch.txt:
git add paper-trail/dispatch.txt
git commit -m 'Revise the Paper Trail dispatch'
kit challenge validate --commit "$(git rev-parse HEAD)" --previous-commit "$previous_commit"
```

## Configure a Git source

### Link a Git source with `kit`

Create the destination event and copy its UUID from `GET /api/v1/events`.
Git must be installed on the host running `kit`. For push delivery, link the
remote directly so the publisher can fetch the release branch from GitHub.

```sh
kit orchestrate source link --directory ./my-event --event "$event_id" \
  --remote https://github.com/example/event-source.git --branch release
kit orchestrate source check --directory ./my-event --event "$event_id"
kit up --directory ./my-event
```

Use `ssh://git@github.com/example/event-source.git` for SSH. For a private
remote, configure the host's Git credential helper for HTTPS or the SSH
identity and known hosts for SSH. Use the same account for linking and running
the publisher. Keep credentials out of the URL. To use a local checkout or bare
repository, pass `--repository ./event-source` in place of `--remote`.

The link copies Git objects into a read-only mirror for the API. Apply the
configuration with `kit up`. Refresh and check the mirror from the host:

```sh
kit orchestrate source refresh --directory ./my-event --event "$event_id"
kit orchestrate source check --directory ./my-event --event "$event_id"
```

From the challenge VPS, pass `--ssh operator@platform.example.org` and the
absolute platform instance path to the `kit orchestrate source` commands.
The platform account needs `kit` and access to the Git repository.

### Queue validation from a GitHub push

Find the numeric `id` from GitHub's repository API or a push payload.
Generate a unique signing secret for each event, for example with
`openssl rand -hex 32`, and store it in your secrets manager. Provide the
value on standard input to configure a linked source in a CLI-created instance.
This example reads from a private file containing the signing secret.

```sh
kit orchestrate source webhook --directory ./my-event --event "$event_id" \
  --repository-id "$github_repository_id" < "$signing_secret_file"
kit up --directory ./my-event
```

Use the same secret in the GitHub repository's webhook settings. Configure
the endpoint
`https://your-kitsune-host/api/v1/events/{event_id}/challenge-source/webhook`,
the `application/json` content type, and push events.

Kitsune authenticates the raw request and queues the commit before returning
`202`. Redelivery returns the original job ID for the same commit and source.
Branch deletions and deliveries for other branches return `204`. Run
`kit orchestrate source refresh` or keep `kit orchestrate source watch` running
on the platform host so the API sees the updated branch. Kitsune checks that the exact
delivered commit belongs to the mirrored release branch and retries up to five
times while waiting for it. Validation compares the old and new committed
trees from the delivery and reports added, changed, and removed challenges.

With `challenge_manage` for the event, open **Admin → Challenges → Git
validation** or use `GET /api/v1/events/{event_id}/challenge-source/syncs`
to see the latest 30 jobs. A job can be queued, validating, validated, or failed.
If the previous commit is missing or invalid, the job reports that comparison
was unavailable. Use the import workflow to add challenge records to the catalog.

### Supply exact answers to the API

For `verification: { kind: secret, secret: PAPER_TRAIL_FLAG }`, supply the
answer to the linked source before importing the challenge. This example
reads the answer from a private file.

```sh
kit orchestrate source answer --directory ./my-event --event "$event_id" \
  --name PAPER_TRAIL_FLAG < "$answer_file"
kit up --directory ./my-event
```

Each `kit` command reads one UTF-8 value of up to 4096 bytes on standard input.
Compose passes the values from the private, Git-ignored `.challenge.env` file
to the API. A later invocation replaces the named setting. Updating an answer
here affects future imports. Existing catalog entries keep their original
verification rules.

Kitsune checks an exact answer case-sensitively, trims leading and trailing
whitespace, and stores its digest. The preview reports an unconfigured answer
by its reference name. `manual` and `instance_flag` need no exact answer.
`delivery.secrets` names workload requirements, which are separate from answer
configuration.

### Import with `kit`

Use an event API token with `challenge_manage`. First inspect the branch and
commit. Use the full commit from the response for the import.

```sh
kit orchestrate import --event "$event_id" < "$operator_token_file"
kit orchestrate import --event "$event_id" --commit "$commit" --publish \
  < "$operator_token_file"
```

Run these commands from either initialized host directory. On a workstation,
save the platform URL with `kit config set-origin`. Omit `--publish` to create
drafts. After verifying a release for a managed draft, run the same preview
again and use `--publish` to activate it.

### Import through the API

Use `GET /api/v1/events/{event_id}/challenge-import` to preview the branch
and its exact commit. Send that commit to `POST` on the same path. Both
operations require `challenge_manage`. A changed branch returns `409`
and requires a new preview. Import creates new records and publishes eligible
drafts in one transaction. Correct blocked entries before trying again.
[Git import request fields](API_OPTIONS.md#import-challenges-from-git)

Imported records default to draft. With publication enabled, shared and
on-demand workloads need a verified release for the reviewed commit. If you
already imported that commit as a draft, publish the workload release and
refresh **Import from Git**. A **Ready to publish** draft can become visible
without re-creating its catalogue entry, answers, or hints. Plugin-scored
challenges import as drafts. The import records the pinned commit and manifest
path. Attachment files remain in Git, so link player downloads from
organizer-controlled hosting.

## Event manifest fields

Put `event.yml` at the repository root. Each member points to a `challenge.yml` or
`challenge.yaml` in the repository. A member can narrow the event's opening and retirement
window by setting its own `opens_at` or `retires_at`. Runtime pools declare the
provider they serve. Each managed challenge must have at least one enabled
pool with a matching provider. Times are RFC 3339 strings with an offset, such
as `2026-12-05T10:00:00Z`. When both times are set, retirement follows opening.

| `event.yml` field        | Required | Accepted value                                                                                                                                                                                                                      |
| ------------------------ | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `version`                | Yes      | Integer `1`                                                                                                                                                                                                                         |
| `opens_at`, `retires_at` | No       | Timestamp or `null`. Omit to leave that bound unset                                                                                                                                                                                 |
| `challenges`             | Yes      | Array of up to 256 membership objects. Each has a required `manifest` path from the Git root and optional `opens_at` and `retires_at`. Omitted member dates inherit the event bounds. An override must stay inside the event window |
| `pools`                  | No       | Array of runtime pool objects. Defaults to `[]`                                                                                                                                                                                     |

Each pool requires a unique `id`, a `provider` (`docker`, `podman`,
`kubernetes`, or `nomad`), an `enabled` Boolean, and nonnegative integer
`max_active` and `max_queued` values that fit in 32 bits. An enabled pool
needs `max_active >= 1`. `warm_capacity` defaults to `0` and cannot exceed
`max_active`. The CLI uses compatible enabled pools for validation. These
capacities declare the release policy. Operators can
[set live limits and warm capacity](#set-live-pool-limits) through the CLI.

```yaml
version: 1
opens_at: 2026-12-05T10:00:00Z
retires_at: 2026-12-05T17:00:00Z
pools:
  - id: compose-east
    provider: docker
    enabled: true
    max_active: 12
    max_queued: 20
    warm_capacity: 2
challenges:
  - manifest: relay/challenge.yml
```

## Challenge manifest fields

Put each challenge in its own directory and list its `challenge.yml` or
`challenge.yaml` under `challenges` in `event.yml`. Both manifests use a single UTF-8 YAML mapping
up to 128 KiB. The validator rejects unknown manifest-level keys, YAML aliases,
anchors, and explicit tags. Keep application settings such as `state`,
`tags`, `answers`, and `max_attempts` in the web editor or API.
[API challenge fields](API_OPTIONS.md#create-a-challenge)

| `challenge.yml` field             | Required | Accepted value                                                                                                                           |
| --------------------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `version`                         | Yes      | Integer `1`                                                                                                                              |
| `id`                              | Yes      | Unique within the event. 1–63 lowercase ASCII letters, digits and hyphens, beginning and ending with a letter or digit                   |
| `name`, `category`, `description` | Yes      | Nonempty strings. Write the player prompt in Markdown                                                                                    |
| `attachments`                     | No       | Unique paths relative to the manifest directory. Each target must be a regular committed file. Defaults to `[]`                          |
| `hints`                           | No       | Array of objects with unique integer `id`, nonempty Markdown `content`, and nonnegative integer `cost`. Start IDs at 1. Defaults to `[]` |
| `scoring`                         | Yes      | Tagged scoring object from the table below                                                                                               |
| `verification`                    | Yes      | Tagged verification object from the table below                                                                                          |
| `delivery`                        | Yes      | Tagged delivery object. Its `mode` determines the accepted fields                                                                        |

| `scoring.kind` | Other fields                                                                                                      |
| -------------- | ----------------------------------------------------------------------------------------------------------------- |
| `static`       | Required `points`, a nonnegative integer                                                                          |
| `dynamic`      | Required integers `initial`, `minimum`, and `decay`. Require `0 <= minimum <= initial` and `decay >= 1`           |
| `plugin`       | Required nonempty strings `plugin` and `strategy`. The declaration validates. Plugin scoring is under development |

| `verification.kind` | Other fields                                                                                          |
| ------------------- | ----------------------------------------------------------------------------------------------------- |
| `secret`            | Required `secret`, a protected name matching `[A-Z][A-Z0-9_]{0,127}`. For example, `PAPER_TRAIL_FLAG` |
| `manual`            | None. An organizer reviews the answer                                                                 |
| `instance_flag`     | None. Requires `delivery.mode: on_demand`                                                             |

Use a secret name in Git and keep the answer in your deployment environment.
The validator checks the reference's syntax.

## Delivery options

Choose `content` for text and files, or `external` for a service
hosted by the organizer. For example, an external connection can be
`https://challenge.example.org/` or `tcp://challenge.example.org:31337`.
The managed delivery declarations are `shared` for a common event
service and `on_demand` for a per-entrant instance. For either, declare
the provider, native workload file, player-facing service and port, and
an HTTP or TCP readiness check. Docker and Podman use `compose.yml` or
`compose.yaml`. Kubernetes uses workload YAML. Nomad uses `nomad.hcl`.

| `delivery.mode`       | Additional fields                                                                                                                                                |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `content`             | None. Example `{ mode: content }`                                                                                                                                |
| `external`            | Required `connection`. Use an absolute HTTP(S) URL with a host or `tcp://host:port` with a nonzero port. Credentials, query strings and fragments are disallowed |
| `shared`, `on_demand` | Required `provider`, `workload`, `service`, `port`, and `readiness`. Optional `builds` and `secrets` arrays default to `[]`                                      |

| Managed field | Accepted value                                                                                                                                                                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `provider`    | `docker`, `podman`, `kubernetes`, or `nomad`. The event must have an enabled pool for that provider                                                                                                                                               |
| `workload`    | Relative path to a separate, committed UTF-8 file up to 1 MiB. Docker and Podman require `compose.yml` or `compose.yaml` with a top-level `services` key. Each Kubernetes YAML document needs `apiVersion` and `kind`. Nomad requires `nomad.hcl` |
| `service`     | Lowercase identifier using the challenge ID syntax                                                                                                                                                                                                |
| `port`        | Integer from 1 through 65535                                                                                                                                                                                                                      |
| `readiness`   | `{ type: tcp }` or `{ type: http, path: /health }`. The HTTP path begins with a single slash and excludes whitespace, backslashes, control characters, and fragments                                                                              |
| `browser`     | Optional Boolean, defaults to `false`. Enable a dedicated per-instance browser hostname with `true` and HTTP readiness                                                                                                                            |
| `builds`      | Each item has a unique lowercase `image` key, committed `context` directory, and `dockerfile` path relative to that context. `context: .` means the challenge directory                                                                           |
| `secrets`     | Up to 32 unique protected names using the same syntax as `verification.secret`. Compose workloads mount each declared secret in at least one service                                                                                              |

Use forward-slash paths up to 512 bytes. Avoid absolute paths, `.` or `..`
segments, `.git`, backslashes, and colons. The build-context value `.` is an
explicit exception. Git symlinks and submodules cannot stand in for required
regular files or directories.

```yaml
version: 1
id: relay
name: Relay
category: Web
description: Request a dedicated relay.
attachments: [relay.txt]
hints:
  - { id: 1, content: Start with the relay, cost: 0 }
scoring: { kind: static, points: 100 }
verification: { kind: instance_flag }
delivery:
  mode: on_demand
  provider: docker
  workload: compose.yaml
  service: gateway
  port: 8080
  readiness: { type: http, path: /health }
  builds:
    - { image: gateway, context: gateway, dockerfile: Dockerfile }
  secrets: [RELAY_KEY]
```

Workload and attachment paths are relative to the challenge manifest. The build
context is relative to the challenge manifest and a context of `.` uses the challenge
directory. The Dockerfile path is relative to that context. Use protected
secret names such as `RELAY_KEY`. A fixed answer can reference a protected
secret with `verification: { kind: secret, secret: RELAY_FLAG }`.
You can also declare `verification: { kind: manual }`.
`instance_flag` requires `on_demand` delivery.

The validator checks manifest structure, file references, pool compatibility,
and the basic document shape of Compose and Kubernetes YAML. It compares
workload and attachment blobs, build-context trees, schedules, and pool policy
when reporting changed challenges. The disposable Compose preview additionally
validates the runtime settings it supports. The release milestones track native
Nomad jobspec validation and managed publication on Kubernetes and Nomad.
[Release milestones](plan/MILESTONES.md#06-declarative-challenge-deployment)
