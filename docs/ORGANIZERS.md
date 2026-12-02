# Organize a Kitsune event

Use **Admin** to prepare the competition, direct live play, and review its
results. Most event workspaces follow the event selected in the header.
Check that selection before publishing a challenge, changing visibility,
or reviewing a submission.

## Create the event and its entrant groups

In **Admin → Events**, choose **Create event** and enter a display name,
a stable event key, and a Markdown description for the overview. Choose
an initial state, at least one mode, and a participation policy.
**Individual** uses user scores, **Team** uses team scores, and
**Individual or team** supports both entrant types. For team participation,
set a size limit appropriate for the competition.

For example, create **Lantern Invitational** with the key
`lantern-invitational`, **Team** participation, a size limit of 4, and
**Jeopardy** as the mode. Enter the opening and closing times in the
operator browser's time zone. Set the state to **Scheduled** so entrants
can find the event and register. Use **Live** to open play within that
time window. **Edit event** stores a browser-local draft. Use the live
workspace for persisted state and scoreboard changes.

Divisions classify entrants and can also gate challenge visibility.
Create **Novice** with position 0 and **Open** with position 1 to control
their order. Brackets capture tournament placement and a number of
advancement slots. For example, set **Qualifier A** to two slots and use
the resulting placements to plan your next round. Creators can edit or
delete divisions and brackets from the event classification controls.
Individual entrants and team members pick their available placement when
they register. Verify any division-targeted challenges with an account in
that division. [Author challenges](CHALLENGES.md#control-visibility)

## Run live play

**Admin → Live** shows the selected event, its schedule and state, and
API liveness and database readiness. Use **Change state** to apply a
selected state. A practical progression is **Draft**, **Scheduled**,
**Live**, **Ended**, then **Archived**. **Paused** suspends gameplay and
**Live** resumes it. Submissions require **Live** and an open schedule.
The organization event list can include draft and archived records. Set
the challenge's own state and release window to control when players can
read its prompt.

Use **Freeze scoreboard** to preserve the last public snapshot while
scoring continues. Organizers with scoreboard management permission can
see current standings. **Hide scoreboard** conceals the entire public
board. For example, freeze 15 minutes before close, have a player test
what they can see, and unfreeze once the final scores are ready. End the
event when submissions should stop and export the final board for your
records. [Deploy and run a competition](DEPLOYMENT.md#run-and-close-the-competition)

## Announce changes

Open **Admin → Announcements** and choose **Publish announcement**.
Enter a title and message, then select the organization or a specific
event as the audience. Set **Standard**, **Important**, or **Urgent**
priority, and add an optional destination or expiry time. For example,
publish **Round extended by 10 minutes** as **Important** to the
Lantern Invitational, link to **Challenges**, and set expiry after the
round. Publishing delivers the notice to the in-app feed. Use **Retract**
to remove a mistaken notice from the active feed. The announcement remains
in organizer history with its retraction status.

## Review submissions, writeups, and surveys

**Admin → Submissions** reads submission records from the audit stream.
Filter by result or competitor and search the loaded records. Expand a
row for context and use pagination to inspect earlier entries. Use this
view to investigate an attempt and move to **Reviews** when a manual
decision is required.

In **Admin → Reviews**, open a pending manual submission and read the
submitted answer. Accept valid evidence to record the solve or reject it
with context in the reviewer note. For example, accept a response that
identifies the contradictory line and explains the discrepancy. A rejection
counts toward an applicable incorrect-attempt limit.

Under **Writeups**, open a submitted draft and either approve it or
request changes with feedback. For example, ask the entrant to add the
reasoning between two steps. Once the revised submission is approved,
use **Publish** to advance it to the published state. Under **Surveys**,
select a challenge and inspect aggregate counts and question summaries.
Use them to find questions that players consistently rated as difficult
or unclear.

## Correct a team roster

**Admin → Teams** lists teams and members. Use a **Transfer member**
action when moving one player. Choose the destination and, if moving the
source captain, choose a replacement from the remaining members. A
transfer leaves historical scores with their original teams.

Use **Merge** to combine duplicate team records. Identify the surviving
team before confirming. Merge reassigns the source roster and historical
ownership to the survivor. The server checks registered event size limits
and resolves collisions in related records. For example, transfer one
accidentally assigned player from **Paper Lanterns** to **Night Owls**.
Merge only when **Paper Lanterns** and its duplicate represent the same
team and their history belongs together.

## Manage accounts and permissions

**Admin → Access** lets staff with the appropriate permissions create
accounts, update display names and custom field data, change verification
status, disable or re-enable accounts, and manage roles and grants.
Use a named account for each staff member. The platform protects the
current account and requires an active platform manager.

A role bundles permission keys. A grant assigns a role to a user at
organization, event, team, or combined event-and-team scope. For example, create **Lantern author**
with `event_read`, `challenge_read`, and `challenge_manage`, then grant
it for the Lantern Invitational. Give manual reviewers
`submission_manage` and auditors `audit_read` alongside the read
permissions their workflow needs. Event lifecycle and scoreboard controls
use `event_manage` and `scoreboard_manage` respectively. A role can
be edited or removed subject to grant and platform authority constraints.
Revoke the grant when the assignment ends. Test the resulting access
from the staff member's account. Grant only the scope needed for each
endpoint. Browser navigation uses the organization-level session
permissions, while event API routes can also evaluate event grants.

In **Admin → Audit**, filter the immutable history by action, actor, event,
or resource type. Expand an entry for safe metadata and its correlation ID,
then use that ID to connect related effects. For example, filter by
`team.merge` after correcting a roster. Use **Load more** to continue
through the history. The API additionally supports timestamps on the
audit query. [API endpoint reference](API_ENDPOINTS.md)

## Configure identity and presentation

In **Admin → Settings → Identity providers**, add an OIDC issuer or
SAML IdP if external sign-in is enabled. For OIDC, use the provider key,
login label, issuer URL, and client credentials, then register the shown
callback with your IdP. For example, provider key `campus` for organization
`lantern` uses
`https://ctf.example.org/api/v1/auth/oidc/lantern/campus/callback`
on that installation.

For SAML, supply the IdP metadata URL or XML, configure signed plaintext
assertions, and map its email and display name attributes. Register the
service-provider metadata and ACS address shown in Kitsune with your IdP.
You can pin a certificate to verify signed metadata. For either protocol,
test new-user sign-in and any enabled verified-email linking on the public
competition origin.
[External sign-in](DEPLOYMENT.md#configure-staff-and-optional-features)

Under **OAuth clients**, create a named machine client and restrict its
permissions and event access. Copy the one-time secret, and revoke
the client when the integration is retired. For example, grant a reporting
client only `scoreboard_read` for the Lantern Invitational.
[OAuth client credentials](API.md#use-oauth-client-credentials)

**Presentation** lets you draft an event name and schedule, social-sharing
metadata, favicon, light and dark logos, event-home content, and sponsor
entries. **Save draft** stores them in the current browser. These fields
are useful for preparing an event's visual assets and copy.

## Try automation drafts

**Admin → Automation** builds a local sequence of trigger, condition,
and action nodes. Add a **Trigger** with `challenge.solved` as its typed
value, a **Condition** with `solved`, and an **Action** labeled
**Notify staff** with the typed value `notify.staff`. Use
`challenge.solved` as the dry-run event. The browser trace shows the
trigger matched, the substring condition passed, and the action was
simulated. Try `score.changed` to see the steps skipped. Use **Review JSON**
to inspect the draft graph. The Rust automation library exposes graph
validation and execution primitives.
[Runtime and developer reference](REFERENCE.md#extensions-and-mode-engines)
