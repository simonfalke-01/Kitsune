# Use the Kitsune API

Integrations can read standings, receive realtime changes, and call scoped
organizer or player operations. Use the competition's web origin. The deployed
frontend proxies API, OAuth, health, and readiness routes to the API server.
Open `/api/docs` on your installation for interactive Swagger UI or fetch
`/api/openapi.json` for OpenAPI 3.1. The checked-in schema includes request
bodies, response types, parameters, and status codes.
[Request fields and accepted values](API_OPTIONS.md) · [OpenAPI schema](../web/openapi.json)

## Authenticate a script

Create a personal API token under **Account security**. Name it for the
integration, choose its permission scopes, and set an expiry. For example,
use `scoreboard_read` for a script that fetches rankings. Copy the PASETO
credential when it is revealed. Its default lifetime is 30 days, with a
maximum of 365. The token's scope and the account's current permissions both
apply. Tokens can be revoked from the same screen.

For an event-scoped credential, supply `event_ids` when creating the token
through the API. A nonempty allow-list permits calls whose path names an
allowed event. Use an organization-scoped credential for organization-wide
routes such as `GET /api/v1/events`, or obtain the event UUID from an
organizer beforehand.

The examples assume `curl` and `jq`. Set `KITSUNE_TOKEN` from your
credential store and replace the example event UUID with the ID you want.

```sh
base_url=https://ctf.example.org
event_id=018f42ca-7e30-7fc1-a67d-abcd12345678

curl --fail-with-body --silent --show-error \
  --header "Authorization: Bearer $KITSUNE_TOKEN" \
  "$base_url/api/v1/events/$event_id/scoreboard" |
  jq '{hidden, frozen, standings: [.rows[] | {rank, name, score, solves}]}'
```

The response contains public ranks and scores under the caller's visibility
rules. Use `?division_id=<uuid>` to restrict the request to a division.
The companion `score-history` endpoint accepts `division_id`, `limit`,
and `offset` for a window of competitors. A hidden or frozen board also
applies its concealment rules to history and competitor profiles.

## Use OAuth client credentials

An organizer with identity management permission can create a confidential
client in **Admin → Settings → OAuth clients**. Give it only the
permissions and event IDs required by its workload. For example, create
**Lantern standings exporter** with `scoreboard_read` and the Lantern
Invitational UUID. Use HTTP Basic authentication at `POST /oauth/token`
with a form-encoded request. The returned bearer token lasts 900 seconds.
Set the client ID and one-time secret as environment variables from your
credential store.

```sh
access_token=$(
  curl --fail-with-body --silent --show-error \
    --user "$KITSUNE_CLIENT_ID:$KITSUNE_CLIENT_SECRET" \
    --data-urlencode 'grant_type=client_credentials' \
    --data-urlencode 'scope=scoreboard_read' \
    "$base_url/oauth/token" |
    jq --exit-status --raw-output '.access_token'
)

curl --fail-with-body --silent --show-error \
  --header "Authorization: Bearer $access_token" \
  "$base_url/api/v1/events/$event_id/score-history?limit=3"
```

When provided, `scope` is a space-separated subset of the scopes granted
to the client. The endpoint defaults to the client's registered scopes.
Exchange again after expiry. Revoking the client also prevents use of its
issued access tokens.

## Use browser sessions

The browser signs in with the organization key, email, and password, or
through an enabled passkey or external provider. `GET /api/v1/auth/session`
returns the active identity, permissions, and `csrf_token`. Supply the
session cookie and that `X-CSRF-Token` value on authenticated writes that
require CSRF proof. Bearer-authenticated resource operations use the token
instead. Creating or revoking account credentials requires an interactive
session where the endpoint specifies it.

For example, from the developer console of your signed-in organizer
session on a practice installation, fetch the current identity and list
events using the same origin.

```js
const sessionResponse = await fetch('/api/v1/auth/session');
if (!sessionResponse.ok) throw new Error('Sign in to Kitsune first');
const session = await sessionResponse.json();
console.info('Signed in as', session.user.display_name);

const response = await fetch('/api/v1/events');
if (!response.ok) throw new Error(`Event list failed (${response.status})`);
console.table((await response.json()).map(({ id, slug, state }) => ({ id, slug, state })));
```

On a write such as `PATCH /api/v1/events/{event_id}/state`, send
`Content-Type: application/json` and `X-CSRF-Token: <session.csrf_token>`
with a body such as `{"state":"paused"}`. The actor also needs
`event_manage` for that event.

## Submit an answer

Use the event and challenge UUIDs with a credential that has
`submission_create` and belongs to an eligible entrant. An eligible
first submission can create an event registration automatically.
Generate a UUID once for each intended attempt. Save it with the answer
until you have a receipt. Reuse it with an identical request after a
transport failure. The server returns the previous receipt with
`replayed: true` when replaying a recorded attempt.

The following payload submits the sample answer from the quick start.
Use a fresh UUID for a different intended attempt.

```http
POST /api/v1/events/{event_id}/challenges/{challenge_id}/submissions
Authorization: Bearer <player token>
Content-Type: application/json

{
  "idempotency_key": "674c45a3-e935-4178-9f87-d26f49e8ef31",
  "answer": "kitsune{hello}"
}
```

A receipt identifies the challenge and outcome, including `correct`,
`incorrect`, or `pending`, and includes awarded points, the first-blood
marker, and any remaining failed attempts. Manual approval and rejection
use the organizer review endpoint. Hint unlocks are also retry-safe and
report the charge applied by the request.

## Consume realtime changes

Connect to `/api/v1/realtime/ws` for WebSockets or
`/api/v1/realtime/sse` for Server-Sent Events. Both require an authenticated
actor with `event_read`. A browser WebSocket handshake uses the configured
public origin. Use `?format=message` for an SSE stream that routes all
envelopes through one `message` handler. The default sends named events
using dotted domain event keys.

```js
const stream = new EventSource('/api/v1/realtime/sse?format=message');
stream.onmessage = ({ data }) => {
  const envelope = JSON.parse(data);
  if (envelope.event.type === 'score_changed') {
    console.info('Refresh standings for', envelope.event_id);
  }
};
// Call stream.close() when the subscription is no longer needed.
```

Each JSON envelope includes an `id`, `schema_version`, organization and
event context, occurrence time, a correlation ID, and the typed `event`
payload. The stream filters by tenant, permissions, and event or actor
visibility. Refresh the corresponding REST projection on change and after
reconnect. Presence uses its own short-lived resource.
[Event envelope and domain events](../crates/kitsune-core/src/events.rs)

## Handle errors and pagination

Kitsune API domain errors use `code` and `message`. Check the HTTP status
and use the code for branching. For example, resolve an expired credential
after `401 unauthorized`, check scope or CSRF proof after `403`, correct
the request after `422 validation`, and back off after `429 rate_limited`.
A conflicting lifecycle operation can return `409 conflict`. OAuth token
errors use `error` and `error_description`.

Audit and notification feeds return an opaque `next_cursor`. Send it
unchanged as the next request's `cursor`, keeping the other filters
consistent. For example, request the first 25 audit records for an
`event_id` and `action=team.merge`, then follow the next cursor if
present. Ranked score history uses explicit `offset` and `limit`.

## Resource index

Paths in this table are relative to `/api/v1` except in the last row.
See each operation in OpenAPI for its exact schema and status
codes. `{event_id}`, `{challenge_id}`, and record placeholders stand for
returned resource IDs.

| Resource                        | Operations                                                                                                                                                                                                                                |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First-run setup                 | `GET /setup` checks setup status. `POST /setup` creates the initial organization and administrator                                                                                                                                        |
| Local identity                  | `POST /auth/register`, `/auth/login`, `/auth/logout`, `/auth/email/verify`, `/auth/recovery`, and `/auth/recovery/complete`                                                                                                               |
| Sessions and TOTP               | `GET /auth/session` or `GET /auth/sessions`. `DELETE /auth/sessions/{session_id}`. `POST /auth/mfa/totp/start` and `/auth/mfa/totp/confirm`                                                                                               |
| Passkeys                        | `GET /auth/passkeys`, `DELETE /auth/passkeys/{credential_id}`, and `POST` to `/auth/passkeys/register/start`, `/auth/passkeys/register/finish`, `/auth/passkeys/login/start`, or `/auth/passkeys/login/finish`                            |
| API tokens and OAuth clients    | `GET` or `POST /auth/tokens` and `/auth/oauth-clients`. `DELETE /auth/tokens/{token_id}` or `/auth/oauth-clients/{client_id}`                                                                                                             |
| OIDC providers and sign-in      | `GET` or `POST /auth/oidc/providers`, `PUT /auth/oidc/providers/{provider_id}`, `GET /auth/oidc/providers/public`, and `GET` to `/auth/oidc/{organization}/{provider_key}/start` or `/callback` under that provider                       |
| SAML providers and sign-in      | `GET` or `POST /auth/saml/providers`, `PUT /auth/saml/providers/{provider_id}`, `GET /auth/saml/providers/public`, `GET` to `/auth/saml/{organization}/{provider_key}/start` or `/metadata` under that provider, and `POST` to its `/acs` |
| Accounts, roles, and grants     | `GET` or `POST /admin/users`, `/admin/roles`, and `/admin/role-grants`. `PATCH /admin/users/{user_id}`, `PUT` or `DELETE /admin/roles/{role_id}`, `DELETE /admin/role-grants/{grant_id}`, and `GET /admin/permissions`                    |
| Events and classification       | `GET` or `POST /events`. Under `/events/{event_id}`, `PATCH /state`, `GET` or `POST` to `/divisions` and `/brackets`, and `PATCH` or `DELETE` on an individual division or bracket                                                        |
| Teams                           | `GET` or `POST /teams`, `POST /teams/join`. Under `/teams/{team_id}`, `POST /captain` or `/invite`, and `DELETE /members/{user_id}` or `/membership`                                                                                      |
| Organizer teams                 | `GET /admin/teams`, `POST /admin/teams/{source_team_id}/members/{user_id}/transfer`, and `POST /admin/teams/{source_team_id}/merge`                                                                                                       |
| Registration                    | `GET`, `PUT`, or `DELETE /events/{event_id}/registration`                                                                                                                                                                                 |
| Challenge catalog and presence  | `GET` or `POST /events/{event_id}/challenges`. `GET` or `PUT /events/{event_id}/challenge-presence`                                                                                                                                       |
| Git challenge import            | `GET /events/{event_id}/challenge-import` previews a configured Git branch. `POST` to the same path imports the reviewed commit. [Request fields](API_OPTIONS.md#import-challenges-from-git)                                              |
| Git push validation             | `POST /events/{event_id}/challenge-source/webhook` queues a signed GitHub push. `GET /events/{event_id}/challenge-source/syncs` lists recent results for authors with `challenge_manage`. [Git webhook setup](CHALLENGE_RELEASES.md#queue-validation-from-a-github-push) |
| Attempts and hints              | Under `/events/{event_id}/challenges/{challenge_id}`, `POST /submissions`, `GET /hints`, `POST /hints/{hint_id}/unlock`                                                                                                                   |
| Manual verification             | `GET /events/{event_id}/manual-reviews` and `PATCH /events/{event_id}/manual-reviews/{submission_id}`                                                                                                                                     |
| Writeups and surveys            | Under `/events/{event_id}/challenges/{challenge_id}`, `GET` or `PUT /writeup`, `POST /survey`, and `GET /survey-summary`. List and review through `GET /events/{event_id}/writeups` and `PATCH /events/{event_id}/writeups/{writeup_id}`  |
| Standings and profiles          | Under `/events/{event_id}`, `GET /scoreboard`, `/score-history`, and `/competitors/{competitor_kind}/{competitor_id}`. `PATCH /scoreboard-controls` sets the freeze and hide flags                                                        |
| Notifications and announcements | `GET /notifications`, `POST /notifications/{notification_id}/read`, `GET` or `POST /admin/announcements`, and `DELETE /admin/announcements/{notification_id}`                                                                             |
| Audit and realtime              | `GET /audit`, `GET /realtime/sse`, and WebSocket upgrade at `GET /realtime/ws`                                                                                                                                                            |
| Paths outside the versioned API | `GET /health`, `GET /ready`, `POST /oauth/token`, `GET /api/docs`, and `GET /api/openapi.json`                                                                                                                                            |
