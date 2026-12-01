# Validate a challenge release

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

```yaml
version: 1
challenges:
  - manifest: paper-trail/challenge.yml
```

Put this declaration in `paper-trail/challenge.yml` and create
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

Commit the three files and run the validator from the source repository.
Then revise the dispatch, commit that change, and compare the two commits.

```sh
git add event.yml paper-trail/challenge.yml paper-trail/dispatch.txt
git commit -m 'Add Paper Trail challenge'
previous_commit=$(git rev-parse HEAD)
kit challenge validate --commit "$previous_commit"

# After editing paper-trail/dispatch.txt:
git add paper-trail/dispatch.txt
git commit -m 'Revise the Paper Trail dispatch'
kit challenge validate --commit "$(git rev-parse HEAD)" --previous-commit "$previous_commit"
```

## Event manifest fields

Put `event.yml` at the repository root. Each member points to a `challenge.yml`
in the repository. A member can narrow the event's opening and retirement
window by setting its own `opens_at` or `retires_at`. Runtime pools declare the
provider they serve. Each managed challenge must have at least one enabled
pool with a matching provider. Times are RFC 3339 strings with an offset, such
as `2026-12-05T10:00:00Z`. When both times are set, retirement follows opening.

| `event.yml` field        | Required | Accepted value                                                                                                                                                                                                            |
| ------------------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `version`                | Yes      | Integer `1`                                                                                                                                                                                                               |
| `opens_at`, `retires_at` | No       | Timestamp or `null`. Omit to leave that bound unset                                                                                                                                                                       |
| `challenges`             | Yes      | Array of membership objects. Each has a required `manifest` path from the Git root and optional `opens_at` and `retires_at`. Omitted member dates inherit the event bounds. An override must stay inside the event window |
| `pools`                  | No       | Array of runtime pool objects. Defaults to `[]`                                                                                                                                                                           |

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

Put each challenge in its own directory and list its manifest under
`challenges` in `event.yml`. Both manifests use a single UTF-8 YAML mapping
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

Workload and attachment paths are relative to `challenge.yml`. The build
context is relative to `challenge.yml` and a context of `.` uses the challenge
directory. The Dockerfile path is relative to that context. Use protected
secret names such as `RELAY_KEY`. A fixed answer can reference a protected
secret with `verification: { kind: secret, secret: RELAY_FLAG }`.
You can also declare `verification: { kind: manual }`.
`instance_flag` requires `on_demand` delivery.

The validator checks manifest structure, file references, pool compatibility,
and the basic document shape of Compose and Kubernetes YAML. It compares
workload and attachment blobs, build-context trees, schedules, and pool policy
when reporting changed challenges. Provider policy checks, native Nomad jobspec
validation, remote Git synchronization, previews, and publication are tracked
in the release milestones. [Release milestones](plan/MILESTONES.md#06-declarative-challenge-deployment)
