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

## Event manifest

Put `event.yml` at the repository root. Each member points to a `challenge.yml`
in the repository. A member can narrow the event's opening and retirement
window by setting its own `opens_at` or `retires_at`. Runtime pools declare the
provider they serve. Each managed challenge must have at least one enabled
pool with a matching provider.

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

## Challenge manifest

Choose `content` for text and files, or `external` for a service
hosted by the organizer. For example, an external connection can be
`https://challenge.example.org/` or `tcp://challenge.example.org:31337`.
The managed delivery declarations are `shared` for a common event
service and `on_demand` for a per-entrant instance. For either, declare
the provider, native workload file, player-facing service and port, and
an HTTP or TCP readiness check. Docker and Podman use `compose.yml` or
`compose.yaml`. Kubernetes uses workload YAML. Nomad uses `nomad.hcl`.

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
