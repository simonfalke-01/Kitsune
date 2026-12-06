# Current State

Updated: 2026-12-06 (Asia/Singapore)

## Cursor

- Current milestone: declarative challenge deployment. The committed source
  validator, operator-configured Git import, and signed GitHub push queue are
  implemented. The queue validates exact commits and exposes tenant-scoped
  history through OpenAPI and challenge administration. The host publisher
  builds, previews, and records digest-pinned Compose releases. The Docker
  agent can run private on-demand instances and relay their TCP gateways to
  owning competitors through `kit`. Organizers can list and stop instances in
  the challenge admin view or from either VPS using its saved platform URL.
  Both show challenge lifecycle counts and event-wide release pool occupancy
  and can request recent logs from the assigned Compose agent. Both can start
  and stop a shared Compose stack from its pinned release. Managed HTTP
  workloads can open in the browser through the isolated challenge relay.
  Native provider connections remain open. Shared releases stage ahead of
  opening and replace the serving release after readiness.
- The current Rust workspace passes format and strict all-feature Clippy.
  The PostgreSQL, Redis, and NATS integration suite verifies the core and
  persistence milestone. KotH unit coverage now exercises claim, defense,
  transfer, tick scoring, and the proof-free public projection.
- `kit challenge validate` resolves a local branch tip once or accepts a full
  Git object ID. Real-Git tests cover all four delivery modes and providers,
  working-tree isolation, invalid sources, and change detection. A CLI smoke
  run compared two commits and reported the changed challenge.
- Layered feature switches now override only the selected features. A server
  config test covers precedence from full-profile defaults through TOML and
  environment values.
- The authenticated browser platform now defaults to the login gate. Public
  demo is an explicit runtime opt-in. The browser falls back to SSE when a
  WebSocket handshake cannot complete. The listening API test exercises origin
  checks, tenant filtering, and both SSE formats.
- The Compose API image contains the compiled binary and WIT input is present
  during compilation. The web image builds with pinned pnpm and runs Next.js as
  a non-root user. Both images build from a clean context. A fresh deployment
  passed the guest redirect, setup, Jeopardy registration, flag submission,
  scoreboard freeze and reveal, and event close checks. The event runbook
  covers configuration, rehearsal, live operations, backup, and restoration.
- A fresh Compose project restored the rehearsal database and API secrets,
  then served the organizer login and final standings. The TLS and scale
  profiles passed local HTTPS readiness, Redis connectivity, and NATS-backed
  startup.
- Completed: the toolchain runs on Node 26; the web storage test bridge keeps
  jsdom storage semantics, engines and CI pin Node 26, and the full web gate is
  green locally.
- Completed: the notification bell is wired into the platform header with the
  sheet feed, unread badge, mark-read flows, and realtime refresh; the
  organizer announcement workspace completes the notification surface.
- Completed: mode-state persistence now initializes first-party engine
  documents on event creation and applies transitions under a compare-and-swap
  version check with atomic score ledger, audit, and outbox writes; the full
  offline-checked workspace suite passes against a live PostgreSQL.
- Completed: the milestone-02 workspace gate passes end to end — checked
  formatting, strict all-target Clippy, and the full integration suite against
  live PostgreSQL and Testcontainers.
- Completed: the organizer submission audit surface reaches frontend-complete
  with its SSR bootstrap, result and competitor filters, search, expandable
  details, cursor pagination, and typed component tests.
- Completed: the two-tier semantic token contract, locked React build stack,
  required React Aria primitive wrappers, and expanded CTF/admin control layer
  all pass strict TypeScript and a production build.
- Completed: the verified React Aria system now runs on Next.js App Router with
  server-rendered route output, Next-native metadata and rewrites, React Aria
  router integration, a development-only `/_kitchen` route excluded from
  production navigation, and no client router or non-table TanStack dependency.
- In progress: continue the caption, icon, density, and interaction audit across
  the complete player, account, and organizer route set.
- Completed: the first application slice now has a server-authenticated platform
  layout, request-cookie event selection, SSR event/challenge bootstrap, staged
  local/MFA sign-in, compact challenge search, and idempotent answer submission.
- Completed: first-run setup now has an SSR setup-state boundary, organization
  and owner creation, password confirmation, setup-complete handoff, and a calm
  API-unavailable recovery state.
- Completed: the scoreboard route now server-renders the selected event's ranked
  standings, divisions, hidden/frozen state, compact metrics, and bounded score
  history, then refreshes from typed score events without a chart dependency.
- Completed: the team route now server-renders the authenticated roster and
  supports create/join, one-time invite replacement, captain transfer, member
  removal, member departure, selected-event registration, division/bracket
  placement, guarded withdrawal, and typed realtime refresh.
- Completed: the account route now server-renders identity status, active
  sessions, passkeys, API tokens, and authenticator setup with one-time secret
  handling and guarded revocation.
- Completed: live operations now server-renders platform health and selected
  event context with lifecycle and scoreboard visibility controls.
- Completed: organizer event management now lists and selects events and creates
  undated events with participation, capacity, lifecycle, and mode controls.
- Completed: organizer challenge authoring now lists the selected event's
  catalog and creates static-flag challenges with scoring, lifecycle, attempt,
  tag, and writeup controls.
- Completed: access management now server-renders accounts, roles, permissions,
  and scoped grants with account lifecycle, role creation, assignment, and
  guarded revocation workflows.
- Completed: audit history now server-renders recent immutable entries with
  exact action, actor, event, and resource filters, metadata inspection, refresh,
  and cursor pagination.
- Completed: platform settings now server-renders OAuth clients and OIDC/SAML
  providers with scoped client creation, one-time secret reveal, revocation, and
  provider availability controls.
- Completed: the organizer automation route now provides a dependency-free typed
  graph draft, sequential edge editor, validation, deterministic dry-run trace,
  and JSON review while clearly holding persistence behind the missing API.
- Completed: organizer team administration now server-renders every roster with
  guarded member transfer, captain replacement, and destructive team merge
  workflows.
- Completed: the restored notification backend now provides a tenant-scoped,
  keyset-paginated player feed, delivery/read receipts, unread counts, durable
  organizer announcements, retraction, atomic audit/outbox events, realtime
  policy, and RBAC/CSRF-guarded REST/OpenAPI routes.
- Verified: `/login` and `/_kitchen` return 200 in development, `/` safely sends
  unauthenticated or API-unavailable requests to sign-in, and the Next route
  manifest marks `/challenges` as request-time server rendered.
- Design authority: repository-root `AGENTS.md` and
  `docs/design/INTERFACE_CONTRACT.md` record the locked stack, copy discipline,
  mechanical constraints, quality gate, references, and project task model.
- Customization boundary: theme packs, white-label configuration, first-party
  screens, and plugin panels must share one versioned semantic token and
  extension-slot contract. No component fork may be required to rebrand.
- Restored work: the interrupted notification vertical slice from `stash@{0}`
  has been reconciled with the current backend and completed through its API
  boundary. The stash remains available until the milestone commit is safe.
- Visual review: desktop and 390px full-page Chromium captures confirm aligned
  control heights, responsive single-column collapse, deliberate semantic
  color, flat card hierarchy, and explicit loading/empty/error treatments.
- Interaction review: toast insertion is browser-verified at zero and
  intermediate frames with a 260 ms translate/opacity transition; rapid queue
  updates retain three visible toasts without runtime errors.
- Next for challenge deployment: measure runtime resource use under load.
  Native provider connections, native
  autoscaler verification, and the cross-route accessibility audit remain open.

## Verified

- Chromium opened a Docker-managed HTTP challenge through a separate HTTPS
  hostname on host-managed Caddy. The new tab preserved the flag draft in
  Kitsune and supported relative assets, redirects, POST requests, application
  cookies, and WebSocket upgrades. Lease stop revoked requests and the open
  socket. PostgreSQL tests verify that authorization binds to the assigned
  agent and a live platform session. The launch link was reviewed in both
  themes at 360 px and desktop.

- Organizers can publish a managed draft after its matching Git release
  passes preview, from **Import from Git** or `kit orchestrate import`. The
  browser and separate-host CLI rehearsals kept the original catalogue ID.
  Concurrent requests changed the state and recorded the audit event once.
  The browser dialog passed keyboard dismissal and focus restoration in both
  themes at 360 px and desktop widths.

- A verified shared Compose release became player-visible through Git import.
  The real agent started it automatically, accepted a player relay connection,
  and scaled to two serving replicas. The CLI read logs from the challenge
  directory, stopped and paused the stack, and resumed both replicas from the
  platform directory. PostgreSQL tests cover matching private releases and
  drafts with absent, stale, or mismatched releases.

- Published a pinned Docker Compose release with Caddy, Next.js, PostgreSQL,
  and Redis through the challenge agent's CLI. Two participants used the relay
  to reach separate gateways with independent networks, databases, and caches.
  Repeated starts reused the same lease and a participant without a lease
  could not open one through the relay. Restarting the app and stores kept
  each lease's data. Stopping removed each project's containers, network, and
  volumes, and a replacement lease initialized empty stores. An idle Docker
  sample measured about 129–131 MiB of memory across the four services per
  stack on the rehearsal machine.

- Authenticated challenge solve counts, paginated standings, and competitor
  placement come from the solve ledger. PostgreSQL tests cover ordering,
  reversals, draft visibility, and scoreboard freeze and hide. The production
  web build refreshed counts and standings live in Chromium. Keyboard
  pagination and 360 px and desktop layouts passed in both themes.

- The browser started and stopped a private Docker workload and showed its
  queue and readiness while preserving the flag draft. A separate participant
  received no private lease. A stale stop request could not change the active
  lease. The CLI relay reached the ready gateway and the browser showed shared
  readiness with no start or stop action. The connection panel was inspected
  at 360 px and desktop in light and dark, with keyboard stop confirmation.

- The Docker challenge agent reported engine availability to the platform.
  `kit orchestrate agents` returned the same observation from the platform and
  challenge directories. An unavailable engine and a stopped agent produced
  distinct states. The restarted agent reused its ID and workload assignment.
  The organizer instance inventory shows stale host status next to the last
  known workload state.

- The assigned Compose agent detected a failing HTTP route and a stopped
  Docker gateway. In both cases the platform withheld relay access, retained
  the reservation, and restored access on the same lease after recovery.
  CLI statistics and the organizer instance view showed the unhealthy
  workload. Keyboard refresh and light and dark layouts were checked at
  360 px and desktop. The PostgreSQL API test covers scoping, duplicate
  reports, and stale results after stop.

- The checksummed `kit` binary configured a platform and a separate
  challenge-host directory using the saved platform URL. From both directories,
  the CLI configured and read the event pool recommendation. A real Prometheus
  scrape tracked unexpired demand, withdrew the recommendation below occupied
  capacity, and returned to zero after cleanup. The Compose listener bound to
  loopback and could move ports or be disabled through `kit`.

- A Docker rehearsal connected to the scheduled shared gateway through the
  CLI after opening. The old gateway continued serving while the replacement
  was ready but staged. The relay switched to the replacement after opening,
  the agent removed the outgoing project, and stopping kept startup paused.
  PostgreSQL tests also cover a failed replacement retaining the old route.

- A pinned Git release started a shared Compose stack through the installed
  CLI and the organizer web view. Two registered players received distinct
  tickets to the same gateway. The relay denied access before registration
  and after stopping. PostgreSQL coverage verifies idempotent starts,
  event-close cleanup, and that shared stacks carry no instance flag.

- The private Prometheus listener exposes queued, reserved, and stopping
  workloads with fixed provider labels. When PostgreSQL is unreachable,
  the listener still serves API metrics and reports the runtime snapshot
  as unavailable.

- The Docker agent returned stdout and stderr through the checksummed CLI
  from both setup directories and through the organizer log viewer. Tests
  cover request scope, assignment, flag redaction, audit metadata, and
  removal after delivery or timeout. The web viewer passed keyboard open, refresh,
  retry, and dismissal at 360 px and desktop width.

- PostgreSQL tests verify challenge stats across releases, event-wide pool
  counts, admission at the queue limit, and reservations held through expiry
  and cleanup. The CLI reads the same stats from both setup directories.
- A live Docker rehearsal verified `kit orchestrate pool` from both setup
  directories. A zero cap blocks admission and claims while preserving a
  ready gateway and allowing cleanup. Resetting the cap resumes startup.
  PostgreSQL and API tests cover release ceilings, audit, event scope, and CSRF.
- The organizer web interface and `kit orchestrate challenge replicas` set
  the size of a shared Compose release. A Docker rehearsal reached both
  replicas through separate relay connections, reduced the target from
  the web with the keyboard, and preserved the old route while a live pool
  cap prevented full replacement. Lowering the target and stopping the
  challenge removed the corresponding Docker projects.
- A local Docker rehearsal stopped one of two serving replicas from the
  archived CLI, then stopped another from the organizer web interface. In both
  cases the stopped replica's ticket was revoked, the sibling's ticket and
  container stayed usable, and the agent restored the target after cleanup.
  The confirmation was checked with keyboard open, Escape, focus restoration,
  and submit, with light and dark screenshots at 360px and 1440px.
- A local Docker rehearsal paused a registered host from the archived CLI.
  Its existing container served the original lease while a new request
  remained queued. A keyboard-driven resume in Live Ops started that same
  queued lease. Pausing again let the host clean up both assignments and report
  zero occupied slots. PostgreSQL tests cover in-flight work, idle standby
  retirement, scoped authorization, and idempotent audit. Chromium checked
  the placement controls at 360px and 1440px in light and dark.
- A Docker rehearsal with a checksummed `kit` archive configured an unassigned
  standby from the CLI. The relay and scoring API accepted the assigned owner
  and rejected another participant. With a zero backlog limit, another
  challenge's request reclaimed the idle slot before starting. The organizer
  disclosure and private Prometheus endpoint showed the standby counts.

- A checksummed CLI archive used the saved platform URL from both generated
  directories. A local split-host rehearsal with PostgreSQL, Docker, Caddy,
  and the web app verified organizer inventory and stop, token scope, browser
  CSRF, access revocation, and cleanup. The challenge admin view passed
  keyboard confirmation and dismissal and was inspected in both themes
  at 360 px and desktop width.

- An end-to-end Docker and Caddy rehearsal reached the pinned HTTP gateway
  through `kit orchestrate instance connect` from a checksummed CLI archive
  extracted outside the checkout. The platform rejected a forged
  ticket, a relay request from a participant token, and an unrelated player.
  Pausing the event closed an existing stream and resuming restored access.
  A framing test covers TCP half-close in both directions.
- A local relay load rehearsal used managed Caddy, Next.js, PostgreSQL, and
  Redis stacks. Six of ten simultaneous lease requests were admitted, with
  four stacks running and two queued. At 24 requests per second, all 600
  requests succeeded and the Docker Engine socket lookup reduced relay p95
  from 147.1 to 67.6 ms. At 80 requests per second all 2,400 requests
  succeeded, with p95 at 66.2 ms and p99 at 70.2 ms. A Docker sample measured
  about 146–159 MiB per stack. The autoscaling recommendation held at four
  during the run and returned to zero after both queued leases progressed and
  all stacks were removed. The platform's 10,000-concurrent-user gate is open.
- A live Docker rehearsal configured the relay with `kit orchestrate init`,
  changed the setting through the SSH command path, and cleared it while
  the agent was running. At 64 KiB/s in each direction, concurrent TCP
  transfers of 64 KiB each took about 1.03 s. Browser HTTP transfers took
  about 1.01 s down and 1.02 s up. A 48 KiB WebSocket echo took 1.50 s round
  trip. Clearing the cap sped up new HTTP requests while the open WebSocket
  stayed paced. A 1 MiB HTTP upload finished in 32.04 s at 32 KiB/s.
  Stopping the lease closed the WebSocket and cut a 1 MiB HTTP response off
  after 128 KiB.
- A checksummed CLI archive configured separate Compose preview and runtime
  secrets. A non-root service read the assigned file. A running lease kept
  its original value after a change and the next lease received the update.
  The agent redacted the exact value in captured logs. A missing runtime
  secret failed startup, released capacity, and removed the project files.
  A signed push with a missing preview value recorded `preview_failed` and
  kept the previous release. Restoring the preview value let the next signed
  push publish a release containing only the secret references.
- A Docker recovery rehearsal retried the same failed Git revision with
  `kit orchestrate publication retry` from both initialized directories.
  Restoring the preview value let the agent publish the revision while the
  original lease remained reachable on its pinned release. The API test
  verifies permissions, stale revisions, and a single audited retry when two
  requests arrive together.
- A packaged CLI read the journal and checked the mirror and engine for an
  installed systemd user service. `kit orchestrate restart` replaced the
  agent process using the saved token. A new relay connection reached the
  same container on the original lease. The CLI integration test checks
  SSH routing for diagnosis, journal access, and restart.
- The two-host fixture used `kit orchestrate source link --ssh` on the
  platform side and `kit orchestrate release publish --ssh` on the challenge
  side. The catalogue import used `kit orchestrate import` with the same
  reviewed commit.
- A live Docker rehearsal used `kit orchestrate release publish` over the
  SSH command path while the systemd agent served an existing lease. All
  67 requests through that lease succeeded during the packaged CLI run.
  The new revision became current and the lease retained its original release,
  container, and agent process. A regression test verifies preview cleanup
  leaves runtime staging untouched.
- The packaged CLI initialized a fresh publisher over the SSH command path
  from an initialized platform directory. The publisher used the saved
  platform URL and cloned its own mirror. The fixture kept a separate
  challenge-host user configuration directory and verified the agent
  settings, relay listeners, bandwidth limit, and image build configuration.
- On a fresh PostgreSQL-backed platform, an archived CLI created, listed, and
  revoked an API token without a browser. The token was usable before revocation,
  stayed in a mode-0600 file, and the CLI refused to overwrite that path. The CLI
  closed each temporary session. With MFA enabled, password-only login failed
  and a recovery code on the second input line worked.
- The same archived CLI created and listed draft events using the saved platform
  address. An event-scoped token advanced its event through scheduled, live,
  and paused states and could not change another event. The release workflow
  exercises event creation, listing, and start with the packaged binary.
- In a local split-directory Docker rehearsal, the archived CLI created the
  owner, draft event, and event-scoped publisher token. The host initialized
  through the SSH command fixture. With that token, the systemd agent served
  the imported Compose release over the player relay and cleaned up the lease
  after an organizer stop. Pool occupancy returned to zero.
- A split-directory Docker rehearsal distinguished a missing agent check-in,
  an unreachable engine, and an unhealthy gateway using the CLI. A request
  queued during the engine outage and resumed with the same lease ID when
  the engine returned. Pausing one gateway preserved both reserved slots
  and the other player's connection. Bringing the gateway and then the
  systemd agent back restored access to the original containers.
- PostgreSQL coverage verifies a warm standby stays unassigned when its
  agent loses the engine or misses check-ins. A fresh report restores
  standby assignment, including concurrent requests for the same scoring
  identity.
- A PostgreSQL test with two agent identities verifies that new shared
  connections and instance lookups prefer a ready replica on the host with a
  successful engine check. Tickets still revalidate their pinned replica.
  A replacement on a stale host leaves the serving release in place until
  the full replacement target has fresh, successful engine reports.
  Scaling down during an engine outage keeps the reachable ready replica even
  when it started second. The retired replica retains its pool slot until the
  affected agent returns and completes cleanup.
- A local Docker rehearsal with a checksummed CLI archive injected a Compose
  teardown error while the agent and engine stayed connected. The CLI and
  organizer inventory showed the failure while the container and its slot
  stayed reserved. Once the error cleared, the same agent retried within 22
  seconds, removed the project, and released the slot. Chromium verified
  the inventory at 360px and 1440px in light and dark. PostgreSQL coverage
  rejects cleanup reports from a different agent or a superseded claim.
- `kit orchestrate instance start`, `status`, and `stop` exercised the API
  against a live event. A resident Docker agent created a private project from
  the pinned release. The submission API accepted its flag for the owner.
  Explicit stop and lease expiry removed the project. PostgreSQL tests confirm
  concurrent teammate requests share one lease, agents resume their own work,
  and the pool admits queued work only after cleanup frees capacity.
- `kit orchestrate build` used a containerized BuildKit builder and a disposable
  OCI registry. Pulling the result by digest produced the committed fixture
  contents even after the working tree changed. The command refused the default
  engine-integrated builder, and tests reject symlink build inputs.
- A signed push built and uploaded an image, passed readiness with the registry
  digest, and recorded an immutable Compose release. A subsequent broken
  Dockerfile reported `build_failed` and preserved the previous release.
  Manual publication from a build receipt passed and retry returned the same
  release. PostgreSQL tests cover lease renewal and reject renewal by a
  superseded owner.
- The challenge agent has its own Git mirror and connects to the event's API
  using an event-scoped token. A systemd rehearsal verified start, authenticated
  job polling, shutdown, and restart with the saved token. The packaged CLI test
  exercises a separate publisher directory and the token-authenticated API calls.
  A local two-directory rehearsal sent a signed push to the actual API, advanced
  both independent Git mirrors, ran a private Docker Compose preview, and read
  the published release back from the API.
- The signed-push Compose rehearsal published an inert HTTP workload and
  deduplicated a repeated delivery. A failed readiness check kept the last
  release active. A Git revert published a new release. After the worker was
  killed during a preview, a fresh worker removed the orphaned preview and
  reclaimed the job. PostgreSQL tests cover tenant scoping and reject an expired
  claim while recording a release and its job outcome for the new owner.
- `kit orchestrate release publish` saved a digest-pinned Compose workload after its
  HTTP preview passed. The current release survived a failed readiness check
  and an out-of-date publication attempt. A Git revert published a new
  release. PostgreSQL tests cover overlapping publications, idempotent retry,
  tenant scoping, immutable artifacts, and one audit and outbox entry per
  release.
- `kit backup` and `kit restore` recovered a signed-in session, event,
  installation keys, Git mirror, and protected challenge answer on a fresh
  Scale Compose project. The source instance stayed available. A checksum
  mismatch left the destination untouched, and a failed PostgreSQL restore
  cleaned up its partial project.
- The web image serves the searchable Kitsune Book at `/docs`. Chromium
  verified light and dark layouts, direct search, inline Mermaid diagrams,
  and the header link for platform administrators. The link was absent for
  an anonymous reader and a signed-in player.
- All 107 OpenAPI operations and 127 schemas render as searchable reference
  chapters, with the Swagger UI linked from the book. The API walkthrough
  created and opened an event, registered a player, scored the first solve,
  and recovered the original submission receipt on retry.
- `kit status`, `kit logs`, and `kit down` operated on a fresh Compose instance
  started by `kit up`. Status showed the stopped services, their logs remained
  readable, and the administrator account survived the restart.
- A fresh Compose instance applied `kit orchestrate source webhook` and
  `kit orchestrate source answer` without hand-editing configuration. Correctly
  signed pushes validated the exact commit and redelivery returned the same job
  ID. A wrong signature and repository ID returned 401. An imported answer
  containing punctuation and Unicode produced the expected SHA-256 digest.
  CLI tests cover concurrent settings updates and private file permissions.
- `kit orchestrate preview` executed a pinned multi-service Docker Compose
  workload with Caddy, Next.js, PostgreSQL, and Redis on a private network.
  The declared HTTP readiness route passed. A later revision with a failing
  readiness route timed out. Both runs removed their containers, networks,
  and volumes. Unit tests verify isolation rules and strict Clippy passes.
- The `kit init` wizard was exercised in a real terminal, including recovery
  from invalid choices. A scale instance started private Redis and NATS
  JetStream services, used Redis for rate limits, and persisted an event in
  JetStream. CLI tests cover both Lean and scripted Scale setup.
- `kit orchestrate source link`, `check`, and `refresh` manage a local Git mirror
  from the instance directory. A fresh Compose rehearsal imported the linked
  commit through the API and picked up the next pinned commit after refresh.
  CLI tests cover a missing branch and uncommitted changes, and strict CLI
  Clippy passes.
- `kit init` generated a private instance directory from an installed binary
  run outside the checkout. `kit up --directory` started a fresh Compose
  project with local API and web images in under 12 seconds in the smoke run.
  PostgreSQL, API, and web passed readiness, and the fresh instance reported
  that first-run setup was required. CLI tests confirm the generated secret
  stays private and reruns preserve the existing files.
- On that fresh instance, `kit doctor` reported readiness before and after
  `kit admin create`. The CLI created the administrator through the setup API,
  a repeat request was rejected, and the organizer signed in successfully.
- The opt-in Prometheus listener exposes API request, WebSocket and SSE,
  and submission measurements. A loopback scrape returned the expected
  Prometheus format, while the public API returned 404 for `/metrics`.
  PostgreSQL-backed tests verify bounded endpoint labels, authorized realtime
  dispatch counts, and fresh submission counts without replay inflation.
- `kit migrate` applies every embedded migration to a fresh PostgreSQL
  database and can be rerun. The CLI integration test checks the applied
  migration list against the embedded versions. CLI tests and strict Clippy pass.
- The signed Git push API passes PostgreSQL tests for repository and branch
  matching, concurrent redelivery, permission-scoped history, expired worker
  claims, exact revisions, and validation results. The full all-feature Rust
  suite and strict Clippy pass. OpenAPI and the TypeScript client are generated.
- The organizer Git validation sheet shows real signed deliveries against a
  local Git repository, including an older valid commit and a newer invalid
  manifest. Chromium verified keyboard focus, Escape, reduced motion, and
  no overflow at 360, 390, 800, 1024, and 1440px. Light desktop and dark mobile
  screenshots were reviewed and axe found no violations in the sheet. The
  web checks and webpack production build pass.
- `PROMPT.md` read and treated as the source specification.
- CTFd reference inspected only for externally visible features and schema
  concepts; no source or assets copied.
- Current Linux toolchain: Rust 1.97.0, Node 26.4.0, and pnpm 10.13.1.
  Next 16 production builds remain on Turbopack; local development uses the
  supported webpack dev mode because Turbopack panics while emitting the
  authenticated challenge route on this host.
- The scoreboard token scan, formatter, ESLint, strict TypeScript, five Vitest
  assertions, production build, and authenticated SSR smoke are green. The
  production route manifest marks `/scoreboard` as request-time server rendered.
- The team route passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, authenticated team creation, event
  registration, and SSR roster/registration smoke. The route manifest marks
  `/team` as request-time rendered.
- The account route passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, and authenticated SSR inventory
  smoke, including API-token creation and authenticator-start verification. The
  route manifest marks `/account` as request-time rendered.
- Live operations passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, authenticated SSR health smoke, and
  an idempotent scoreboard-control mutation.
- Organizer event management passes the token scan, formatter, ESLint, strict
  TypeScript, nine Vitest assertions, production build, authenticated SSR
  inventory smoke, and disposable event creation.
- Challenge authoring passes the token scan, formatter, ESLint, strict
  TypeScript, nine Vitest assertions, production build, authenticated SSR
  inventory smoke, and disposable draft challenge creation.
- Access management passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, authenticated SSR inventory smoke,
  and a disposable custom-role assignment and revocation lifecycle.
- Audit history passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, authenticated SSR history smoke,
  and exact-action API filter verification.
- Platform settings passes the token scan, formatter, ESLint, strict TypeScript,
  nine Vitest assertions, production build, authenticated SSR inventory smoke,
  and a disposable OAuth-client creation and revocation lifecycle.
- Automation passes the token scan, formatter, ESLint, strict TypeScript, eleven
  Vitest assertions, production build, and authenticated SSR empty-state smoke.
- Organizer team administration passes the token scan, formatter, ESLint, strict
  TypeScript, eleven Vitest assertions, production build, authenticated SSR
  inventory smoke, and non-mutating transfer and merge guard verification.
- Core workspace format, 17 domain tests, and strict workspace Clippy pass.
- PostgreSQL 17 migration applies from empty state; SQLx compile-time query
  metadata is checked in; transactional audit/outbox/idempotency test passes.
- Lean cache/EventBus, typed automation DAG validation/execution, centralized
  public-network egress policy, and signed redirect-safe webhook delivery pass 7
  focused tests and strict Clippy.
- Live Axum server smoke passes schema migration, auto-generated 0600 cookie key,
  `/health`, `/ready`, OpenAPI 3.1, first-run admin creation, encrypted cookies,
  session recovery, 18-permission super-admin grant, CSRF rejection, logout, and
  graceful shutdown.
- Local self-registration, email-verification and recovery token persistence,
  XChaCha20-Poly1305-sealed TOTP secrets, replay-resistant authenticator login,
  single-use recovery codes, and account-owned session revocation pass a second
  PostgreSQL-backed API journey.
- Optional SMTP delivery is wired end to end without becoming a lean-mode boot
  dependency. The TLS-first pooled adapter validates authentication pairs,
  permits plaintext only on loopback, redacts secrets, bounds retries/timeouts,
  and renders escaped multipart verification/recovery messages. The API derives
  action URLs only from the canonical public origin, keeps unknown recovery
  responses invariant, and treats relay failure as an optional-channel failure.
  Real local-relay and PostgreSQL-backed recording-notifier tests cover delivery,
  token consumption, and the no-enumeration boundary.
- SvelteKit production build passes strict TypeScript/Svelte diagnostics,
  ESLint/Prettier, and 9 Vitest assertions. The generated TypeScript client is
  derived from the code-generated OpenAPI 3.1 document.
- Tenant-scoped event and challenge create/list APIs now enforce explicit RBAC
  and CSRF, hash exact answers before persistence, filter player visibility by
  lifecycle/time/division/prerequisites, and atomically emit audit/outbox rows.
  Ten API tests, strict Clippy, SQLx offline compilation, and the regenerated
  OpenAPI/TypeScript contract are green.
- Repository-wide Rustfmt, Prettier, and EditorConfig policy is executable from
  the root; dense pre-existing Svelte markup was expanded and all format checks
  are enforced by the lint gate.
- Neutral Kon slots, separate tone/branding controls, the free de-brand path and
  support nudge, disabled-by-default white-label entitlement UX, dark/light
  tokens, responsive player shell, organizer shell, automation canvas, and
  component catalog are wired without introducing final mascot artwork early.
- Event setup, active-event selection, challenge authoring, and the categorized
  player board now call the generated API client and react to domain-event
  fanout. Active selection survives hard navigation and is cleared on logout.
- Organizer lifecycle controls now move events through domain-validated
  draft/scheduled/live/paused/ended/archive transitions; invalid historical
  reopen attempts return conflicts, while successful changes are audited,
  outboxed, and published in realtime.
- Tenant-scoped teams now support self-service creation, digest-only one-time
  invite codes, player joining, and atomic captain transfer. PostgreSQL enforces
  one team per user per organization and unique invite lookup under races;
  managed role upgrades keep existing installations authorized.
- Jeopardy submissions now validate exact, case-insensitive, regex, choice, and
  manual-review answers inside a challenge-scoped transaction; enforce global,
  per-challenge, and authored attempt budgets; persist answer digests only; and
  replay immutable receipts for idempotent retries. Accepted solves append
  deterministic score and first-blood bonus entries with audit/outbox events.
- The live responsive scoreboard ranks individual or team competitors, supports
  division filtering at the API, honors hidden and frozen public views, and
  refreshes from cross-node-ready score events. Organizer freeze/unfreeze and
  hide/reveal controls are API-backed and audited.
- Hint authoring and one-time unlock economics are now end-to-end. Locked hint
  content never enters player responses, user/team unlock identity is resolved
  with the same event policy as scoring, positive costs append negative score
  entries, repeated unlocks are free idempotent reads, and teammates receive the
  reveal through realtime refresh. API integration and both browser profiles
  exercise the sealed-content and 10-point deduction path.
- Post-solve writeups now support competitor-owned drafts, review submission,
  changes-requested feedback, explicit approval, and publication. Survey
  responses are schema/range validated and organizer analytics expose aggregate
  counts and statistics only. The PostgreSQL-backed API journey exercises every
  transition with matching audit/outbox events. Player writeup/survey forms and
  the organizer review/analytics surface update from realtime events.
- Manual-verification evidence is now XChaCha20-Poly1305 encrypted at rest,
  isolated behind submission-management RBAC, and accepted or discarded in a
  challenge-locked review transaction. Acceptance reuses automatic solve,
  first-blood, frozen-ledger, audit, outbox, and realtime semantics; the API
  journey verifies decryption, player denial, and scoring. The realtime
  organizer queue and player pending state are exercised on desktop/mobile.
- Historical score trails are now derived from the append-only ledger through a
  typed REST/OpenAPI resource that honors division, hidden, frozen, and reversal
  rules. The responsive SVG compares the five leading competitors, exposes a
  keyboard skip path for horizontal mobile overflow, and coalesces realtime
  browser refreshes within 150 ms. API regression tests cover the graph and
  final totals.
- Main-branch CI now compiles SQLx from committed offline metadata and grants
  the RustSec action only check-write permission. The narrow RSA decryption advisory exception is
  documented; SAML encrypted-assertion decryption remains disabled.
- Scoped PASETO v4.local API tokens now use a domain-separated installation key,
  digest-only persistence, mandatory expiry, coarse last-use telemetry, event
  allow-lists, live-RBAC intersection, immediate revocation, and atomic audit/
  outbox events. The generated client drives a full account-security manager
  with one-time reveal, permission/event selection, history, and revocation.
  PostgreSQL-backed API tests verify the credential boundary.
- OAuth2 client credentials now provide account-owned confidential clients with
  digest-only one-time secrets, live-RBAC permission ceilings, event allow-lists,
  RFC-style Basic/form token exchange, 15-minute PASETO access tokens, durable
  exchange audit/outbox events, coarse use telemetry, and immediate client
  revocation. OpenAPI, the generated client, a dedicated account manager, real
  and API integration coverage are green.
- Frontend control flow now requires explicit braces through ESLint, and the
  formatter expands every such body into readable multiline code. The policy
  was applied across the Svelte and TypeScript application before verification.
- Tenant-scoped OIDC provider persistence now seals confidential configuration,
  stores digest-only state/browser bindings and sealed PKCE/nonce flow material,
  enforces one-time expiry and provider-disable races, provisions canonical
  player grants, applies explicit-only verified-email linking, and commits login
  audit/outbox events atomically. Its PostgreSQL journey and strict Clippy pass.
- OIDC Authorization Code + PKCE is now complete through the protocol and
  product boundaries: trusted discovery, signed ID-token/issuer/audience/expiry/
  nonce/access-token-hash verification, exact-origin and DNS-pinned egress,
  canonical callbacks, encrypted path-scoped flow cookies, organizer management,
  public provider discovery, generated API client, and responsive admin/login
  surfaces. A real locally signed identity-provider integration covers success,
  replay, nonce substitution, secret rotation, CSRF, session issuance, and
  durable audit/outbox behavior.
- Mobile navigation now positions independently from the blurred sticky header,
  and reserves scroll space for its fixed control bar. Disabled setting descriptions
  retain AA contrast while only their unavailable switch is visually muted.
- WebAuthn passkeys are now complete end to end. The server derives an exact RP
  ID and origin from canonical public configuration, requires user verification,
  encrypts serialized verifier state server-side, binds each five-minute
  ceremony to an HttpOnly cookie digest, consumes successful ceremonies exactly
  once, updates signature state, and prevents revoking a final login method.
  Registration, passwordless login, safe credential management, audit/outbox
  events, generated OpenAPI/TypeScript types, and the account/login UI are
  covered by PostgreSQL tests.
- Passkey verification is green with Rust 1.97 CI-parity format/Clippy/tests,
  regenerated OpenAPI and TypeScript contracts, frontend lint/typecheck/Vitest/
  and production build.
- SAML 2.0 federation is complete through the protocol, persistence, API, and
  product surfaces. AuthnRequests are signed; assertions require signatures and
  issuer/audience/destination/recipient/time/InResponseTo validation; browser
  flows use sealed RelayState plus independently digested cookies; response and
  assertion IDs are reserved transactionally in PostgreSQL. Metadata supports
  bounded paste or SSRF-safe URL ingestion with optional pinned XML-signature
  trust. Stable 0600 first-boot SP credentials, metadata/ACS endpoints, explicit
  provisioning/link policy, organizer management, public login discovery,
  generated OpenAPI types, and responsive UI are exercised by a real signed IdP
  integration.
- Dynamic-instance submission verification now binds the authored dynamic-only
  policy to the exact unexpired user/team lease, compares only fixed-length flag
  digests in constant time, and reuses the existing challenge lock, idempotent
  receipt, solve, first-blood, score, audit, and outbox transaction. Core policy
  tests and the PostgreSQL-backed API journey cover mixed-policy rejection,
  missing leases, wrong flags, accepted flags, and plaintext non-persistence.
- Instance-ready issuance and flag rotation now use an audited PostgreSQL
  repository shared by provider adapters and submission verification. It
  validates tenant/template ownership, bounds TTL and connection data, rejects
  connection secrets, enforces one active competitor lease, replays exact
  provisioning retries, and protects rotations with a monotonic generation
  compare-and-swap. Six database tests, the core lifecycle test, and strict
  Clippy are green.
- Plugin Jeopardy answers now execute through a zero-import Wasmtime Component
  Model world after Ed25519 manifest, artifact digest, declared-kind, and
  capability checks. Memory, fuel, relative epoch deadlines, and concurrency
  budgets fail closed. A read-only gameplay preflight prevents hidden,
  inactive, solved, or exhausted challenges from invoking untrusted code; the
  locked transaction rechecks a revision- and answer-bound verifier decision.
  Exact-answer idempotent replays bypass the component safely. Core contracts,
  signed component tests, the PostgreSQL scoring journey, strict Clippy,
  generated API client, and the admin authoring form are green.
- Team lifecycle now includes digest-only one-time invite rotation, captain
  transfer-before-leave, captain removal of non-captains, self-service leave,
  explicit event registration/status/withdrawal, and division/bracket tenant
  validation. Registration and later joins serialize on the team row and enforce
  every active registered event's size limit. Generated REST/UI surfaces, the
  PostgreSQL journey, strict workspace Clippy/tests, and responsive production
  build are green.
- Organizer team operations now provide tenant-scoped roster discovery,
  captain-safe member transfers, and complete historical team merges through
  RBAC/CSRF-guarded OpenAPI resources and a dedicated responsive admin surface.
  Mutations lock teams deterministically, block live competitors and active
  instances, enforce pending-event size limits, reassign every persisted
  `team_id` owner, resolve uniqueness collisions deterministically, and commit
  audit/outbox events atomically. PostgreSQL collision tests, API RBAC/CSRF
  integration, generated TypeScript contracts, and strict frontend checks cover
  the slice.
- Ranked and historical score projections now use tenant/event/division/
  audience/revision-scoped snapshots through the shared cache adapter. Score
  bursts coalesce into one cross-node revision increment every 100 milliseconds,
  scoreboard controls invalidate synchronously, and cache failures fall back to
  PostgreSQL with a 750-millisecond stale-read ceiling. Focused cache tests,
  strict Clippy, and the full PostgreSQL-backed scoring journey are green.
- Public competitor profiles now combine revision-cached standings with
  tenant-scoped identity, event registration, team relationships, and indexed
  recent solves. Hidden/frozen controls cannot be bypassed by direct profile
  URLs; arbitrary custom fields and email remain private. Generated OpenAPI and
  TypeScript contracts, user/team API coverage, strict workspace Clippy,
  and responsive production builds are green.
- The protected route audit now resolves organization and canonical event-scoped
  grants through the shared actor extractor. Scoped credentials remain denied on
  non-event and sibling-event resources. Realtime WS/SSE requires `event_read`,
  drops cross-organization and platform envelopes before serialization, and
  gates sensitive auth, submission, instance, automation, plugin, configuration,
  notification, and integrity events by explicit permissions. Focused policy,
  path parsing, and PostgreSQL grant-scope tests plus strict Clippy are green.
- Redis now implements the shared cache contract through a reconnecting,
  TLS-capable connection manager with two-second command bounds, safe installation
  namespaces, binary values, idempotent delete, and an atomic Lua increment that
  applies TTL only when a window begins. Explicit `redis_url` configuration
  selects it in the server; lean and full profiles remain bootable on the bounded
  local adapter when absent. A real Redis 8.2 Testcontainer proves cross-client
  visibility, namespace isolation, 24-way atomicity, expiry reset, and removal;
  full workspace tests and strict Clippy are green.
- NATS JetStream now implements durable, deduplicated event publication and
  live broadcast fanout across stateless API nodes. The adapter bounds connect,
  stream-management, publish, and acknowledgement operations; caps event and
  stream storage; validates installation namespaces and subjects; and discards
  malformed or subject-mismatched envelopes without logging payloads. Explicit
  `nats_url` configuration selects it while zero-config profiles retain the
  bounded local bus. A real NATS 2.12 Testcontainer proves cross-client fanout,
  filtering, malformed-message rejection, and namespace isolation; strict
  workspace Clippy and the all-feature workspace suite are green.
- Event divisions and tournament brackets now have complete tenant/event-scoped
  REST and OpenAPI resources for list, create, update, and delete. Mutations use
  explicit command objects, event-management RBAC, CSRF, bounded Unicode-safe
  names and numeric limits, database uniqueness, and atomic audit/outbox events.
  Deletion locks the classification and rejects assigned entrants instead of
  silently nulling historical placement. A fresh-database API journey covers
  organizer lifecycle, player read/denied-write access, registration linkage,
  conflict-safe deletion, withdrawal, and all six audit actions. Generated SQLx
  metadata/TypeScript contracts, 18 API tests, the full all-feature workspace,
  strict Clippy, and every frontend check/build are green.
- Audit history is now exposed through an organization-scoped, RBAC-protected
  REST/OpenAPI resource with descending keyset pagination and bounded exact
  event, actor, action, resource, and time filters. PostgreSQL rejects ordinary
  audit-row updates and deletes through an append-only trigger. The polished
  organizer timeline uses the generated client, retains filters while paging,
  and handles empty/loading/error states. API integration covers pagination,
  filtering, malformed cursors, player denial, and direct SQL mutation rejection;
  frontend checks, strict Clippy, and the production build are green.
- Main CI run 29975439643 passed Web, dependency audit, strict Rust
  Clippy, OpenAPI drift, and the full all-feature Rust suite. Its Rust job was
  marked failed only when the cache post-job exhausted runner disk after those
  gates; repository-wide no-debug/non-incremental development and test profiles
  now bound artifact storage without requiring privileged workflow-file access.
- Main CI run 29976305868 is fully green across Rust, Web, and dependency
  audit; the bounded Cargo profiles eliminated the cache post-job
  disk exhaustion while preserving every substantive gate.
- Organizer identity administration now exposes tenant-scoped users, the
  supported permission catalog, custom roles, and organization/event/team role
  grants through RBAC/CSRF-guarded REST/OpenAPI resources. Custom roles cannot
  acquire platform authority, built-ins cannot be mutated, assigned roles cannot
  be deleted, and a uniqueness constraint rejects duplicate scoped grants under
  races. Disabling an account revokes its sessions and API tokens, while self
  disable and removal of the final active platform manager fail closed. A real
  PostgreSQL API journey covers player denial, Argon2id-only account creation,
  role/grant lifecycle, session revocation, protected invariants, and immutable
  audit/outbox events; SQLx metadata and strict workspace Clippy are green.
- Delegated identity operators now require independent `platform_manage`
  authority before editing a platform manager or assigning/revoking a
  platform-authority grant. The responsive access workspace uses the generated
  client for local account lifecycle, custom-role composition, permission
  discovery, and organization/event/team-scoped grants. The shared
  disabled-button treatment keeps its contrast during asynchronous state
  transitions.
- Main CI run 29974725515 exposed GitHub runner storage admission when two test
  JetStreams each reserved the one-gigabyte production limit. Stream retention
  is now an explicit validated adapter configuration; production retains its
  bounded default while integration tests reserve 16 MiB per namespace. Three
  repeated real-container runs and the full workspace suite pass locally.
- Cache-commit CI exposed one team-merge assertion comparing Rust nanoseconds
  to PostgreSQL microseconds. The assertion now matches the storage contract;
  five repeated focused runs and the full all-feature workspace suite pass.
- Notification delivery now uses descending `(created_at,id)` cursors, creates
  in-app delivery receipts transactionally, keeps mark-read idempotent without
  duplicate audit/outbox events, filters tenant/event visibility through role
  grants, and hides expired or retracted records. Organizer creation and
  retraction publish typed events after durable commits. Repository and API
  lifecycle tests, all 53 core/database/API tests, offline SQLx checking, and
  strict all-feature workspace Clippy are green.

## Risks being actively retired

- The acceptance surface is broad; each milestone is split into independently
  testable vertical slices so claims remain evidence-based.
- Final mascot artwork must be human-authored: art is deliberately blocked until
  milestone 16 and will carry provenance documentation.
- Recovery initiation and optional SMTP delivery are enumeration-safe end to
  end; SMTP remains absent by default and a missing full-profile configuration
  degrades to an explicit warning instead of blocking boot.
- SAML assertion encryption is intentionally disabled while its RustCrypto RSA
  key-transport backend remains subject to RUSTSEC-2023-0071; signed plaintext
  assertions are the supported profile and the audit exception is documented.
