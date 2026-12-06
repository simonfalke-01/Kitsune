# Milestones

Each exit criterion requires passing focused tests and ledger evidence.

- [x] 01 — Workspace, CI, ledger, KCL/CLA/NOTICE, and exhaustive CTFd parity
  inventory exist; base format/lint checks pass.
- [x] 02 — Core domain, scoring, typed events, adapters, four modes, migrations,
  and PostgreSQL store pass unit/integration tests.
- [ ] 03 — Secured REST/WS/SSE API, full auth/RBAC/audit, and OpenAPI contracts
  pass integration tests.
- [ ] 04 — Jeopardy is end-to-end through player/admin web UX and live board.
- [ ] 05 — Discord, import/export, S3, SMTP, Prometheus, and OTel adapters work
  and default off; Grafana can consume the shipped telemetry through documented,
  provisionable data-source definitions and maintained dashboards.
- [ ] 06 — The [declarative Kitsune orchestration workflow](#06-declarative-challenge-deployment)
  deploys managed challenges through Kubernetes, Docker/Podman, or Nomad as
  declared in `challenge.yml` with a native workload file.
  Dynamic instances support isolation, quotas, flag rotation, health, reaping,
  demand-aware provisioning, configurable warm capacity, and safe autoscaling
  backpressure. Operators can set a maximum bandwidth per connection through
  the challenge host relay. The installed `kit orchestrate` command group
  covers source and release setup, provider connections, runtime pools,
  routing, and autoscaling. The challenge host runs a resident agent that pulls
  work from the platform API. `kit orchestrate up` and `kit orchestrate down`
  manage the agent. Verify start, stop, replicas, statistics, and logs for individual
  challenges through both the CLI and the organizer web interface. Operators
  can use `kit orchestrate` for event setup and live incident recovery from
  either the platform VPS or the challenge VPS.
- [ ] 07 — KotH ticks, claims, defense, scoring, and realtime UX work.
- [ ] 08 — A&D rounds, vulnboxes, flags, submissions, checkers, SLA, anti-abuse,
  and score breakdown work.
- [ ] 09 — Typed automation DAG, visual editor, execution history, dry-run,
  SSRF-safe actions, and signed webhook delivery work.
- [ ] 10 — [Extensible plugin support](#10-extensible-plugin-support) lets
  third-party authors add Kitsune capabilities through a versioned SDK and
  published extension points. Ship the Component Model host, WIT SDK,
  capability sandbox, two plugins, an alternate theme, installs, a registry,
  and plugin management in the CLI and web.
- [ ] 11 — Lean/full profiles and zero-configuration bootstrap work.
  Interactive `kit init` offers built-in cache and event bus or a scale
  profile with configured Redis and NATS JetStream. Switch an installed
  Compose instance between Lean and Scale through `kit` and verify that
  returning to Scale reuses its adapter volumes.
- [ ] 12 — All player/admin/auth surfaces, including a polished live-ops and
  system/instance-health workspace, design library, theming, i18n, responsive
  behavior, and WCAG AA pass with neutral mascot slots.
- [ ] 13 — Kitsune platform deployment with Compose, OCI/Podman, Helm,
  Terraform, raw Kubernetes, and native Nomad works and is documented.
  Kubernetes and Nomad have independent non-Compose install and runtime paths.
  Starting with the
  installed `kit` binary, `kit init <directory>` creates an instance directory
  with configuration and deployment files ready for `kit up`. By default,
  `kit init` pulls the release's pinned images from GHCR. An operator
  can start the instance, create the first administrator, and verify the
  deployment without a source checkout, browser setup, or hand-edited
  configuration. Non-development infrastructure and lifecycle operations use
  the installed CLI, including platform configuration, upgrades, rollback,
  backups, recovery, diagnostics, and shutdown. CI builds the API and web OCI
  images. A published release delivers both images and a downloadable `kit`
  binary pinned to the matching image digests. Every CLI command works and is
  documented.
- [ ] 14 — Unit, integration, contract, component, and 10k load tests meet
  gates. CI builds the API and web OCI images, and the release workflow builds
  the `kit` binary. Scans, coverage, and performance budgets pass.
- [ ] 15 — The searchable mdBook and generated API reference are accurate,
  build with the web image, and are available through the web interface.
  Rich seed data works.
- [ ] 16 — Original hand-authored Kon state art, restrained animation, identity,
  tone/de-brand/white-label behavior, and lore polish are complete.
- [ ] 17 — Every §14 box is independently audited green; no forbidden placeholder
  logic or skipped tests exist; final smoke and full suites pass.

## 06. Declarative challenge deployment

- [ ] 06.1 — [Git source and delivery modes](../design/INTERFACE_CONTRACT.md#061-git-source-and-delivery-modes)
- [ ] 06.2 — [Build, preview, and publish](../design/INTERFACE_CONTRACT.md#062-build-preview-and-publish)
- [ ] 06.3 — [Kitsune-managed runtime lifecycle](../design/INTERFACE_CONTRACT.md#063-kitsune-managed-runtime-lifecycle)
- [ ] 06.4 — [Author, operator, and player workflows](../design/INTERFACE_CONTRACT.md#064-author-operator-and-player-workflows)
- [ ] 06.5 — [Provider integration and capacity](../design/INTERFACE_CONTRACT.md#065-provider-integration-and-capacity)
- [ ] 06.6 — `kit orchestrate`. From an installed `kit` binary
  and a running Kitsune instance, register an event's Git source, configure
  push delivery, and use `kit orchestrate` to connect Kubernetes, Docker/Podman,
  or Nomad and configure runtime pools, player-facing routing, quotas, warm
  capacity, and the autoscaler. The command checks connections and reports
  health, capacity, and actionable errors. Run per-challenge commands from
  either VPS using the platform URL saved by that host's setup. Use
  `kit config set-origin` to store the URL in the user's `kit.toml` for
  workstations and new challenge hosts. Reproduce the
  documented setup through the CLI for each provider and verify that demand
  scales within the configured limits. Kubernetes uses native workload
  manifests and Nomad uses native jobspecs on their own provider connections.
  The operator edits and reloads the host Caddyfile for public HTTPS.
  Kitsune reports the origin and upstream to use.
- [x] 06.7 — Configure and inspect a per-connection bandwidth ceiling through
  `kit`. Enforce it in both directions for forwarded TCP, HTTP, and WebSocket
  traffic. Verify concurrent connections each receive their own allowance and
  that stopping a lease still revokes access while transfers are limited.
- [ ] 06.8 — [Live-event orchestration from one command group](PLAN.md#live-event-orchestration).
  Create the draft event and its scoped agent token through the installed CLI.
  Use `kit orchestrate` and the saved connection to verify a separate
  challenge VPS, inspect releases, agents, capacity, and
  workload logs, and recover from either VPS. Rehearse a failed publication,
  a missed agent check-in, an unreachable engine, and an unhealthy gateway.
  Exercise publication retry, agent restart, per-challenge and instance start
  and stop, single-replica replacement, placement pause and resume, and pool
  limit changes. Verify per-challenge controls, statistics, and logs in the
  organizer web interface as well.
  Verify healthy workloads keep serving, queued leases retain their IDs,
  access checks remain enforced, and slots are released after cleanup.

## 10. Extensible plugin support

- [ ] Publish a versioned WIT SDK and plugin manifest with documented extension
  points for challenge verification, scoring, and integrations. Support
  operator and player panels through Kitsune's versioned extension slots and
  semantic design tokens.
- [ ] Verify signatures, API compatibility, declared capabilities, and
  tenant or event scope before enabling a plugin. Apply resource limits and
  audit lifecycle changes across installs, upgrades, and disables.
- [ ] Document how to build, test, package, and publish a third-party plugin.
  From a released Kitsune instance, install two example plugins and an
  alternate theme through the operator workflow. Exercise one upgrade and
  one failed installation, then verify that disabled plugins stop receiving
  work.
