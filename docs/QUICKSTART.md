# Quick start

Run Kitsune on your machine and play through a one-challenge Jeopardy event.
You will use one browser session to organize the event and a second to register
and score as a player. The sample challenge uses a plain-text answer and needs
only the base stack.

To open a pre-seeded development event with existing teams and standings,
use `just start`. Continue below to practice first-run setup and build a
new event yourself. [Seeded development stack](REFERENCE.md#run-a-disposable-seeded-stack)

## Start Kitsune

From a Kitsune checkout, use Docker Engine with the Docker Compose plugin and
OpenSSL. Allow the first build to fetch its dependencies. The example binds the
web app to loopback port 3000 and PostgreSQL to loopback port 5432.

```sh
cd deploy/compose
umask 077
cp -n .env.example .env
openssl rand -hex 32
```

Set `POSTGRES_PASSWORD` in `.env` to the generated value. Then start the stack
and wait for the web proxy and API to report readiness.

```sh
docker compose config --quiet
docker compose up -d --build --wait
curl --fail --silent --show-error --retry 20 --retry-connrefused http://localhost:3000/ready
```

A ready response includes `"postgres":"ready"`. If startup fails, use
`docker compose ps` and `docker compose logs --tail=80 db api web`. Keep
`localhost` in the browser URL so it matches the configured origin. For a
public host or native install, use the deployment runbook. [Deploy and run Kitsune](DEPLOYMENT.md)

## Create the organizer and event

Open the setup screen and create your first organizer. Use **Practice CTF** as
the organization name, **practice** as the organization key, and an email
address such as `organizer@example.test`. Choose a password of 12 to 128
characters. Use the organization key when signing in or registering another
account. [Local setup](http://localhost:3000/setup)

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
`docker compose down` from `deploy/compose`. [Organize an event](ORGANIZERS.md)
