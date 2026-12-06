# Live Task Ledger

## Immediate frontend reset

- [x] Preserve the interrupted notification vertical slice in `stash@{0}`.
- [x] Complete the owner-directed framework migration from the temporary React
      Vite shell to React 19 on Next.js App Router with SSR; retain TanStack
      Table as the only TanStack dependency.
- [x] Record the project-specific interface contract, including the hard ban on
      redundant explanatory captions and implementation-narrating copy.
- [x] Step 1: review and lock the two-tier semantic token contract in `app.css`.
- [ ] Make deep customization first-class: version the theme contract; expose
      semantic color, typography, radius, density, motion, asset, brand, and
      extension-slot overrides; verify theme packs without component forks.
- [x] Use React Aria Components as the sole interaction-primitive foundation.
- [x] Step 2: build Button, Link, TextField, TextArea, Select, ComboBox,
      Checkbox, Radio, Switch, Dialog, Popover, Menu, Tooltip, Tabs, Table, and
      Toast as thin React Aria wrappers with small variant maps.
- [x] Expand the primitive set with alert, badge, breadcrumbs, cards, code,
      disclosures, empty state, file drop zone, number field, pagination,
      progress/meter, search, sheet, skeleton, spinner, status, and tags.
- [x] Step 3: build the non-production `/_kitchen` drift detector with every
      implemented component, variant, async state, and both themes.
- [x] Capture and inspect desktop and 390px Chromium screenshots of the kitchen;
      verify no horizontal overflow and consistent responsive collapse.
- [ ] Rebuild the global shell and every player, auth, account, and organizer
      route without retaining Svelte markup.
  - [x] Add a server-authenticated platform layout and shared responsive shell.
  - [x] Add the staged local sign-in surface with accessible password reveal and
        MFA continuation.
  - [x] Add the SSR-backed challenge board with search, recovery states,
        challenge details, and idempotent answer submission.
  - [x] Add the SSR first-run setup route with organization, owner, password
        confirmation, completion, and API-unavailable states.
  - [x] Add the SSR-ranked scoreboard with division filters, hidden/frozen
        states, realtime refresh, compact metrics, and accessible score history.
  - [x] Add the SSR team membership route with create/join flows, one-time invite
        handling, roster state, captain controls, and realtime refresh.
  - [x] Add selected-event registration with division/bracket placement,
        idempotent updates, withdrawal safeguards, and realtime refresh.
  - [x] Add the SSR account security route with active-session and passkey
        inventory, enrollment, and guarded revocation.
  - [x] Add authenticator setup, one-time recovery codes, scoped API-token
        creation, one-time token reveal, and guarded token revocation.
  - [x] Add the SSR live-operations route with platform health, event lifecycle,
        and scoreboard visibility controls.
  - [x] Add organizer event inventory, selection, and creation.
  - [x] Add selected-event challenge inventory and static-flag authoring.
  - [x] Add SSR account, role, permission, and scoped-grant administration.
  - [x] Add SSR audit history with exact filters, inspection, refresh, and
        cursor pagination.
  - [x] Add SSR OAuth-client and identity-provider settings.
  - [x] Add the organizer automation graph with local validation, reordering,
        dry-run traces, and JSON review.
  - [x] Add SSR organizer team inventory with guarded member transfer and team
        merge workflows.
- [ ] Port generated OpenAPI access and preserve authenticated realtime
      invalidation without introducing an unapproved dependency.
  - [x] Bootstrap the authenticated session, event catalog, selected event, and
        challenge collection on the server without a client data framework.
  - [ ] Complete server bootstraps and mutation invalidation for remaining
        routes.
- [x] Rebuild score history from approved primitives with a bounded accessible
      fallback and no chart dependency.
- [x] Rebuild the automation DAG from approved primitives; stop before adding
      any dependency outside the locked stack.
- [ ] Keep the mascot slot visually empty; do not ship generated or placeholder
      character artwork.
- [ ] Pass token-policy lint, formatting, ESLint, strict typecheck, Vitest,
      production build, keyboard review, and screenshots.
  - [x] First auth/challenge slice passes formatting, ESLint, strict typecheck,
        Vitest, and the Next production build.
  - [x] Scoreboard passes the token scan, formatting, ESLint, strict typecheck,
        five Vitest assertions, production build, and authenticated SSR smoke.
- [x] Commit and push the completed frontend rewrite in reviewable atomic units.
- [x] Restore the preserved notification vertical slice after the frontend gates
      are green.
- [x] Complete durable notification feed delivery, read receipts, unread counts,
      organizer announcement history, and retraction with atomic audit/outbox
      events.
- [x] Expose player notification and organizer announcement REST/OpenAPI routes
      with bounded cursors, validation, RBAC, CSRF, and lifecycle integration
      coverage.
- [x] Add the SSR notification feed/bell and organizer announcement workspace.

## Milestone 01

- [x] Read `PROMPT.md` and establish autonomous goal.
- [x] Inspect the CTFd feature/schema surface without copying implementation.
- [x] Create plan, architecture, milestones, state, todo, and decisions ledgers.
- [x] Draft KCL-1.0, CLA, NOTICE, and package license policy.
- [x] Complete and cross-check CTFd feature-parity matrix.
- [x] Scaffold all Cargo crates and pnpm workspaces.
- [x] Add baseline CI and dependency-update policy.
- [x] Run format, metadata, compile, lint, and base tests green.

## Subsequent work

The canonical ordered exit criteria are in `MILESTONES.md`. Expand the current
milestone here before implementation; never mark a later milestone from prose
or scaffolding alone.

## Milestone 02

- [x] Strongly typed organization/event/identity/team/division/bracket model.
- [x] Scoped RBAC permission evaluation.
- [x] Challenge types, visibility, answer validation, prerequisite graph, hints,
      writeup/survey schema, static/dynamic/plugin score rules.
- [x] Append-only score replay, freeze filtering, deterministic tie break.
- [x] Typed domain event and infrastructure port contracts.
- [x] Jeopardy, KotH, A&D, and workshop core engines with focused tests.
- [x] Initial PostgreSQL schema for all specified subsystems applies cleanly.
- [x] Compile-time checked SQLx transaction/outbox/audit/idempotency store.
- [x] Feature repositories and mode-state optimistic concurrency.
- [x] Bounded in-process cache and filtered EventBus.
- [x] Automation DAG validation, branching, dry-run, execution trace, and action
      registry seam.
- [x] HMAC-signed retrying webhooks and shared DNS/IP/redirect SSRF defense.
- [x] NATS/Redis scaled adapters.
  - [x] Reconnecting TLS-capable Redis cache with bounded commands, atomic
        first-write TTL counters, namespace isolation, server composition, and a
        real concurrent Testcontainers regression.
  - [x] JetStream-backed durable cross-node event fanout and server composition.
- [x] Milestone-wide format, strict Clippy, unit, and integration gate.

## Milestone 03

- [x] Zero-input first-run organization/super-admin transaction.
- [x] Argon2id local authentication with timing-shaped unknown-user checks.
- [x] Encrypted opaque cookies, server-side session digests, expiry, revocation,
      and constant-time CSRF validation.
- [x] Login/setup rate budgets on the shared Cache contract.
- [x] Scoped permission query and full first-admin role grant.
- [x] Axum health/readiness, security headers, tracing, OpenAPI 3.1/Swagger.
- [x] Authenticated WebSocket with SSE fallback over EventBus.
- [x] Document realtime endpoints in OpenAPI. Require the configured browser
      origin for WebSocket handshakes and fall back to authenticated SSE when
      the browser cannot open a WebSocket. Verify both stream formats and
      tenant isolation through a listening API backed by PostgreSQL.
- [x] API+PostgreSQL setup/session/CSRF/logout integration test.
- [x] Local registration/recovery/email verification/session management UI/API
      persistence and security boundaries.
- [x] Local registration and account-owned active-session UI/API.
- [x] Email-verification and recovery one-time token persistence/API.
- [x] Deliver verification and recovery messages through configured SMTP with
      TLS-first transport, bounded retries, escaped multipart templates, secret
      redaction, canonical action URLs, and enumeration-safe API behavior.
- [x] TOTP setup, encrypted secret storage, replay protection, recovery codes,
      MFA login challenge, and account security UI.
- [x] Passkeys/WebAuthn: exact-origin relying party, required user verification,
      encrypted one-time server ceremony state, browser binding, credential counter
      updates, safe self-service revocation, generated API/UI, and desktop/mobile
      WebAuthn emulator coverage.
- [x] SAML federation with signed assertions, metadata ingestion, safe ACS
      routing, tenant/provider policy, provisioning/linking, audit/outbox, and
      organizer/login UI.
- [x] OIDC provider/flow/identity PostgreSQL boundary with encrypted secrets,
      PKCE/nonce material, digest-only state/browser binding, tenant constraints,
      auto-provisioning policy, explicit email-link policy, and durable audit/outbox.
- [x] OIDC discovery, authorization-code exchange, ID-token validation, public
      start/callback routes, organizer management API/UI, and browser coverage.
- [x] PASETO v4.local API tokens with digest-only persistence, mandatory expiry,
      live-RBAC/event scoping, revocation, audit/outbox, OpenAPI, UI, and browser
      coverage.
- [x] OAuth2 confidential-client management and client-credentials exchange with
      digest-only secrets, short-lived PASETO access, live RBAC/event scoping,
      immediate revocation, durable auth audit/outbox, OpenAPI, UI, and browser
      coverage.
- [x] Deny-by-default RBAC extractor on every protected endpoint, including
      tenant/permission-projected WS/SSE and canonical event-scoped grants.
- [x] Deny-by-default actor extraction plus permission/CSRF enforcement on the
      event and challenge resource endpoints.
- [x] Tenant-scoped event and challenge create/list APIs with player-safe
      projections, visibility evaluation, hashed exact answers, audit, and outbox.
- [x] Domain-validated event lifecycle transition API and organizer live/pause/
      resume/end controls with audit, outbox, realtime, and browser coverage.
- [x] Team create/join/list and captain-transfer REST/UI slice with one-time
      digest-only invite codes, upgrade-safe role grants, tenant isolation, audit,
      outbox, PostgreSQL constraints, and desktop/mobile browser coverage.
- [x] Team invite rotation, leave/removal, merge/transfer administration,
      event registration, and event-specific size-limit enforcement.
  - [x] Captain-only digest invite rotation with one-time reveal.
  - [x] Captain transfer-before-leave, member removal, and self-service leave.
  - [x] Explicit event registration/status/withdrawal with division/bracket
        ownership and race-safe event size-limit enforcement.
  - [x] Administrator merge and cross-team transfer with historical competitor
        reassignment.
- [x] Division and bracket list/create/update/delete REST/OpenAPI resources with
      event-scoped authorization, assignment-safe removal, audit/outbox events,
      generated TypeScript contracts, and PostgreSQL API coverage.
- [x] Exact/regex/choice/manual submission validation, digest-only receipts,
      client idempotency, immutable score ledger, solves, first blood, authored and
      runtime attempt limits, and individual/team competitor resolution.
- [x] Ranked REST/web scoreboard with division filter, realtime refresh,
      audited freeze/unfreeze and hide/reveal controls, and frozen-ledger visibility
      regression coverage.
- [x] Multi-hint organizer authoring, sealed player projections, idempotent
      user/team unlocks, one-time score deductions, freeze-aware ledger entries,
      audit/outbox/realtime events, and browser coverage.
- [x] Competitor-owned writeup persistence/review state machine and validated,
      aggregate-only post-solve survey API.
- [x] Player writeup/survey forms and organizer review/analytics surface with
      browser coverage.
- [x] Append-only historical score REST/OpenAPI projection, responsive graph,
      hidden/freeze/division parity, and bounded browser realtime coalescing.
- [x] Dynamic-instance and plugin answer verifiers, server-side cross-node score
      batching/cache, and competitor profile links.
  - [x] Dynamic-instance answers bind to the exact user/team lease, verify only
        digest material in constant time, reject expired/unready leases, and
        preserve transactional solve/score semantics.
  - [x] Audited instance lease issuance and monotonic flag rotation repository.
  - [x] Capability-bound plugin answer verifier with signed manifest, bounded
        zero-import Wasmtime execution, gameplay preflight, locked attestation
        recheck, idempotent replay, and admin authoring.
  - [x] Revision-scoped ranked/history snapshots with bounded cross-node score
        invalidation, immediate control consistency, and fail-open cache access.
  - [x] Competitor profile REST/OpenAPI projections and ranking/roster links.
- [x] Encrypted manual-verification persistence, RBAC review API, duplicate
      pending protection, and transactional accept/discard scoring.
- [x] Wire the organizer manual-verification queue and player pending outcome
      through desktop/mobile browser coverage.
- [x] Immutable audit-history REST/OpenAPI resource with organization RBAC,
      exact bounded filters, descending keyset pagination, database mutation
      rejection, generated client, and an axe-covered organizer viewer.
- [x] Tenant user, custom-role, permission-catalog, and scoped-grant REST/OpenAPI
      resources with built-in/last-admin protection, credential revocation,
      race-safe uniqueness, audit/outbox events, and PostgreSQL API coverage.
- [x] Wire the organizer user, role, and grant administration surface through
      the generated client and desktop/mobile axe journey.
- [ ] Complete versioned REST resources and OpenAPI contracts.

## Frontend vertical slice

- [x] Svelte 5 strict shell and Kitsune CSS-token system.
- [x] OpenAPI-generated TypeScript schema and typed fetch seam.
- [x] Session and reconnecting authenticated realtime stores.
- [x] Responsive player navigation, login, first-run setup, board, scoreboard,
      and team states.
- [x] Organizer live-ops, challenge-authoring, automation-canvas, and settings
      surfaces with working local interactions.
- [x] Bits UI headless switch primitive and docs-quality component catalog.
- [x] Dark/light preference, i18n tone catalog, neutral mascot slot, free
      de-brand support nudge, and white-label entitlement state.
- [x] Strict Svelte check, ESLint/Prettier, component tests, and production build.
- [ ] Wire player and organizer resources to the complete domain REST API.
- [x] Wire event setup, selection, challenge authoring, and player challenge
      board to the generated REST client and realtime invalidation.
- [x] Wire the player team page to create/join/list/captain APIs.
- [x] Wire inline flag submission, solved state, first-blood feedback, live
      ranked standings, and organizer scoreboard controls through the generated API
      and exercise them on desktop/mobile with axe.
- [ ] Complete all mode-specific, auth-provider, plugin, integration, and
      administrative surfaces.

## Milestone 05 observability and integration detail

- [ ] Expose bounded Prometheus metrics without tenant-cardinality leaks.
  - [x] Ship opt-in API request, realtime stream, and submission metrics.
  - [x] Expose aggregate managed runtime demand, reservations, and cleanup
        through the private Prometheus listener using bounded provider labels.
  - [ ] Instrument game ticks, automation, and orchestration as their runtime
        workers become available.
- [ ] Export traces and logs through configurable OpenTelemetry endpoints while
      preserving a zero-configuration local default.
- [ ] Ship Grafana provisioning definitions for Prometheus and an OTLP-capable
      observability backend, maintained dashboards, and documented direct data-source
      connection steps.
- [ ] Surface event, submission, instance, automation, and system health in the
      organizer live-ops interface with actionable degraded-state explanations.

## Milestone 06 orchestration detail

- [x] Validate committed `event.yml` and `challenge.yml` using a full Git
      commit or a pinned local branch tip. Report added, changed, and removed
      challenges. Check delivery fields, declared input files, and enabled
      provider pools through `kit challenge validate`.
- [x] Configure each event's Git source and branch and import new challenge
      records from the commit reviewed in the organizer preview.
- [x] Publish an existing managed draft when its reviewed commit has a
      matching verified release, from the organizer preview or installed CLI.
- [x] Authenticate GitHub push deliveries and persist tenant-scoped validation
      jobs with commit deduplication, worker recovery, and OpenAPI history.
- [x] Show Git validation results in challenge administration.
- [x] Document a GitHub pull request check with the installed CLI. Compare
      the proposed merge and target commits and report release changes.
- [x] Provide a disposable Docker Compose preview from the CLI. Verify an
      exact pinned commit through its declared route and remove all preview
      resources after success or readiness failure.
- [x] Publish and inspect an immutable prebuilt Compose artifact through
      `kit orchestrate release`. Keep the active release after a failed preview, reject
      stale publication, and verify a Git revert as a new release.
- [x] Queue publication for the validated Compose release branch tip after a
      signed push. Resume abandoned jobs and remove orphaned preview resources
      when the host publisher restarts.
- [x] Inspect and retry an eligible publication job with `kit orchestrate`
      from either VPS. Verify that duplicate requests queue one retry and
      preserve the old job and active leases.
- [x] Publish a reviewed branch tip from `kit orchestrate release publish`
      while the resident agent serves existing leases. Serialize previews and
      keep interrupted preview cleanup separate from runtime provisioning.
- [x] Put Git source setup, catalogue import, and release commands under
      `kit orchestrate`. Manage the source on the platform or publish on
      the challenge host over SSH from the other VPS.
- [x] Create a draft event and change its lifecycle under `kit orchestrate`.
      Issue the agent token through `kit admin token` before linking the source.
- [x] Build challenge images from committed Dockerfiles and contexts with an
      isolated builder, upload them, and report pullable OCI digests.
- [x] Pass built image digests through Compose preview into the immutable
      release on signed pushes. Keep the current release when a build fails.
- [ ] Build, preview, and release managed challenges from pinned Git revisions
      with per-challenge provider selection in `challenge.yml` and native
      Compose YAML, Kubernetes YAML, or `nomad.hcl`, as specified in the
      [implementation contract](../design/INTERFACE_CONTRACT.md#declarative-challenge-delivery-milestones).
- [ ] Provision isolated per-team or per-player Jeopardy instances on demand and
      per-team A&D vulnboxes before their required rounds.
  - [x] Reserve and run a private Docker Compose workload from its assigned
        release. Verify participant ownership, instance flag submission, bounded
        pool admission, and provider cleanup through the API and CLI.
  - [x] Connect through an owner-authorized TCP relay. Verify the host reverse proxy
        can forward the relay, the workload port stays private, and the relay
        closes active connections when access is revoked.
  - [x] Start and stop an on-demand lease from the player challenge page. Show
        queued and ready state, expiry, and the `kit` connection command. Let
        players see shared readiness and connect without granting stop access.
  - [x] Open eligible managed HTTP workloads from the player challenge page on
        an isolated HTTPS hostname. Check lease and session ownership, keep the
        flag draft in the original tab, and close active traffic on revocation.
  - [x] Configure and inspect a per-connection bandwidth ceiling with `kit`.
        Verify upstream and downstream limits for TCP, HTTP, and WebSocket
        connections, independent concurrent allowances, and lease revocation.
- [ ] Implement idempotent provisioning, health-aware readiness, configurable
      warm capacity, event/team concurrency quotas, resource caps, and admission
      backpressure across Kubernetes, Docker/Podman, and Nomad pools.
  - [x] Recheck running Compose gateways from the assigned challenge agent.
        Verify that relay access pauses on degraded health and returns on the
        same instance after recovery while preserving its capacity reservation.
  - [x] Keep queued leases pending while the agent cannot reach its engine.
        Rehearse offline agents, engine outages, and unhealthy gateways from
        both CLI directories and verify recovery on the existing leases.
  - [x] Report cleanup failures in the operator inventory and retry on the
        assigned agent after a short delay. Keep the slot through cleanup.
  - [x] Run the Caddy, Next.js, PostgreSQL, and Redis workload through managed
        Docker Compose. Verify per-lease gateway access, isolated stores,
        persistence through service restarts, and cleanup after stop.
- [ ] Expose demand and capacity signals for Kubernetes HPA/KEDA and Nomad
      Autoscaler. Keep ownership, admission, and lifecycle decisions in Kitsune.
  - [x] Publish bounded per-pool recommendations through the private
        Prometheus listener. Verify queue demand, occupied slots, cleanup,
        and signal withdrawal after a cap reduction with live Prometheus.
  - [ ] Verify the signal against native Kubernetes and Nomad controllers.
- [ ] Reap expired or abandoned instances, rotate flags without cross-team
      exposure, and report lifecycle/capacity state in realtime to players and
      organizers.
- [x] Link, refresh, and check an event's local Git source and release branch
      through the CLI. Verify that the deployed API imports the linked source.
- [x] Link a remote Git release branch from `kit`, refresh the mirror when the
      branch advances, and run the remote source check with the packaged binary.
- [x] Configure a resident Compose publisher on a separate challenge host.
      Manage its service with `kit orchestrate up` and `down` on the challenge
      host or through SSH from the platform host.
- [x] Initialize a fresh challenge host over SSH with `kit orchestrate init`.
      Use the saved platform URL and verify the generated publisher and mirror.
- [x] Diagnose and restart an installed challenge agent through
      `kit orchestrate doctor`, `logs`, and `restart`. Reconnect to a ready
      lease on its original workload after the restart.
- [x] Reuse the platform URL saved during setup on either VPS. Save a user
      default in `kit.toml` with `kit config set-origin` for workstations and
      new agents. Orchestration uses the saved URL for setup and runtime commands.
- [x] Configure signed push delivery and protected answers through the CLI.
- [x] Configure separate Compose preview and runtime secret values with
      `kit orchestrate secret`. Mount them only in declared services, keep
      values out of published releases and log snapshots, and remove project
      copies during cleanup.
- [ ] Implement the `kit orchestrate` command group to configure and verify
      Kubernetes, Docker/Podman, and Nomad connections, runtime pools,
      player-facing routing, and runtime secret references without editing
      Kitsune configuration files by hand.
- [ ] Run Kubernetes workloads through a native Kubernetes connection and
      Nomad jobs through a native Nomad connection. Exercise both with the
      Compose tooling absent from the operator host.
- [ ] Use `kit orchestrate` to configure instance quotas, warm capacity, and
      autoscaling limits, and to inspect runtime health, demand, and capacity.
  - [x] Set, read, and reset audited event pool ceilings from either VPS. Enforce
        the tighter limit at admission and claim while preserving cleanup.
  - [x] Maintain a configurable pool of one-use Compose standbys under the live
        slot cap. Reclaim idle standbys for queued demand and expose occupancy
        through the CLI, organizer web interface, and private metrics endpoint.
  - [x] Assign standbys only on hosts with a fresh, successful engine check.
        Keep reservations and queue new requests during an outage.
  - [x] Set, inspect, and disable audited pool autoscaling recommendations
        through `kit orchestrate pool autoscale` from either VPS.
  - [x] Inspect resident challenge agents from either VPS. Distinguish an
        unreachable container engine from an agent that stopped checking in
        and show both in the organizer instance inventory.
  - [x] Pause and resume new workload placement by host from the CLI and Live
        Ops. Keep assigned workloads and report the remaining occupied slots.
- [ ] Expose authorized, audited per-challenge start and stop, replica controls,
      runtime statistics, and logs in both `kit orchestrate` and the organizer web
      interface. Use the same API policy and capacity limits for both surfaces.
  - [x] List and stop individual managed instances using the challenge admin
        view or `kit orchestrate challenge` on either VPS.
  - [x] Show per-challenge lifecycle counts and event-wide pool occupancy in
        the challenge admin view and `kit orchestrate challenge stats`.
  - [x] Show failed and recovered gateway readiness through those same counts
        and the instance inventory. Audit both transitions.
  - [x] Collect a bounded recent snapshot from an assigned Compose instance
        using the web log viewer or `kit orchestrate challenge logs` on either VPS.
  - [x] Start and stop one shared Compose stack from the organizer web view
        or `kit orchestrate challenge`. Reuse the pool admission and relay.
  - [x] Prewarm scheduled stacks, keep the current gateway through a failed
        replacement, and switch routes only after the latest release passes
        readiness and opens. Persist organizer pauses across agent polls.
  - [x] Set a shared Compose challenge's replica target from both operator
        surfaces. Account for each replica in its pool, serve only ready
        replicas, and preserve the current release during staged cutover.
  - [x] Stop an individual shared replica from both operator surfaces and
        preserve its siblings and the release's desired replica count.
  - [x] Prefer ready shared replicas with fresh, successful engine reports
        for new connections. Count those replicas toward a release cutover
        and keep existing tickets pinned to their selected instance.
- [x] Document the public origin and upstream that operators put into their
      host-managed Caddyfile. Keep host Caddyfile edits and reloads with the
      operator.
- [ ] Document and exercise `kit orchestrate` for each provider, starting
      from a freshly installed `kit` binary and ending with a ready instance
      and bounded scaling under demand. List external provider prerequisites,
      credentials, and recovery commands.

## Milestone 10 plugin extensibility

- [ ] Publish SDK and manifest compatibility rules, extension point contracts,
      and a third-party tutorial with runnable examples.
- [ ] Complete signed package discovery, install, enable, upgrade, disable,
      and registry workflows in the installed CLI and organizer web interface.
- [ ] Verify capability denial, tenant isolation, resource limits, version
      incompatibility, and lifecycle audit events through the released host.
- [ ] Ship two plugins and an alternate theme. Verify the documented extension
      slots and semantic tokens with the installed examples.

## Milestone 11 profile configuration

- [x] Guide terminal setup in `kit init` and start Redis and NATS JetStream
      automatically for the Compose scale profile. Preserve scripted choices.
- [ ] Switch a running Compose installation between Lean and Scale with
      `kit profile` and `kit up`. Retain durable data in both directions.
- [x] Apply configuration overrides per feature after resolving the selected
      profile defaults. Verify that environment overrides take precedence over
      `kit.toml` without re-defaulting omitted features to lean.

## Milestone 13 competition deployment

- [ ] Provide an installable `kit` release and a CLI-only path to initialize,
      start, and verify a fresh Kitsune instance using release artifacts. Make
      the default Compose path work without a source checkout or manual edits.
- [ ] Operate non-development deployments through the installed `kit` CLI.
      Cover platform configuration and integrations, upgrades and rollback,
      backup and restore, diagnostics, and shutdown. Keep direct Compose
      recipes and source builds in developer documentation. Document the
      external prerequisites and leave host Caddyfile changes to the operator.
  - [x] Inspect service state and logs, stop a stack while retaining data,
        and bring it back with the CLI.
  - [x] Back up a running Compose instance and restore it into a separate
        project through the CLI. Verify installation keys, Git mirrors,
        challenge answer settings, and failed-restore cleanup.
- [ ] Provide native Kubernetes and Nomad setup and deployment paths. Verify
      instance readiness and administrator bootstrap independently for each
      target.
- [ ] Build the API and web OCI images in CI. On a published release, publish
      both images and attach a checksummed `kit` binary with the matching
      immutable image references. Install that artifact and verify `kit init`
      and `kit up` from outside the source checkout.
  - [x] Define the CI and release workflows and deployment instructions.
  - [x] Make `kit init` pull both pinned GHCR images by default and offer
        `--skip-pull` for images already on the host. Verify that a failed
        pull leaves the instance directory untouched.
  - [ ] Verify the published GitHub release, GHCR image pulls, and its binary.
- [x] Implement `kit init <directory>` with supplied OCI images to create a
      self-contained instance directory with usable `kit.toml` and deployment
      files. Generate local secrets with restricted permissions. Preserve existing
      files on rerun and allow the operator to point `kit up` at the directory
      from another working directory.
- [x] Expose first-administrator creation and readiness diagnostics in `kit`.
- [x] Create, inspect, and revoke scoped operator and agent tokens through
      `kit admin token`. Use the platform's local-account login and MFA.
      Verify from a fresh instance with supplied OCI images through organizer
      sign-in.
- [x] Build the Compose API and web images and exercise the single-host
      competition workflow from first-run setup through final standings.
- [x] Document stack setup, staff and player workflows, optional services,
      challenge hosting, event operations, and backup and recovery.
- [x] Expose `kit migrate` for scripted schema upgrades and report the embedded
      schema version in `kit version`. Verify migration and replay through the
      CLI against a fresh PostgreSQL database.

## Milestone 15 documentation

- [x] Ship the searchable Kitsune Book with the web image at `/docs`.
      Show the header entry to platform administrators and serve the book
      at its direct URL.
- [x] Build the searchable endpoint and schema reference from generated
      OpenAPI. Link to the live API explorer and verify representative examples
      against a fresh instance.
- [ ] Verify and document the remaining platform workflows as they ship,
      including all competition modes, managed challenges, migration, plugins,
      automation, and native deployments.

## Repository quality

- [x] Root formatter command covers Rust and pnpm workspaces.
- [x] Rustfmt, Prettier, EditorConfig, and CI format enforcement agree.
- [x] Dense one-line Svelte markup expanded into readable component blocks.
