# Quick start

Run Kitsune on your machine and play through a one-challenge Jeopardy event.
You will use one browser session to organize the event and a second to register
and score as a player. The sample challenge uses a plain-text answer and needs
only the base stack.

## Start a practice instance

Install the release binary and Docker Compose as described in
[Install the release CLI](DEPLOYMENT.md#install-the-release-cli). Choose
a new directory for the practice event.

```sh
kit init ./practice-ctf --yes --profile lean --port 3000
kit up --directory ./practice-ctf
kit doctor --directory ./practice-ctf
```

`kit init` pulls the release images and writes the instance files.
`kit doctor` reports whether the instance is ready and whether it still
needs an administrator. If startup fails, inspect
`kit status --directory ./practice-ctf` and
`kit logs --directory ./practice-ctf --tail 80`.

## Create the organizer and event

Create a password in your password manager using 12 to 128 characters.
In Bash, enter it with a silent prompt and pass it to `kit` on standard input.

```bash
read -r -s -p 'Practice organizer password: ' practice_password
printf '\n'
printf '%s\n' "$practice_password" | kit admin create --directory ./practice-ctf \
  --organization-name 'Practice CTF' --organization-slug practice \
  --display-name 'Practice Organizer' --email organizer@example.test
unset practice_password
```

Open [the local sign-in page](http://localhost:3000/login) and enter
`practice` as the organization key. Use `localhost` in the browser URL so
it matches the configured origin.

In **Admin → Events**, choose **Create event**. Enter **Practice Jeopardy** for
the event name, `practice-jeopardy` for the event key, and `A one-challenge
practice round.` for the description. Choose **Individual** participation,
**Draft** as the initial state, and **Jeopardy** as the only mode. Leave
**Starts** and **Ends** empty for this untimed exercise. Creating the event also
selects it for administration.

## Publish a challenge

Open **Admin → Challenges** and choose **Create challenge**. Use the following
fields and leave the optional settings at their defaults.

| Editor section       | Example                                                                                                                       |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Basics               | Name **First flag**, category **Warmup**, description `Submit the practice flag: kitsune{hello}`, initial state **Published** |
| Behavior and answers | **Static flag** with one **Exact answer** of `kitsune{hello}`                                                                 |
| Scoring              | **Static** with **100** points                                                                                                |
| Visibility           | Leave both dates empty and select no divisions or prerequisites                                                               |

Open **Review**, check the request, then choose **Create challenge**. The flag
appears in the description on purpose for this exercise. For a competition,
publish the prompt and enter the private answer only in its verification
rule. [Author challenges](CHALLENGES.md)

Now open **Admin → Live**, choose **Live** in the state control and apply
**Change state**. The challenge is published and the event can accept play.

## Register and play

1. Open a private browser window. Visit the registration screen, enter
   `practice` as the organization, and create a new account, for example
   `player@example.test`. On the base stack, registration can be exercised
   without an SMTP relay. Sign in as the player. [Local registration](http://localhost:3000/register)
2. Select **Practice Jeopardy** in the event selector if needed. Open **Team**
   and choose **Register** in **Registration**. An individual entrant
   can use this panel without creating a team.
3. Open **Challenges**, select **First flag**, enter `kitsune{hello}`, and
   submit it. The challenge should show as solved. The first solver receives
   100 challenge points and the default 50-point first-blood bonus.
4. Open **Scoreboard**. Confirm your player name, one solve, and 150 points.
   Keep the player view open and return to the organizer window to try the
   scoreboard controls. [Play an event](PLAYERS.md)

## Close the practice event

In **Admin → Live**, enable **Freeze scoreboard** and compare the player
view. Turn it off to reveal the latest standings. Change the event state to
**Ended** and capture the final scoreboard if you want a record. To stop the
local processes and retain the database and installation secrets, run
`kit down --directory ./practice-ctf`. [Organize an event](ORGANIZERS.md)
