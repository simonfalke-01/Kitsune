# Author Jeopardy challenges

Select the event in **Admin → Challenges**, then choose **Create challenge**.
The editor starts with board placement and ends with a validation review.
Create the challenge in a test event first when you need to verify its
visibility, answers, or scoring as a player.

## Set up the board entry

In **Basics**, enter a name, category, description, and position. Use
categories to give the board useful groupings and tags to make related
challenges searchable. The description supports Markdown, including links
and code blocks. Give players the prompt, expected answer format, and any
context needed to interpret it.

For example, put **Paper Trail** at position **20** in **Warmup**, add
the tags `text, beginner`, and explain that answers use the
`kitsune{...}` format. Put the answer in **Behavior and answers**. For a
small introductory challenge, leave the attempt limit blank or set it to
a value that gives a player room to correct a typo. Enable **Writeups**
when you want players to submit Markdown after solving.

The catalog displays persisted challenge summaries and the editor creates
new challenges. Choose the intended state and limits at creation. The
current API provides list and create for challenge records.

## Choose how answers are checked

| Challenge kind          | When to use it                                                                                                                                  |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **Static flag**         | Verify one or more exact or regular-expression rules against a text answer                                                                      |
| **Multiple choice**     | List the choices and mark one or more acceptable options. The player submits a single choice per attempt                                        |
| **Manual verification** | Collect a text answer or evidence for an organizer to accept or reject                                                                          |
| **File backed**         | Describe an artifact and use text verification. Supply a download link to organizer-controlled hosting in the prompt                            |
| **Remote service**      | Publish an organizer-hosted connection and verify an answer. For example, enter `https://challenge.example.org/`                                |
| **Dynamic instance**    | Declare an instance template and use per-entrant verification. The verification path expects a ready, unexpired instance issued to that entrant |
| **Plugin**              | Declare a plugin key, challenge kind, and JSON configuration for a verifier registered with the Component Model host                            |

An exact answer is trimmed and can be case-insensitive. Add a second exact
rule to accept an alternative spelling, or use an anchored expression for a
bounded family of answers. For example, the regular expression
`^kitsune\{color_(red|blue)\}$` accepts `kitsune{color_red}` and
`kitsune{color_blue}`. Test a near miss such as `kitsune{color_green}` and
confirm it is rejected. Exact answer values are digested for storage and
excluded from the player challenge response.

For a multiple-choice example, list **North**, **East**, **South**, and
**West** and mark **East** as accepted. For a manual exercise, ask entrants
to identify which line in a fictional dispatch contradicts the others and
to explain why in two sentences. Approving the evidence records a solve.
[Review manual submissions](ORGANIZERS.md#review-submissions-writeups-and-surveys)

The file picker keeps a metadata draft in this browser. Link an artifact
from the description for a player-facing download. The standard server
ships the verification and template seams for dynamic and plugin challenges.
Managed instance provisioning, plugin installation, and plugin scoring
have additional implementation milestones. [Feature availability](REFERENCE.md#feature-availability)

## Set scoring and attempt limits

**Static** gives each solve the same base points. For example, a 100-point
warmup awards 100 base points on every solve. The first accepted solve
can also earn a separate first-blood award. The default Jeopardy bonus
is 50 points.

**Dynamic** sets initial points, minimum points, and decay solves. The
value for a new solve falls quadratically as prior accepted solves
accumulate. For 500 initial points, a 100-point minimum, and 20 decay
solves, the first solve earns 500 base points, the eleventh earns 400,
and the twenty-first and later earns 100. Already awarded points stay
at their recorded values. **Plugin** exposes a scoring configuration
shape for a registered strategy.

The optional **Attempt limit** bounds incorrect answers by competitor for
the challenge. For team play, the limit belongs to the team entrant.
Server rate limits also apply. An identical API retry can reuse the same
submission idempotency key to recover its receipt.
[Submit an answer through the API](API.md#submit-an-answer)

## Add hints, surveys, and writeups

Give each hint a positive ID, Markdown content, and a point cost. Use
zero for a free hint. For **Paper Trail**, hint 1 could say “Read the
header first” at zero cost and hint 2 could say “The final line repeats
two words” for 25 points. Players see the cost before unlocking. A hint
unlocks once for the entrant, and a paid unlock creates one score
deduction.

Survey questions have stable keys, prompts, and optional inclusive
integer bounds. For example, make `difficulty` a required 1–5 rating
and add an optional `clarity` rating. The player answers after solving.
Organizers can inspect the aggregate response in **Reviews**.

Enable **Writeups** in **Basics** to accept a player-authored Markdown
account of the solve. The entrant can draft and submit it after solving.
Organizers can return it with feedback, approve it, and publish it after
approval.

## Control visibility

**Published** and **Scheduled** are the states eligible for player
visibility. **Draft**, **Testing**, **Hidden**, and **Archived** are
available to organizers in the catalog. Player access also depends
on the rules under **Visibility**. The event schedule and state separately
control when the player can submit.

**Visible from** is inclusive and **Visible until** is exclusive.
Fill in **Visible from** when you need a scheduled release. Choose
specific divisions to restrict the challenge, or leave the list empty
to make it eligible across divisions. Every selected prerequisite must
be solved by the entrant. For example, release **Paper Trail II** at
14:00 for the **Novice** division after entrants solve **Paper Trail**.
Confirm the time in the competition's time zone and try the sequence
from a Novice account.

## Review, create, and check as a player

Use **Review** to inspect validation issues, the intended points and
visibility, and the create-request JSON. It contains the submitted
answer rules. Use it privately. After **Create challenge**, test
the prompt and intended answer, one incorrect answer, any hint charge,
and the scoreboard from a separate participant account.

## Import challenges in the admin catalog

Open **Admin → Challenges** for the destination event and choose
**Import from Git**. The dialog shows the configured branch, the commit
being reviewed, and which challenge IDs are new, already imported, or
blocked. Click **Refresh preview** after updating the configured branch
or fixing a blocked entry. [Configure the Git source](CHALLENGE_RELEASES.md#configure-a-git-source)

Click **Import challenges** to add the new IDs as drafts. To make eligible
challenges player-visible on their manifest schedule, select **Publish
eligible challenges on import** before confirming. Managed workloads need a
verified release for the commit being imported. Plugin-scored challenges
stay drafts. After publishing a managed release, refresh the Git preview.
Drafts from the same commit show **Ready to publish**. Choose **Publish
drafts** when that is the only action, or enable publication when importing
new entries in the same review. To check the result, search the catalog
by name, category, or tag and filter by lifecycle state. Select a row to
inspect its Markdown prompt or open **Player preview**.
