# Use the Kitsune API

Integrations can read standings, receive realtime changes, and call scoped
organizer or player operations. Use the competition's web origin. The deployed
frontend proxies API, OAuth, health, and readiness routes to the API server.
Open `/api/docs` on your installation for interactive Swagger UI or fetch
`/api/openapi.json` for OpenAPI 3.1. The checked-in schema includes request
bodies, response types, parameters, and status codes.

- [Use Swagger UI](/api/docs)
- [Search all endpoints](API_ENDPOINTS.md)
- [Look up schemas](API_SCHEMAS.md)
- [Request fields and accepted values](API_OPTIONS.md)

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

On a write, send `Content-Type: application/json` and
`X-CSRF-Token: <session.csrf_token>`. The following walkthrough shows how.

## Create and open a practice event through the API

Use a signed-in organizer on a practice installation. Run these examples
in the browser console on the Kitsune origin. The helper keeps the request
on the same origin, supplies the CSRF token on writes, and reports any
failed response.

```js
const session = await fetch('/api/v1/auth/session').then((response) => {
  if (!response.ok) throw new Error('Sign in to Kitsune first');
  return response.json();
});

async function kitsuneJson(path, method = 'GET', body) {
  const headers = new Headers();
  if (method !== 'GET') {
    headers.set('X-CSRF-Token', session.csrf_token);
  }
  if (body !== undefined) {
    headers.set('Content-Type', 'application/json');
  }
  const response = await fetch(`/api/v1${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body)
  });
  if (!response.ok) throw new Error(`${response.status}: ${await response.text()}`);
  return response.status === 204 ? undefined : response.json();
}
```

Create a draft with `event_manage` and save the returned ID. A second
run needs a different event slug.

```js
const event = await kitsuneJson('/events', 'POST', {
  name: 'Lantern API practice',
  slug: 'lantern-api-practice',
  description: 'One example challenge for testing the API.',
  state: 'draft',
  participation: 'individual',
  modes: ['jeopardy']
});

console.info('Event ID', event.id);
```

With `challenge_manage`, add a published 100-point text challenge and then
open the event. The sample answer is safe to publish in a practice prompt.
Store competition answers only in their verification rules.

```js
const challenge = await kitsuneJson(`/events/${event.id}/challenges`, 'POST', {
  name: 'Lantern word',
  category: 'Warmup',
  description: 'Enter the practice answer kitsune{lantern}.',
  kind: { type: 'static_flag' },
  state: 'published',
  scoring: { kind: 'static', points: 100 },
  visibility: { division_ids: [], prerequisites: [] },
  tags: ['practice'],
  writeups_enabled: false,
  position: 1,
  answers: [{ kind: 'exact', value: 'kitsune{lantern}', case_insensitive: false }],
  hints: [],
  survey: []
});

await kitsuneJson(`/events/${event.id}/state`, 'PATCH', { state: 'live' });
console.info('Challenge ID', challenge.id);
```

Sign in as a separate player, run the helper in that player's session, and
use the event and challenge IDs from the organizer console.

```js
const eventId = '<event UUID>';
const challengeId = '<challenge UUID>';
const eventPath = `/events/${eventId}`;
await kitsuneJson(`${eventPath}/registration`, 'PUT', {});

const attempt = {
  idempotency_key: crypto.randomUUID(),
  answer: 'kitsune{lantern}'
};
const attemptPath = `${eventPath}/challenges/${challengeId}/submissions`;
const receipt = await kitsuneJson(attemptPath, 'POST', attempt);
console.info(receipt.outcome, receipt.awarded_points);

const retry = await kitsuneJson(attemptPath, 'POST', attempt);
console.info(retry.id === receipt.id, retry.replayed);
```

For the first solve on a new event, expect `correct`, 150 points, and
the same receipt ID on retry. Read the board through
`GET /api/v1/events/{event_id}/scoreboard` to check the entrant's total.
[Submission request fields](API_OPTIONS.md#teams-submissions-and-participant-work)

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
`event_id` and action `event.state.change`. Use an organization-wide token
with `audit_read`.

```sh
audit_page() {
  curl --fail-with-body --silent --show-error \
    --header "Authorization: Bearer $KITSUNE_TOKEN" \
    --get "$base_url/api/v1/audit" \
    --data-urlencode "event_id=$event_id" \
    --data-urlencode 'action=event.state.change' \
    --data-urlencode 'limit=25' "$@"
}

page=$(audit_page)
printf '%s\n' "$page" | jq '.entries[] | {action, occurred_at, resource_id}'
cursor=$(printf '%s\n' "$page" | jq -r '.next_cursor // empty')
if [ -n "$cursor" ]; then
  audit_page --data-urlencode "cursor=$cursor"
fi
```

Ranked score history uses explicit `offset` and `limit`.

## Where to look up a route

The [endpoint reference](API_ENDPOINTS.md) is generated from the
release's OpenAPI document. It lists parameters, request bodies, and response
statuses for each operation. Follow its schema links for fields and tagged
alternatives. Use [Swagger](/api/docs) when you need to inspect or try an
individual request on the running instance.
