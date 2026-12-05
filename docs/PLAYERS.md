# Play a Kitsune event

Create an account with the organizer's organization key, select the event,
and register for it. Once play opens, **Challenges** is where you submit
answers and **Scoreboard** shows how those solves count.

## Sign in and find your event

Visit **Register** on the competition site. Enter the organization key from
your organizer, your display name, and an email address and password. If the
site asks for email verification, follow the link sent to that address.
Use the same organization key when signing in or requesting password
recovery. An organizer may also provide an existing account.

The sign-in screen can offer a passkey or an external provider. For external
sign-in, enter the organization key and choose a provider listed for that
organization. For a password account with an enrolled authenticator, enter
the current code when prompted. A saved recovery code can substitute for one
authenticator code.

Use the event selector in the platform header to switch competitions.
**Overview** gives you the event description, progress by challenge category,
and nearby standings when available. The event status helps explain when
play is scheduled, live, paused, or over. The app follows your system theme
until you use the theme control to switch between light and dark.

## Join a roster and register

An account signs you into the organization. Registration enters you in the
selected event. Open **Team → Registration** and check the event in the
header first. An eligible first submission can also create an entry
automatically. Register explicitly to choose a division or bracket before
play.

| Event participation | How to enter                                                                                     |
| ------------------- | ------------------------------------------------------------------------------------------------ |
| Individual          | Register yourself. Your solves are credited to your user                                         |
| Team                | Create or join a team, then agree on who will register it. Your solves are credited to that team |
| Individual or team  | A player without a team enters individually. A player with a team registers the team entrant     |

To play as _Paper Lanterns_, for example, one player chooses **Create team**
on **Team** and shares the invite code privately with the other players.
Each teammate chooses **Join team** and enters the code. A user belongs to
one team per organization. The captain can replace the invite code, which
invalidates the previous code, remove a member, or transfer captaincy to
another roster member. A captain with teammates transfers captaincy before
leaving. If you're entering a team event, check its size limit before
finalizing the roster.

If the competition offers divisions or brackets, choose the placement your
organizer gave you when registering. For example, register Paper Lanterns in
**Novice** and **Qualifier A**, then use the **Novice** filter on the
scoreboard. Where changes are allowed, use **Save placement** or
**Withdraw** on the same panel. Withdrawal is available in **Draft** or
**Scheduled** state when the event is visible to your account. Placement
and withdrawal operate on the team entry in team play.

## Work through challenges

The challenge workspace groups available challenges by category. Use search
to narrow the list, or hide solved entries as your list grows. Select a
challenge to read its prompt, see your solve status, and find any available
hints or connection details. A challenge can appear when its release time
arrives, when all its prerequisites are solved, or when your registration
matches a targeted division.

Use the answer control provided by the challenge. Enter a flag for a text
challenge, select an option for multiple choice, or enter text evidence for
manual review. A correct answer records your solve and the points awarded.
An incorrect answer can consume one of the challenge's allowed attempts.
Manual evidence can be **Pending** until an organizer accepts or rejects
it. If a response is unclear after a network interruption, check the
challenge's solve state and your standings before sending another attempt.

The **Hints** tab shows the point cost before you unlock. A 25-point hint
charges your entrant once. If you're playing as a team, the team shares the
unlock and the charge. The unlocked content remains available to that
entrant. Free hints follow the same reveal flow at zero cost.

In a team event, teammate presence can show which available challenges
other members are viewing. It expires shortly after activity stops. A
personal solve can appear in the workspace while the public standings are
frozen. The visible solve summaries provide scoreboard-derived context
where that data is available.

Open **Solves** to see each recorded solve in order. Use **Load more solves**
for longer standings. Your placement appears in the list once that page is
loaded. During a freeze, solves recorded after the freeze stay out of the
public standings. If the organizer hides results, the standings and solve
count disappear from the challenge view. You can still see whether you solved
the challenge.

### Use a managed instance

In the challenge details, choose **Start instance** for an on-demand
workload. Kitsune shows **Waiting for capacity** while the request is queued
and **Starting** while the challenge host prepares it. Teammates share the
same instance. A shared challenge shows the organizer's instance when it
becomes ready.

When **Open challenge** appears, use it to open the ready instance in a new
browser tab. Your challenge details and flag draft stay in the current tab.
If browser access expires during an active lease, open the challenge again
from Kitsune.

For a local connection, open **Connect with kit** to copy the commands.
Use an event API token with `challenge_read` from the **API tokens** section
of your account. Save it in a private local file named `event-token.txt`, or
replace that filename in the copied command. Use the local address printed by
`kit` in your challenge client. Keep the terminal open while you connect.

The panel shows when a private instance expires. To end the lease early,
choose **Stop instance** and confirm. This closes access for everyone using
that lease and the challenge host removes its data. Your flag draft stays in
the challenge detail while instance status changes.

Press `?` in the challenge workspace for its current shortcuts. For
example, `/` focuses search, `X` toggles solved challenges, `D` opens
details, `S` opens solves, `H` opens hints, and `A` focuses the answer.
On desktop, `F` toggles focus mode for the selected challenge and
`Escape` returns to the list.

## Submit a survey or writeup

After a solve, a challenge may offer a short survey, a writeup, or both.
Fill in the survey fields shown for that challenge. For example, a
difficulty question might ask for an integer from 1 to 5. Follow the bounds
and required fields displayed in the form.

A writeup starts as a Markdown draft. Save it while you work, then submit
it for review. If the organizer requests changes, read the feedback, revise
the text, and resubmit. Approval and publication are separate organizer
actions. In a team event, post-solve work belongs to the team competitor.
[Review participant work](ORGANIZERS.md#review-submissions-writeups-and-surveys)

## Read or export standings

**Scoreboard** shows rank, points, solve counts, and solve markers for the
selected event. Search for a player or team, filter by division where
available, or sort the displayed results. Rankings use score first and the
earliest time reaching the final score to break ties. First-, second-, and
third-solve markers describe solve order. The first accepted solve can
also earn a first-blood bonus.

The score history shows changes over time. The solve matrix shows which
challenges each listed entrant solved. Open a player or team name to see
its event profile, including visible solve history, standing, and available
roster or participation details. Profile views follow event visibility and
scoreboard concealment rules.

A frozen scoreboard can keep showing standings from before the freeze
while submissions continue. A hidden scoreboard has no public standings.
Use **Export image** when available to choose a top-competitor count,
PNG, JPEG, or WebP, and a rendering scale. Preview the image and choose
whether to include the graph, solve matrix, and event header before
downloading. For example, export a 2× PNG of the top 10 finishers.

## Read announcements

The notification bell opens your in-app feed. The unread count updates as
announcements arrive and as you mark entries read. Use **Mark all read**
to clear the inbox count, or mark individual items read. Open an
announcement's destination when it has one, and load more when you
need earlier entries.
An announcement can be scoped to your event or sent across the organization.
Expired or retracted notices are removed from the active feed.

## Secure your account

Open `/scoreboard/account` on the competition site to manage account security.

- **Passkeys.** Choose **Add passkey**, give it a recognizable label, and
  complete your browser's prompt. For example, call it `Laptop security key`.
  Sign in with **Passkey** on that competition origin and remove keys you
  no longer control.
- **Authenticator.** Start setup, import the displayed secret or provisioning
  URI into your authenticator, and confirm with the current code. Store the
  one-time recovery codes somewhere you can reach if you lose the device.
- **Sessions.** Check the session marked **Current**, last activity, and
  expiry. Revoke an unfamiliar or retired session from the list.
- **API tokens.** Give the token a name, select permissions and a lifetime,
  and copy the credential when it is revealed. A read-only standings script
  can use a token with `scoreboard_read`. Revoke credentials you no longer
  use. The API also supports restricting a token to an event allow-list.
  [Use the API](API.md#authenticate-a-script)

For password recovery, use **Recover** on the sign-in screen and follow
the message sent to your mailbox when recovery mail is enabled. The request
screen uses a generic acknowledgement. If no message arrives, check the
organization key and ask the event organizer about the site's recovery
options.
