# Set up challenge orchestration

## Set up challenge delivery

Start Kitsune and create the destination event. Put the challenge definitions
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
6. Open **Admin → Challenges → Import from Git** and check the displayed
   commit. Import the new records as drafts, or choose to publish eligible
   content and external challenges on import.

| Goal                             | Delivery mode | What operators can do today                                                                                                                                  |
| -------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Publish a text challenge         | `content`     | Import from Git. Host player downloads separately and add their links to the challenge description                                                           |
| Give players access to a service | `external`    | Deploy the service on infrastructure you control, verify it from a player network, and set `delivery.connection` to the resulting endpoint before committing |
| Declare a shared stack           | `shared`      | Preview and publish the pinned Compose artifact. Kitsune imports the challenge as a draft                                                                    |
| Declare a per-entrant stack      | `on_demand`   | Preview and publish the pinned Compose artifact. Kitsune imports the challenge as a draft                                                                    |

Image builds, managed instance startup, provider connections, and autoscaling
are pending. The CLI preview uses a local Compose provider.
Native Kubernetes and Nomad deployment remain planned. Use `external` for player-facing services you need to
run today. The [milestone ledger](plan/MILESTONES.md#06-declarative-challenge-deployment)
tracks the managed setup path and its installed CLI commands.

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
Preview currently accepts prebuilt images and has no access to production
secret references. It rejects host mounts, published ports, external networks,
and privileged containers. The CLI starts a fresh Compose project, checks the
declared service port and HTTP or TCP readiness rule, then removes the
containers, network, and volumes. If cleanup fails, the CLI reports where
it retained the preview files.

In the multi-service example below, the CLI probes the challenge's Caddy
container on its private address. The preview has its own Compose project
and publishes no host ports.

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

## Publish a Compose workload

Link the Git source to the event and apply that binding with `kit up`.
Create an event-scoped API token under **Account security** with
`challenge_manage` and `instance_manage`. Store the token privately and
pass it on standard input. This example reads from a private token file.

```sh
kit challenge source refresh --directory ./my-event --event "$event_id"
kit challenge publish --directory ./my-event --event "$event_id" \
  --commit "$commit" --challenge relay < "$operator_token_file"
kit challenge release --directory ./my-event --event "$event_id" \
  --challenge relay < "$operator_token_file"
```

Use the full commit ID at the tip of the linked branch. The publisher starts
a disposable preview and submits the digest of the artifact after readiness
and cleanup succeed. The API trusts the scoped publisher to run the preview
and independently checks the artifact against the mirrored commit. The
publication receipt identifies the saved commit, release ID, and artifact
digest. The saved workload includes provider, route, schedule, and pinned
image references. Manage catalog visibility in **Admin → Challenges**.
Managed instance startup is pending.

A failed preview preserves the current release. A late publisher cannot
replace a newer release. To restore an earlier workload, revert its changes
in a new commit, refresh the mirror, and publish the new commit.

### Publish Compose workloads from pushes

Start with a [CLI-installed Kitsune instance](DEPLOYMENT.md#create-an-instance)
and a destination event. Commit the [digest-pinned Compose example](#try-a-digest-pinned-compose-challenge)
to your release branch for the first rehearsal. Run the publisher on the Linux
host that holds the instance directory and can reach the Compose network.

1. [Link the Git source](#link-a-git-source-with-kit) to the event UUID. The
   same UUID identifies the source, the webhook, and the publisher's event.
2. [Configure GitHub push delivery](#queue-validation-from-a-github-push).
   Use `kit up --directory ./my-event` to apply the Git binding and signing
   secret to the running API.
3. Open **Account security → API tokens**. Create a token restricted to the
   event with `challenge_manage` and `instance_manage`, and store it in a
   private file or secrets manager. The token authenticates the publisher's
   API calls. The webhook has its own signing secret.
4. Start the publisher in a terminal, then push a new commit to the release
   branch. For a first run, push the example after the worker starts or make
   another commit on that branch.

```sh
kit challenge publisher --directory ./my-event --event "$event_id" \
  < "$operator_token_file"
```

The publisher uses the local web listener configured by `kit init`, normally
`http://localhost:3000`. The web app forwards `/api/v1` to Kitsune. GitHub
reaches that same API through the public HTTPS origin you configure on the host.
The publisher fetches the release branch into the instance mirror, claims work
from the API, and reports the result after testing the private Compose endpoint.

```mermaid
flowchart LR
    accTitle: GitHub push through Compose publication
    accDescr: GitHub sends a signed webhook through the public web listener to the Kitsune API. The host publisher fetches Git objects into the instance mirror, which the API reads. The publisher claims work through the local web listener and checks a disposable Compose preview.
    git["GitHub"] -->|"Signed push over HTTPS"| proxy["Host Caddy"]
    proxy --> web["Kitsune web listener"]
    web -->|"/api/v1"| api["Kitsune API"]
    publisher["kit challenge publisher"] -->|"Event API token"| web
    publisher -->|"Fetch release branch"| git
    publisher --> mirror["Instance Git mirror"]
    api -->|"Validate exact commit"| mirror
    publisher -->|"Check readiness"| preview["Disposable Compose project"]
```

A signed push whose exact commit validates at the mirrored tip queues previews
for the Compose challenges declared in that revision. The publisher checks
readiness and cleans up each preview before Kitsune records the release.
If the branch advances or a preview fails, the current release stays available.
Push a corrected commit or use `kit challenge publish` to retry the current tip.

Run the publisher under a service supervisor for continuous operation. Keep
the same instance directory and runtime connection on restart so the worker can
remove previews left by an interrupted run. Once an abandoned claim expires,
the job can be claimed again. For a scheduled run, pass `--once` to check for
and process at most one job.

```sh
kit challenge publication-jobs --directory ./my-event --event "$event_id" \
  < "$operator_token_file"
kit challenge release --directory ./my-event --event "$event_id" \
  --challenge relay < "$operator_token_file"
```

Job history includes the commit, challenge ID, attempts, and either the release
ID or a failure reason. Match `source_commit` to the pushed commit and confirm
that the job's `release_id` matches the ID returned by `kit challenge release`.

| Symptom                          | Check                                                                                                                                    |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| GitHub reports `401`             | Check the repository's numeric ID, the shared signing secret, and that `kit up` applied the webhook configuration                        |
| GitHub reports `204`             | Check that the delivery is a push to the linked branch and that it contains a commit                                                     |
| Validation cannot see the commit | Run `kit challenge source refresh`, check the remote credentials, and compare the reported commit from `kit challenge source check`      |
| The publisher reports `403`      | Check the token's event restriction and its `challenge_manage` and `instance_manage` scopes                                              |
| `preview_failed`                 | Read the publisher log, confirm the runtime can pull the pinned images, and reproduce the readiness check with `kit orchestrate preview` |

The API reference covers [job history, claims, and outcomes](API_ENDPOINTS.md).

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
kit challenge source link --directory ./my-event --event "$event_id" \
  --remote https://github.com/example/event-source.git --branch release
kit challenge source check --directory ./my-event --event "$event_id"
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
kit challenge source refresh --directory ./my-event --event "$event_id"
kit challenge source check --directory ./my-event --event "$event_id"
```

### Queue validation from a GitHub push

Find the numeric `id` from GitHub's repository API or a push payload.
Generate a unique signing secret for each event, for example with
`openssl rand -hex 32`, and store it in your secrets manager. Provide the
value on standard input to configure a linked source in a CLI-created instance.
This example reads from a private file containing the signing secret.

```sh
kit challenge source webhook --directory ./my-event --event "$event_id" \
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
`kit challenge source refresh` or keep the publisher running so Kitsune sees
the updated branch. Kitsune checks that the exact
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
kit challenge source answer --directory ./my-event --event "$event_id" \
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

### Import through the API

Use `GET /api/v1/events/{event_id}/challenge-import` to preview the branch
and its exact commit. Send that commit to `POST` on the same path. Both
operations require `challenge_manage`. A changed branch returns `409`
and requires a new preview. Already imported source IDs are skipped.
Import creates all new records in one transaction. Correct blocked entries
before trying again. [Git import request fields](API_OPTIONS.md#import-challenges-from-git)

Imported records default to draft. You can request publication for new
content and external challenges. Managed workloads and plugin scoring
always import as drafts. The import records the pinned commit and manifest
path. Attachment files remain in Git, so link any player downloads from
organizer-controlled hosting. Import preserves existing records on retry
or when a newer commit has a previously imported ID. It leaves changes,
retirement, workload deployment, and attachment delivery to their release
workflows.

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
capacities declare runtime policy.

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
| `builds`      | Each item has a unique lowercase `image` key, committed `context` directory, and `dockerfile` path relative to that context. `context: .` means the challenge directory                                                                           |
| `secrets`     | Unique protected names using the same syntax as `verification.secret`                                                                                                                                                                             |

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
