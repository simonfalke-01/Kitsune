# API request fields and accepted values

Paths below are relative to `/api/v1`, except `/oauth/token`. Send JSON with
`Content-Type: application/json` unless a section specifies a form. Resource
IDs are UUIDs. Timestamps use RFC 3339, for example `2026-12-05T10:00:00Z`.
Use an allowed browser session or bearer token. Browser-session writes need
`X-CSRF-Token` when the operation requires CSRF proof.
[Authentication and errors](API.md) · [Machine-readable schemas](../web/openapi.json)

## Create and operate an event

`POST /events` requires `event_manage`.

| Field                  | Accepted values                                                                                                                    |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `name`, `description`  | Required strings. `name` must contain text. `description` supports Markdown and takes up to 100,000 bytes                          |
| `slug`                 | Required. 1–63 lowercase ASCII letters, digits, and hyphens. Start and end with a letter or digit                                  |
| `state`                | Required. `draft`, `scheduled`, `live`, `paused`, `ended`, or `archived`                                                           |
| `participation`        | Required. `individual`, `team`, or `hybrid`                                                                                        |
| `modes`                | Required nonempty array from `jeopardy`, `koth`, `attack_defense`, and `workshop`. Use `jeopardy` for the complete hosted workflow |
| `starts_at`, `ends_at` | Optional timestamp or `null`. If both are present, end must follow start. Submissions require `live` within this window            |
| `team_size_limit`      | Optional positive integer up to 32767, or `null`                                                                                   |

```json
{
  "name": "Lantern Invitational",
  "slug": "lantern-invitational",
  "description": "A two-hour Jeopardy event.",
  "state": "scheduled",
  "participation": "team",
  "modes": ["jeopardy"],
  "starts_at": "2026-12-05T10:00:00Z",
  "ends_at": "2026-12-05T12:00:00Z",
  "team_size_limit": 4
}
```

Send `{"state":"live"}` to `PATCH /events/{event_id}/state`. These transitions
are permitted. Repeating the current state is safe.

| From        | May move to                     |
| ----------- | ------------------------------- |
| `draft`     | `scheduled`, `live`, `archived` |
| `scheduled` | `draft`, `live`, `archived`     |
| `live`      | `paused`, `ended`               |
| `paused`    | `live`, `ended`                 |
| `ended`     | `archived`                      |
| `archived`  | No new state                    |

`PATCH /events/{event_id}/scoreboard-controls` requires `scoreboard_manage`
and both Booleans, `frozen` and `hidden`. For example, `{"frozen":true,"hidden":false}`
keeps the pre-freeze board visible to players while scoring continues.

Create or update a division with `{"name":"Novice","position":0}`. Names
are 1–100 printable characters and unique within the event. Position is
0–100000. A bracket takes `{"name":"Qualifier A","advancement_slots":2}`.
The same name rule applies and slots can range from 0 through 32767. These
resources are under `/events/{event_id}/divisions` and `/events/{event_id}/brackets`.

## Create a challenge

`POST /events/{event_id}/challenges` requires `challenge_manage`. Supply
all fields below except the optional `max_attempts` and visibility dates.
Use empty arrays for optional collections with no items.

| Field              | Accepted values                                                                                                                                                                                                                            |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `name`, `category` | Nonempty strings                                                                                                                                                                                                                           |
| `description`      | Markdown string up to 200,000 bytes                                                                                                                                                                                                        |
| `kind`, `answers`  | One kind object and its compatible answer-rule array. Up to 32 answer rules                                                                                                                                                                |
| `state`            | `draft`, `testing`, `scheduled`, `published`, `hidden`, or `archived`. Only `scheduled` and `published` are eligible for player visibility                                                                                                 |
| `scoring`          | Object tagged by `kind`. See the scoring table below                                                                                                                                                                                       |
| `visibility`       | Object with required UUID arrays `division_ids` and `prerequisites`. Optionally set `visible_from` (inclusive) and `visible_until` (exclusive) to timestamps. Every prerequisite must be solved. Empty `division_ids` allows all divisions |
| `tags`             | Array of strings. Blank tags are dropped                                                                                                                                                                                                   |
| `max_attempts`     | `null`, omitted, or a positive integer up to 2147483647                                                                                                                                                                                    |
| `position`         | Signed 32-bit integer for sorting. Use nonnegative values from 0 through 100000 to stay within the web editor's range                                                                                                                      |
| `writeups_enabled` | Boolean                                                                                                                                                                                                                                    |
| `hints`            | Up to 64 objects with integer `id`, Markdown `content`, and nonnegative integer `cost`. Use distinct positive IDs up to 2147483647                                                                                                         |
| `survey`           | Array of objects with `key`, `prompt`, Boolean `required`, and optional `range`. `range` is `null` or an inclusive `[minimum, maximum]` pair of integers. Use distinct, nonempty keys                                                      |

### Match a challenge kind to its answer rules

| `kind.type`           | Additional kind fields                                 | Compatible `answers`                                                                                                     |
| --------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| `static_flag`         | None                                                   | One or more `exact` and/or `regex` rules                                                                                 |
| `file_backed`         | None                                                   | One or more `exact` and/or `regex` rules. Place download links in `description`                                          |
| `remote_service`      | `connection` string                                    | One or more `exact` and/or `regex` rules. Use a connection your event provides, such as `https://challenge.example.org/` |
| `multiple_choice`     | `choices` array of strings                             | `choice` rules matching choices in that array. A player submits one option per attempt                                   |
| `manual_verification` | None                                                   | Exactly `[{"kind":"manual"}]`                                                                                            |
| `dynamic_instance`    | `template` string                                      | Exactly `[{"kind":"dynamic"}]`. Verification requires a ready instance for the competitor                                |
| `plugin`              | `plugin` key, `kind` key, optional `config` JSON value | Exactly `[{"kind":"plugin"}]`. Requires a registered verifier                                                            |

An exact rule takes `value` and Boolean `case_insensitive`. A regex rule takes
`pattern` and Boolean `case_insensitive`. Patterns use Rust's regex syntax and
accept at most 2048 bytes. Anchor with `^` and `$` when the whole answer must
match. A choice rule takes `value`. The API omits answer rules from challenge
responses. The REST validator also permits mixing exact, regex, and choice
rules on the text and multiple-choice kinds. The web editor uses the intended
pairings in the table.

| `scoring.kind` | Extra fields                                                                                                                                   |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `static`       | `points`, a nonnegative integer                                                                                                                |
| `dynamic`      | Integer `initial` and `minimum` where `0 <= minimum <= initial`, and positive integer `decay`. The floor is reached after `decay` prior solves |
| `plugin`       | Nonempty `plugin` and `strategy` keys. The configuration shape is accepted. Plugin scoring is under development                                |

Here is a complete multiple-choice request with a hint and an optional
post-solve rating. Set `state` to `draft` when preparing content.

```json
{
  "name": "Compass",
  "category": "Warmup",
  "description": "Which direction is 90 degrees clockwise from north?",
  "kind": { "type": "multiple_choice", "choices": ["North", "East", "South", "West"] },
  "state": "published",
  "scoring": { "kind": "static", "points": 100 },
  "visibility": { "division_ids": [], "prerequisites": [] },
  "tags": ["beginner"],
  "max_attempts": 3,
  "writeups_enabled": false,
  "position": 0,
  "answers": [{ "kind": "choice", "value": "East" }],
  "hints": [{ "id": 1, "content": "Follow the compass clockwise.", "cost": 0 }],
  "survey": [
    { "key": "clarity", "prompt": "How clear was the prompt?", "required": false, "range": [1, 5] }
  ]
}
```

Git uses its own YAML manifest fields and tagged objects. For example, a
Git exact answer uses `verification.kind: secret`. [Git manifest fields](CHALLENGE_RELEASES.md#challenge-manifest-fields)

## Import challenges from Git

`GET /events/{event_id}/challenge-import` returns the configured `branch`,
full `commit`, and `challenges`. Entries report `source_id`, `manifest`,
name, category, delivery and provider, attachment count, effective opening
and retirement times, and `status` (`new`, `imported`, `ready_to_publish`, or
`blocked`). `ready_to_publish` identifies an existing managed draft from the
reviewed commit whose current release passed preview.
Inspect `problem` on blocked entries. The preview omits answer values.

`POST` to the same path with `commit` from that response. Both calls
require `challenge_manage`; send `X-CSRF-Token` for a cookie-authenticated
`POST`.

```json
{
  "commit": "0123456789abcdef0123456789abcdef01234567",
  "publish": false
}
```

`publish` is an optional Boolean and defaults to `false`. When true, eligible
new challenges and ready managed drafts become `published`. Managed workloads
need a verified release for the same commit, delivery mode, and provider.
Plugin-scored challenges use `draft`. The response reports `commit`,
`imported`, `published_drafts`, and `skipped`. `imported` counts newly created
records. `published_drafts` counts existing records whose state changed.
`skipped` counts source IDs that the operation left unchanged. A missing
linked source returns `404`. If the branch tip changed, `409` tells you to
refresh the preview.
Invalid declarations and blocked new entries return `422`.
[Configure the event's Git source](CHALLENGE_RELEASES.md#configure-a-git-source)

## Open a managed HTTP challenge

`POST /events/{event_id}/challenges/{challenge_id}/instance/browser-access`
requires an interactive session with `challenge_read` and its CSRF token.
Kitsune returns `launch_url`, `ticket`, and `expires_at` for a ready workload
with browser access enabled. Submit `ticket` as a form field to `launch_url`
from the platform origin. The challenge host exchanges it for a host-only
browser cookie. Keep the ticket out of URLs. Kitsune rechecks the session and
lease while forwarding traffic. [Browser relay setup](CHALLENGE_RELEASES.md#enable-browser-access)

## Teams, submissions, and participant work

| Request                                                         | Fields and options                                                                                                                                    |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `POST /teams`                                                   | `name` string. The response reveals the invite code                                                                                                   |
| `POST /teams/join`                                              | `invite_code`, the 20–128 byte code from a captain                                                                                                    |
| `POST /teams/{team_id}/captain`                                 | `user_id` of an existing member. The current captain transfers control                                                                                |
| `PUT /events/{event_id}/registration`                           | Optional `division_id` and `bracket_id`, both UUID or `null`. `{}` registers without either. Team participation attaches the registration to the team |
| `POST /admin/teams/{source_team_id}/members/{user_id}/transfer` | `target_team_id`, plus `replacement_captain_id` when transferring the captain                                                                         |
| `POST /admin/teams/{source_team_id}/merge`                      | `target_team_id` selects the surviving team                                                                                                           |
| `PUT /events/{event_id}/challenge-presence`                     | `challenge_id` UUID for a visible challenge, or `null` to clear presence                                                                              |
| `POST /events/{event_id}/challenges/{challenge_id}/submissions` | `idempotency_key` UUID and nonempty `answer`, up to 4096 bytes. Repeat the same key and answer to recover a receipt                                   |
| `PATCH /events/{event_id}/manual-reviews/{submission_id}`       | `accepted` Boolean and optional `note` up to 10,000 bytes                                                                                             |
| `PUT /events/{event_id}/challenges/{challenge_id}/writeup`      | Markdown `body` up to 100,000 bytes and Boolean `submit`. Use `false` for a draft                                                                     |
| `PATCH /events/{event_id}/writeups/{writeup_id}`                | `state` is `changes_requested`, `approved`, or `published`. Include `feedback` when requesting changes. Approve before publishing                     |
| `POST /events/{event_id}/challenges/{challenge_id}/survey`      | `answers` object mapping authored keys to integers. For example, `{"answers":{"clarity":5}}`                                                          |

## Configure access and integrations

| Request                                                                          | Fields and options                                                                                                                                                                                     |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `POST /setup`                                                                    | `organization_name`, `organization_slug`, `display_name`, `email`, `password`. Organization name up to 120 characters, slug follows the event key rules, and display name up to 80 characters          |
| `POST /auth/register`                                                            | `organization` key, `display_name`, `email`, and `password`. Local account passwords must be 12–128 characters                                                                                         |
| `POST /auth/login`                                                               | `organization`, `email`, and `password`. Optional `mfa_code` accepts a six-digit authenticator code or a recovery code                                                                                 |
| `POST /auth/email/verify`, `POST /auth/recovery`, `POST /auth/recovery/complete` | Verification takes `token`. Recovery start takes `organization` and `email`. Completion takes `token` and a new `password`                                                                             |
| `POST /auth/mfa/totp/confirm`                                                    | `code`, the six-digit code from your authenticator after starting enrollment                                                                                                                           |
| `POST /auth/passkeys/register/start`, `POST /auth/passkeys/login/start`          | Registration takes `name`. Login takes `organization`, `email`, and optional same-origin path `return_to`. Pass the WebAuthn credential in the `credential` field at the corresponding finish endpoint |
| `POST /admin/users`                                                              | `display_name`, `email`, and `password`. Optional `email_verified` defaults to `false`. Optional `custom_fields` defaults to `{}`                                                                      |
| `PATCH /admin/users/{user_id}`                                                   | `display_name`, `email_verified`, `disabled`, and optional `custom_fields`. Supply existing custom fields to keep them. Omission uses `{}`                                                             |
| `POST /admin/roles`, `PUT /admin/roles/{role_id}`                                | `key`, `name`, and `permissions` array. Use the advertised permission keys. `platform_manage` is reserved                                                                                              |
| `POST /admin/role-grants`                                                        | Required `user_id` and `role_id`. Set `event_id`, `team_id`, or both to limit the scope. Omit both for an organization grant                                                                           |
| `POST /auth/tokens`                                                              | `name` (1–80 characters), `scopes`, optional `event_ids`, and optional `expires_in_days` (1–365, default 30)                                                                                           |
| `POST /auth/oauth-clients`                                                       | `name` (1–80 characters), `scopes`, and optional `event_ids`                                                                                                                                           |
| `POST /oauth/token`                                                              | Form-encoded `grant_type=client_credentials` and optional space-delimited `scope`. Authenticate with HTTP Basic using the client ID and secret                                                         |

Use `GET /admin/permissions` for the current permission catalog, or consult
the following keys when creating a custom role. Credential scopes must also
be available to their owner. Pass 1–32 distinct scopes and at most 100 distinct
UUIDs in `event_ids`. Omission or `[]` means organization-wide scope.

```text
audit_read automation_manage challenge_manage challenge_read event_manage event_read
identity_manage instance_manage plugin_manage scoreboard_manage scoreboard_read
submission_create submission_manage team_captain team_create team_join team_manage
```

`custom_fields` is a JSON object. It accepts up to 32 top-level keys and
16 KiB of serialized content. Keys take 1–64 bytes and exclude control
characters. For example, use `{"affiliation":"Example University","mentor":false}`.

### Configure identity providers

Enable `features.external_auth` in the API configuration. Use an interactive
organizer session with `identity_manage` to manage provider records.

For OIDC, `POST /auth/oidc/providers` requires `key`, `display_name`, `issuer_url`,
`client_id`, `client_secret`, `enabled`, `auto_provision`, and `allow_email_link`.
`key` follows the same rules as an event slug. `display_name` is 1–80 characters.
Use the HTTPS issuer identifier registered by the IdP, a client ID up to 512
bytes, and a secret of 16–2048 bytes. `PUT /auth/oidc/providers/{provider_id}`
accepts the same identity and policy fields with the provider key fixed. Omit
`client_secret` to keep the existing credential. Register the response's
`redirect_uri` with the provider.

```json
{
  "key": "campus",
  "display_name": "Campus sign-in",
  "issuer_url": "https://identity.example.org/realms/lantern",
  "client_id": "kitsune-lantern",
  "client_secret": "replace-with-the-registered-secret",
  "enabled": true,
  "auto_provision": true,
  "allow_email_link": false
}
```

For SAML, `POST /auth/saml/providers` requires `key`, `display_name`, `enabled`,
`auto_provision`, `allow_email_link`, and exactly one of `metadata_url` (HTTPS)
or `metadata_xml` (inline XML). `metadata_signing_certificate` optionally pins
the PEM certificate that must verify the metadata signature. Use
`email_attribute` and `display_name_attribute` to map exact signed attribute
names, up to 512 bytes each. `PUT /auth/saml/providers/{provider_id}` can omit
both metadata sources to retain the current metadata. Use signed plaintext
assertions and configure the IdP with the returned SP metadata and ACS URLs.

`enabled` controls availability. `auto_provision` allows an eligible new IdP
user to create an account at first sign-in. `allow_email_link` permits linking
with a matching verified local email. Use the public provider endpoints with
`?organization=<key>` to find enabled options. An optional `return_to` on the
start endpoints takes a local path, such as `/overview`.

## Notifications and query parameters

`POST /admin/announcements` takes `data`, integer `priority`, optional
`event_id`, and optional `expires_at`. `priority` is `0` (standard), `1`
(important), or `2` (urgent). Use `null` or omit `event_id` for an organization
notice. Set `expires_at` to a future timestamp if the notice should disappear.
The web app reads `title`, `body`, and optional `href` from the data object.

```json
{
  "data": {
    "title": "Round is open",
    "body": "Registration stays open during play.",
    "href": "/challenges"
  },
  "priority": 1,
  "event_id": "018f42ca-7e30-7fc1-a67d-abcd12345678",
  "expires_at": null
}
```

| GET resource                       | Accepted filters and defaults                                                                                                                             |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/events/{event_id}/scoreboard`    | Optional `division_id` UUID                                                                                                                               |
| `/events/{event_id}/score-history` | Optional `division_id`, `limit` (unsigned byte, default 5, clamped to 1–50), `offset` (default 0)                                                         |
| `/events/{event_id}/writeups`      | Optional `state`: `draft`, `submitted`, `changes_requested`, `approved`, `published`                                                                      |
| `/notifications`                   | Optional `cursor` and `limit` (1–100, default 50)                                                                                                         |
| `/admin/announcements`             | Optional `limit` (1–250, default 50)                                                                                                                      |
| `/audit`                           | Optional `cursor`, `limit` (1–250), `event_id`, `actor_id`, `action`, `resource_type`, `occurred_after`, `occurred_before`. The time bounds are inclusive |
| `/realtime/sse`                    | `format=named` (default) or `format=message`                                                                                                              |

Use `next_cursor` from the preceding response. Keep the original filters in
place and treat the cursor as opaque.
