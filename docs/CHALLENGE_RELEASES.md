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

Use `delivery.mode` to choose `content`, `external`, `shared`, or `on_demand`.
For `external`, provide a connection using `https://`, `http://`, or
`tcp://host:port`. For `shared` or `on_demand`, declare the provider, native
workload file, player-facing service and port, and an HTTP or TCP readiness
check. Docker and Podman use `compose.yml` or `compose.yaml`. Kubernetes uses
workload YAML. Nomad uses `nomad.hcl`.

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

The validator checks manifest structure, file references, pool compatibility,
and the basic document shape of Compose and Kubernetes YAML. It compares
workload and attachment blobs, build-context trees, schedules, and pool policy
when reporting changed challenges. Provider policy checks, native Nomad jobspec
validation, remote Git synchronization, previews, and publication are tracked
in the release milestones. [Release milestones](plan/MILESTONES.md#06-declarative-challenge-deployment)
