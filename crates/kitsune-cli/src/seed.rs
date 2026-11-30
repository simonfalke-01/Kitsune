//! Deterministic local-development seed for the Foxden organization.
//!
//! `kit seed` is a **local development only** command. Every seeded account
//! uses the fixed dev password `correct-horse-battery`; never point it at a
//! database that holds real data. The seed is idempotent: existing rows are
//! detected and updated in place with fixed uuidv5 identifiers and fixed
//! timestamps, and the seed event's solve ledger is replayed only when it no
//! longer matches the deterministic solve plan.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};
use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{PasswordHasher, SaltString},
};
use chrono::{DateTime, Duration, TimeZone, Utc};
use kitsune_core::{
    challenge::{AnswerRule, ChallengeKind, VisibilityRule},
    identity::{ChallengeId, EventId, OrganizationId, TeamId, UserId},
    scoring::ScoringRule,
};
use kitsune_db::{
    PostgresStore,
    auth::normalize_email,
    resources::{NewChallenge, NewEvent, ResourceRepository},
    submissions::{NewSubmission, SubmissionRepository},
    teams::TeamRepository,
};
use secrecy::SecretString;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// Organization slug created (or reused) by the seed.
const ORG_SLUG: &str = "foxden";
/// Organization display name.
const ORG_NAME: &str = "Foxden";
/// Fixed event slug.
const EVENT_SLUG: &str = "foxden-invitational";
/// Fixed event id, matching `scripts/dev/seed_foxden_solves.py`.
const EVENT_UUID: &str = "01a22b6e-4d04-75a3-a151-1231df2e9878";
/// Fixed dev-only password shared by every seeded account.
pub const DEV_PASSWORD: &str = "correct-horse-battery";
/// Owner account email.
const OWNER_EMAIL: &str = "owner@kitsune.test";

/// Minutes after midnight UTC for the 2026-11-30 event window.
const EVENT_START_MINUTES: i64 = 6 * 60;
const EVENT_END_MINUTES: i64 = 17 * 60 + 30;

/// Permissions granted to the seeded owner, mirroring first-run setup.
const SUPER_ADMIN_PERMISSIONS: [&str; 18] = [
    "event_read",
    "event_manage",
    "challenge_read",
    "challenge_manage",
    "submission_create",
    "submission_manage",
    "scoreboard_read",
    "scoreboard_manage",
    "team_create",
    "team_join",
    "team_captain",
    "team_manage",
    "identity_manage",
    "instance_manage",
    "automation_manage",
    "plugin_manage",
    "audit_read",
    "platform_manage",
];

/// Permissions granted to every seeded player, mirroring local registration.
const PLAYER_PERMISSIONS: [&str; 7] = [
    "event_read",
    "challenge_read",
    "submission_create",
    "scoreboard_read",
    "team_create",
    "team_join",
    "team_captain",
];

/// One deterministic challenge from the reference seed script.
struct ChallengeSeed {
    name: &'static str,
    category: &'static str,
    points: i64,
    flag: &'static str,
    description: &'static str,
}

/// The twelve Foxden Invitational challenges (name, category, points, flag, description).
const CHALLENGES: [ChallengeSeed; 12] = [
    ChallengeSeed {
        name: "Read the Rules",
        category: "Welcome",
        points: 50,
        flag: "flag{welcome-to-foxden}",
        description: "Read the competition rules and submit the flag they reveal.",
    },
    ChallengeSeed {
        name: "Cookie Jar",
        category: "Web",
        points: 150,
        flag: "flag{signed-cookie-jar}",
        description: "One signed cookie carries more authority than the application intended.",
    },
    ChallengeSeed {
        name: "Origin Story",
        category: "Web",
        points: 200,
        flag: "flag{origin-trust-boundary}",
        description: "Follow an origin trust boundary that was never meant to reach the public edge.",
    },
    ChallengeSeed {
        name: "Host Header",
        category: "Web",
        points: 300,
        flag: "flag{trusted-upstream-host}",
        description: "A trusted upstream forwards the one hostname it should have rejected.",
    },
    ChallengeSeed {
        name: "Small Change",
        category: "Pwn",
        points: 300,
        flag: "flag{allocator-small-change}",
        description: "A tiny allocator change leaves one useful primitive behind.",
    },
    ChallengeSeed {
        name: "After Hours",
        category: "Pwn",
        points: 500,
        flag: "flag{nightly-maintenance-pointer}",
        description: "The nightly maintenance process accepts one pointer it should never trust.",
    },
    ChallengeSeed {
        name: "Fox Cipher",
        category: "Crypto",
        points: 350,
        flag: "flag{reused-stream-state}",
        description: "Recover a message from a stream that reuses more state than it admits.",
    },
    ChallengeSeed {
        name: "Prime Suspect",
        category: "Crypto",
        points: 400,
        flag: "flag{convenient-prime-factor}",
        description: "A convenient prime generation shortcut leaves a factor within reach.",
    },
    ChallengeSeed {
        name: "Packet Postcard",
        category: "Forensics",
        points: 250,
        flag: "flag{scattered-capture-message}",
        description: "Reassemble a short message scattered across an otherwise ordinary capture.",
    },
    ChallengeSeed {
        name: "Cold Storage",
        category: "Forensics",
        points: 400,
        flag: "flag{damaged-container-handoff}",
        description: "Recover the last clean handoff from a damaged container image.",
    },
    ChallengeSeed {
        name: "Open Source",
        category: "OSINT",
        points: 250,
        flag: "flag{shared-public-artifact}",
        description: "Connect two identities through the one public artifact they share.",
    },
    ChallengeSeed {
        name: "Queue Jump",
        category: "Miscellaneous",
        points: 250,
        flag: "flag{unguarded-job-queue}",
        description: "Reorder a small job queue without touching its guarded scheduler.",
    },
];

/// A seeded team member.
struct MemberSeed {
    email: String,
    display_name: String,
    captain: bool,
}

/// A seeded team with its planned membership.
struct TeamSeed {
    name: String,
    members: Vec<MemberSeed>,
}

/// One planned solve, submitted through the production write path.
struct SolvePlan {
    team_index: usize,
    team_name: String,
    team_id: Uuid,
    captain_id: Uuid,
    captain_email: String,
    challenge_index: usize,
    occurred: DateTime<Utc>,
}

/// Runs the deterministic dev seed against the configured database.
pub async fn run() -> Result<()> {
    let database_url = resolve_database_url()?;
    println!("kit seed: connecting to the development database");
    let store = PostgresStore::connect(&database_url, 5)
        .await
        .map_err(|error| anyhow::anyhow!("connect: {error}"))?;
    store
        .migrate()
        .await
        .map_err(|error| anyhow::anyhow!("migrate: {error}"))?;
    let pool = store.pool().clone();

    let org = ensure_organization(&pool).await?;

    let roster = team_roster();
    let mut user_ids: BTreeMap<String, Uuid> = BTreeMap::new();
    for team in &roster {
        for member in &team.members {
            let user = ensure_user(&pool, org, &member.email, &member.display_name).await?;
            user_ids.insert(member.email.clone(), user.0);
        }
    }
    let owner = UserId(*user_ids.get(OWNER_EMAIL).context("owner account")?);

    let super_admin = ensure_role(
        &pool,
        org,
        "super_admin",
        "Super Admin",
        &SUPER_ADMIN_PERMISSIONS,
    )
    .await?;
    ensure_org_grant(
        &pool,
        org,
        owner,
        super_admin,
        &format!("kitsune-grant:{OWNER_EMAIL}:super_admin"),
    )
    .await?;
    let player = ensure_role(&pool, org, "player", "Player", &PLAYER_PERMISSIONS).await?;
    for team in &roster {
        for member in &team.members {
            if member.email == OWNER_EMAIL {
                continue;
            }
            let user_id = *user_ids.get(&member.email).context("member account")?;
            ensure_org_grant(
                &pool,
                org,
                UserId(user_id),
                player,
                &format!("kitsune-grant:{}:player", member.email),
            )
            .await?;
        }
    }

    // The submission write path references a server-side session; give every
    // team captain a deterministic one.
    for team in &roster {
        let captain = &team.members[0];
        let captain_id = *user_ids.get(&captain.email).context("captain account")?;
        ensure_session(&pool, UserId(captain_id), &captain.email).await?;
    }

    let mut team_ids: BTreeMap<String, Uuid> = BTreeMap::new();
    for team in &roster {
        let team_id = ensure_team(&pool, org, &team.name).await?;
        reconcile_members(&pool, org, team_id, &team.members, &user_ids).await?;
        team_ids.insert(team.name.clone(), team_id.0);
    }

    let event = ensure_event(&pool, org, owner).await?;
    let challenge_ids = ensure_challenges(&pool, org, event, owner).await?;
    let (solves, entries, reseeded) = seed_solves(
        &pool,
        org,
        event,
        &roster,
        &team_ids,
        &user_ids,
        &challenge_ids,
    )
    .await?;

    println!("kit seed summary:");
    println!("  organization: {ORG_SLUG} ({})", org.0);
    println!(
        "  owner account: {OWNER_EMAIL} (dev password \"{DEV_PASSWORD}\" — local development only)"
    );
    println!(
        "  users: {} (every seeded account uses the dev password)",
        user_ids.len()
    );
    println!("  teams: {} with reconciled memberships", team_ids.len());
    println!(
        "  event: Foxden Invitational ({}) live, team participation, jeopardy, {} to {}",
        event.0,
        event_start(),
        event_end()
    );
    println!("  challenges: {} published", challenge_ids.len());
    println!(
        "  solves: {solves} across {} score entries{}",
        entries,
        if reseeded {
            " (ledger reseeded)"
        } else {
            " (already matched the seed plan)"
        }
    );
    Ok(())
}

/// Resolves the database URL from the environment, falling back to a manually
/// parsed repo-root `.env` file (which `just` dotenv-loads for recipes).
fn resolve_database_url() -> Result<String> {
    for key in ["KITSUNE__DATABASE_URL", "DATABASE_URL"] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            return Ok(value);
        }
    }
    let values = parse_dotenv(".env");
    for key in ["KITSUNE__DATABASE_URL", "DATABASE_URL"] {
        if let Some(value) = values.get(key)
            && !value.is_empty()
        {
            return Ok(value.clone());
        }
    }
    bail!(
        "no database URL configured: set KITSUNE__DATABASE_URL or DATABASE_URL, or provide a repo-root .env"
    )
}

/// Parses a dotenv file without overriding variables that are already set.
fn parse_dotenv(path: &str) -> BTreeMap<String, String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    parse_dotenv_content(&content)
}

/// Parses dotenv file content into key/value pairs.
fn parse_dotenv_content(content: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|stripped| stripped.strip_suffix('"'))
            .unwrap_or(value);
        let value = value
            .strip_prefix('\'')
            .and_then(|stripped| stripped.strip_suffix('\''))
            .unwrap_or(value);
        if !key.is_empty() {
            values.insert(key.to_owned(), value.to_owned());
        }
    }
    values
}

/// Deterministic uuid v5 in the `NAMESPACE_URL` space.
fn uuid5(key: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes())
}

/// Challenge id, matching `uuid5(NAMESPACE_URL, "kitsune-challenge:<name>")`.
fn challenge_uuid(name: &str) -> Uuid {
    uuid5(&format!("kitsune-challenge:{name}"))
}

/// Fixed creation timestamp for seeded rows.
fn seed_created_at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0)
        .single()
        .expect("static seed timestamp")
}

/// Fixed event start: 2026-11-30T06:00:00Z.
fn event_start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 30, 6, 0, 0)
        .single()
        .expect("static event start")
}

/// Fixed event end: 2026-11-30T17:30:00Z.
fn event_end() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 30, 17, 30, 0)
        .single()
        .expect("static event end")
}

/// Fixed session expiry for seeded sessions.
fn session_expiry() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, 6, 1, 0, 0, 0)
        .single()
        .expect("static session expiry")
}

/// Hashes the fixed dev password with the same Argon2id parameters as the API,
/// using a per-account deterministic salt so re-seeding is stable.
fn hash_dev_password(email: &str) -> Result<String> {
    let params = Params::new(19 * 1024, 2, 1, Some(32)).context("argon2 parameters")?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let digest = Sha256::digest(format!("kitsune-seed-salt:{email}").as_bytes());
    let mut salt_bytes = [0_u8; 16];
    salt_bytes.copy_from_slice(&digest[..16]);
    let salt = SaltString::encode_b64(&salt_bytes).context("encode salt")?;
    let hash = argon2
        .hash_password(DEV_PASSWORD.as_bytes(), &salt)
        .context("hash dev password")?;
    Ok(hash.to_string())
}

/// Builds the deterministic team roster: the eight named teams plus
/// `Ranker 1..=12` and `Trail 1..=6` fillers with 1-3 members each.
fn team_roster() -> Vec<TeamSeed> {
    fn team(name: &str, count: usize, prefix: &str) -> TeamSeed {
        let members = (1..=count)
            .map(|member| MemberSeed {
                email: format!("{prefix}-{member}@kitsune.test"),
                display_name: format!("{name} #{member}"),
                captain: member == 1,
            })
            .collect();
        TeamSeed {
            name: name.to_owned(),
            members,
        }
    }

    let mut roster = vec![TeamSeed {
        name: "Foxden".to_owned(),
        members: vec![
            MemberSeed {
                email: OWNER_EMAIL.to_owned(),
                display_name: "Owner".to_owned(),
                captain: true,
            },
            MemberSeed {
                email: "foxden-2@kitsune.test".to_owned(),
                display_name: "Foxden #2".to_owned(),
                captain: false,
            },
            MemberSeed {
                email: "foxden-3@kitsune.test".to_owned(),
                display_name: "Foxden #3".to_owned(),
                captain: false,
            },
        ],
    }];
    roster.push(team("Shrine Guards", 3, "shrine-guards"));
    roster.push(team("Kagerou", 2, "kagerou"));
    roster.push(team("Tatsumaki", 2, "tatsumaki"));
    roster.push(team("Inari Labs", 3, "inari-labs"));
    roster.push(team("Tanuki", 2, "tanuki"));
    roster.push(team("Amaterasu", 1, "amaterasu"));
    roster.push(team("Hachiko", 1, "hachiko"));
    for n in 1..=12 {
        roster.push(team(
            &format!("Ranker {n}"),
            1 + n % 3,
            &format!("ranker-{n}"),
        ));
    }
    for n in 1..=6 {
        roster.push(team(
            &format!("Trail {n}"),
            1 + (n + 1) % 3,
            &format!("trail-{n}"),
        ));
    }
    roster
}

/// Solve counts for the named teams, mirroring the reference script.
fn named_solve_count(name: &str) -> Option<usize> {
    match name {
        "Foxden" | "Shrine Guards" => Some(10),
        "Kagerou" => Some(9),
        "Tatsumaki" => Some(8),
        "Inari Labs" => Some(7),
        "Tanuki" | "Amaterasu" => Some(6),
        "Hachiko" => Some(5),
        _ => None,
    }
}

/// Deterministically scattered challenge subset for filler teams.
fn scatter(index: usize, count: usize) -> Vec<usize> {
    let chosen: BTreeSet<usize> = (0..count + 2)
        .map(|step| (index * 31 + step * 17) % CHALLENGES.len())
        .collect();
    let mut chosen: Vec<usize> = chosen.into_iter().collect();
    chosen.truncate(count);
    chosen
}

/// Picks the challenge indexes a team solves. Foxden deliberately leaves
/// "After Hours" (index 5) and "Queue Jump" (index 11) unsolved so the owner
/// team always has visible unsolved challenges.
fn chosen_challenges(name: &str, index: usize) -> Vec<usize> {
    if let Some(count) = named_solve_count(name) {
        if name == "Foxden" {
            (0..CHALLENGES.len())
                .filter(|i| *i != 5 && *i != 11)
                .collect()
        } else {
            (0..count).collect()
        }
    } else if let Some(n) = name.strip_prefix("Ranker ") {
        let n = n.parse::<usize>().unwrap_or(0);
        scatter(index, 1 + (n * 7) % 5)
    } else if let Some(n) = name.strip_prefix("Trail ") {
        let n = n.parse::<usize>().unwrap_or(0);
        scatter(index, 2 + (n * 3) % 3)
    } else {
        vec![0, 1]
    }
}

/// Deterministic solve instant inside the event window, mirroring the
/// reference script's minute arithmetic (clamped strictly before the end so
/// the production write path accepts it).
fn solve_occurred_at(team_index: usize, step: usize, challenge_index: usize) -> DateTime<Utc> {
    let index = i64::try_from(team_index).expect("small team index");
    let step = i64::try_from(step).expect("small step");
    let challenge_index = i64::try_from(challenge_index).expect("small challenge index");
    let base = EVENT_START_MINUTES + (index * 11) % 90;
    let minute = base + step * (13 + (index * 7) % 29) + (challenge_index * 5) % 20;
    let minute = minute.min(EVENT_END_MINUTES - 1 - index % 7);
    let hour = u32::try_from(minute / 60).expect("hour fits");
    let minute_of_hour = u32::try_from(minute % 60).expect("minute fits");
    Utc.with_ymd_and_hms(2026, 11, 30, hour, minute_of_hour, 0)
        .single()
        .expect("solve timestamp inside event day")
}

/// Builds the full solve plan in chronological order so first bloods fall to
/// the earliest solve per challenge.
fn build_solve_plan(
    roster: &[TeamSeed],
    team_ids: &BTreeMap<String, Uuid>,
    user_ids: &BTreeMap<String, Uuid>,
) -> Vec<SolvePlan> {
    let mut sorted: Vec<&TeamSeed> = roster.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let mut plan = Vec::new();
    for (index, team) in sorted.iter().enumerate() {
        let team_id = *team_ids.get(&team.name).expect("seeded team id");
        let captain = &team.members[0];
        let captain_id = *user_ids.get(&captain.email).expect("seeded captain id");
        for (step, challenge_index) in chosen_challenges(&team.name, index).into_iter().enumerate()
        {
            plan.push(SolvePlan {
                team_index: index,
                team_name: team.name.clone(),
                team_id,
                captain_id,
                captain_email: captain.email.clone(),
                challenge_index,
                occurred: solve_occurred_at(index, step, challenge_index),
            });
        }
    }
    plan.sort_by(|a, b| {
        a.occurred
            .cmp(&b.occurred)
            .then(a.team_index.cmp(&b.team_index))
            .then(a.challenge_index.cmp(&b.challenge_index))
    });
    plan
}

/// Creates the Foxden organization when missing; otherwise returns its id.
async fn ensure_organization(pool: &PgPool) -> Result<OrganizationId> {
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM organizations WHERE slug = $1")
        .bind(ORG_SLUG)
        .fetch_optional(pool)
        .await
        .context("query organizations")?;
    if let Some(id) = existing {
        return Ok(OrganizationId(id));
    }
    let id = uuid5("kitsune-org:foxden");
    sqlx::query("INSERT INTO organizations (id, name, slug, created_at) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(ORG_NAME)
        .bind(ORG_SLUG)
        .bind(seed_created_at())
        .execute(pool)
        .await
        .context("insert organization")?;
    Ok(OrganizationId(id))
}

/// Upserts a seeded local account with the fixed dev password.
async fn ensure_user(
    pool: &PgPool,
    org: OrganizationId,
    email: &str,
    display_name: &str,
) -> Result<UserId> {
    let password_hash = hash_dev_password(email)?;
    sqlx::query(
        "
        INSERT INTO users (
            id, organization_id, email, email_normalized, display_name, password_hash,
            email_verified, disabled, custom_fields, created_at, updated_at
        ) VALUES ($1,$2,$3,$4,$5,$6,true,false,'{}',$7,$7)
        ON CONFLICT (organization_id, email_normalized) DO UPDATE SET
            password_hash = EXCLUDED.password_hash,
            display_name = EXCLUDED.display_name,
            email_verified = true,
            disabled = false,
            updated_at = EXCLUDED.updated_at
        ",
    )
    .bind(uuid5(&format!("kitsune-user:{email}")))
    .bind(org.0)
    .bind(email)
    .bind(normalize_email(email))
    .bind(display_name)
    .bind(password_hash)
    .bind(seed_created_at())
    .execute(pool)
    .await
    .context("upsert user")?;
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM users WHERE organization_id = $1 AND email_normalized = $2",
    )
    .bind(org.0)
    .bind(normalize_email(email))
    .fetch_one(pool)
    .await
    .context("read user id")?;
    Ok(UserId(id))
}

/// Upserts a built-in role and returns its id.
async fn ensure_role(
    pool: &PgPool,
    org: OrganizationId,
    key: &str,
    name: &str,
    permissions: &[&str],
) -> Result<Uuid> {
    let permissions: Vec<String> = permissions.iter().map(|p| (*p).to_owned()).collect();
    let id: Uuid = sqlx::query_scalar(
        "
        INSERT INTO roles (id, organization_id, key, name, permissions, built_in)
        VALUES ($1,$2,$3,$4,$5,true)
        ON CONFLICT (organization_id, key) DO UPDATE SET
            name = EXCLUDED.name,
            permissions = EXCLUDED.permissions
        RETURNING id
        ",
    )
    .bind(uuid5(&format!("kitsune-role:{}/{key}", org.0)))
    .bind(org.0)
    .bind(key)
    .bind(name)
    .bind(&permissions)
    .fetch_one(pool)
    .await
    .context("upsert role")?;
    Ok(id)
}

/// Grants an organization-wide role to a user exactly once.
async fn ensure_org_grant(
    pool: &PgPool,
    org: OrganizationId,
    user: UserId,
    role_id: Uuid,
    key: &str,
) -> Result<()> {
    let granted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM role_grants WHERE user_id = $1 AND role_id = $2 AND organization_id = $3 AND event_id IS NULL AND team_id IS NULL)",
    )
    .bind(user.0)
    .bind(role_id)
    .bind(org.0)
    .fetch_one(pool)
    .await
    .context("query role grant")?;
    if granted {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO role_grants (id, user_id, role_id, organization_id, event_id, team_id, granted_by, granted_at) VALUES ($1,$2,$3,$4,NULL,NULL,$2,$5)",
    )
    .bind(uuid5(key))
    .bind(user.0)
    .bind(role_id)
    .bind(org.0)
    .bind(seed_created_at())
    .execute(pool)
    .await
    .context("insert role grant")?;
    Ok(())
}

/// Creates a deterministic session row so the submission write path's session
/// foreign key is satisfied.
async fn ensure_session(pool: &PgPool, user: UserId, email: &str) -> Result<Uuid> {
    let id = uuid5(&format!("kitsune-seed-session:{email}"));
    let token_digest = Sha256::digest(format!("kitsune-seed-session-token:{email}").as_bytes());
    let csrf_digest = Sha256::digest(format!("kitsune-seed-csrf:{email}").as_bytes());
    sqlx::query(
        "
        INSERT INTO sessions (id, user_id, token_digest, csrf_digest, user_agent_digest, created_at, last_seen_at, expires_at)
        VALUES ($1,$2,$3,$4,NULL,$5,$5,$6)
        ON CONFLICT (id) DO NOTHING
        ",
    )
    .bind(id)
    .bind(user.0)
    .bind(token_digest.as_slice())
    .bind(csrf_digest.as_slice())
    .bind(seed_created_at())
    .bind(session_expiry())
    .execute(pool)
    .await
    .context("upsert seed session")?;
    Ok(id)
}

/// Creates a team when missing (deterministic invite digest) and returns its id.
async fn ensure_team(pool: &PgPool, org: OrganizationId, name: &str) -> Result<TeamId> {
    let invite_digest = Sha256::digest(format!("kitsune-seed-invite:{name}").as_bytes());
    sqlx::query(
        "INSERT INTO teams (id, organization_id, name, invite_code_digest, custom_fields, created_at, updated_at) VALUES ($1,$2,$3,$4,'{}',$5,$5) ON CONFLICT (organization_id, name) DO NOTHING",
    )
    .bind(uuid5(&format!("kitsune-team:{name}")))
    .bind(org.0)
    .bind(name)
    .bind(invite_digest.as_slice())
    .bind(seed_created_at())
    .execute(pool)
    .await
    .context("upsert team")?;
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM teams WHERE organization_id = $1 AND name = $2")
            .bind(org.0)
            .bind(name)
            .fetch_one(pool)
            .await
            .context("read team id")?;
    Ok(TeamId(id))
}

/// Reconciles a team's membership to exactly the planned members.
async fn reconcile_members(
    pool: &PgPool,
    org: OrganizationId,
    team: TeamId,
    members: &[MemberSeed],
    user_ids: &BTreeMap<String, Uuid>,
) -> Result<()> {
    let mut plan_ids = Vec::with_capacity(members.len());
    for member in members {
        plan_ids.push(*user_ids.get(&member.email).context("member account")?);
    }
    sqlx::query("DELETE FROM team_members WHERE team_id = $1 AND user_id <> ALL($2)")
        .bind(team.0)
        .bind(&plan_ids)
        .execute(pool)
        .await
        .context("trim team members")?;
    sqlx::query("UPDATE team_members SET captain = false WHERE team_id = $1")
        .bind(team.0)
        .execute(pool)
        .await
        .context("clear captain flags")?;
    for (index, member) in members.iter().enumerate() {
        let user_id = *user_ids.get(&member.email).context("member account")?;
        sqlx::query("DELETE FROM team_members WHERE organization_id = $1 AND user_id = $2 AND team_id <> $3")
            .bind(org.0)
            .bind(user_id)
            .bind(team.0)
            .execute(pool)
            .await
            .context("remove stray membership")?;
        let joined_at = seed_created_at() + Duration::minutes(i64::try_from(index).unwrap_or(0));
        sqlx::query(
            "INSERT INTO team_members (team_id, user_id, captain, joined_at, organization_id) VALUES ($1,$2,$3,$4,$5) ON CONFLICT (team_id, user_id) DO UPDATE SET captain = EXCLUDED.captain, joined_at = EXCLUDED.joined_at",
        )
        .bind(team.0)
        .bind(user_id)
        .bind(member.captain)
        .bind(joined_at)
        .bind(org.0)
        .execute(pool)
        .await
        .context("upsert team member")?;
    }
    Ok(())
}

/// Creates the Foxden Invitational event through the production write path when
/// missing, otherwise resets its columns to the deterministic seed values.
async fn ensure_event(pool: &PgPool, org: OrganizationId, owner: UserId) -> Result<EventId> {
    let event_id = Uuid::parse_str(EVENT_UUID).context("parse fixed event uuid")?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM events WHERE (id = $1 AND organization_id = $2) OR (organization_id = $2 AND slug = $3)",
    )
    .bind(event_id)
    .bind(org.0)
    .bind(EVENT_SLUG)
    .fetch_optional(pool)
    .await
    .context("query events")?;

    let modes = vec!["jeopardy".to_owned()];
    let name = "Foxden Invitational";
    let description = "Deterministic local development event seeded by `kit seed`.";
    if existing.is_none() {
        let repo = ResourceRepository::new(pool.clone());
        repo.create_event(NewEvent {
            id: EventId(event_id),
            organization_id: org,
            actor: owner,
            name,
            slug: EVENT_SLUG,
            description,
            state: "live",
            participation: "team",
            modes: &modes,
            starts_at: Some(event_start()),
            ends_at: Some(event_end()),
            team_size_limit: None,
            now: seed_created_at(),
        })
        .await
        .map_err(|error| anyhow::anyhow!("create event: {error}"))?;
    } else {
        sqlx::query(
            "
            UPDATE events SET
                name = $3, slug = $4, description = $5, state = 'live',
                participation = 'team', modes = $6, starts_at = $7, ends_at = $8,
                team_size_limit = NULL, scoreboard_frozen = false, scoreboard_hidden = false,
                config = '{}', updated_at = $9
            WHERE id = $1 AND organization_id = $2
            ",
        )
        .bind(event_id)
        .bind(org.0)
        .bind(name)
        .bind(EVENT_SLUG)
        .bind(description)
        .bind(&modes)
        .bind(event_start())
        .bind(event_end())
        .bind(seed_created_at())
        .execute(pool)
        .await
        .context("update event")?;
    }

    if let Some(state) = kitsune_db::mode_state::initial_state_for("jeopardy", EventId(event_id)) {
        sqlx::query(
            "INSERT INTO mode_state (event_id, mode_key, version, state, updated_at) VALUES ($1,'jeopardy',0,$2,$3) ON CONFLICT (event_id, mode_key) DO NOTHING",
        )
        .bind(event_id)
        .bind(state)
        .bind(seed_created_at())
        .execute(pool)
        .await
        .context("upsert mode state")?;
    }
    Ok(EventId(event_id))
}

/// Creates the twelve challenges through the production write path when
/// missing, otherwise reconciles them (and their answer digests) in place.
async fn ensure_challenges(
    pool: &PgPool,
    org: OrganizationId,
    event: EventId,
    owner: UserId,
) -> Result<Vec<ChallengeId>> {
    let repo = ResourceRepository::new(pool.clone());
    let mut ids = Vec::with_capacity(CHALLENGES.len());
    for (position, challenge) in CHALLENGES.iter().enumerate() {
        let id = ChallengeId(challenge_uuid(challenge.name));
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM challenges WHERE id = $1)")
                .bind(id.0)
                .fetch_one(pool)
                .await
                .context("query challenge")?;
        let position = i32::try_from(position).context("challenge position")?;
        let kind = serde_json::to_value(ChallengeKind::StaticFlag).context("serialize kind")?;
        let scoring = serde_json::to_value(ScoringRule::Static {
            points: challenge.points,
        })
        .context("serialize scoring")?;
        let visibility =
            serde_json::to_value(VisibilityRule::default()).context("serialize visibility")?;
        let survey = serde_json::json!([]);
        let answer = AnswerRule::exact(SecretString::from(challenge.flag.to_owned()), true);
        let answer_rule = serde_json::to_value(&answer).context("serialize answer rule")?;
        if exists {
            sqlx::query(
                "
                UPDATE challenges SET
                    name = $2, category = $3, description = $4, kind = $5, state = 'published',
                    scoring = $6, visibility = $7, tags = '{}', max_attempts = 5,
                    writeups_enabled = false, position = $8, survey = $9, updated_at = $10
                WHERE id = $1
                ",
            )
            .bind(id.0)
            .bind(challenge.name)
            .bind(challenge.category)
            .bind(challenge.description)
            .bind(kind)
            .bind(scoring)
            .bind(visibility)
            .bind(position)
            .bind(survey)
            .bind(seed_created_at())
            .execute(pool)
            .await
            .context("update challenge")?;
            sqlx::query("DELETE FROM challenge_answers WHERE challenge_id = $1")
                .bind(id.0)
                .execute(pool)
                .await
                .context("clear challenge answers")?;
            sqlx::query("INSERT INTO challenge_answers (id, challenge_id, rule, position) VALUES ($1,$2,$3,0)")
                .bind(uuid5(&format!("kitsune-answer:{}", challenge.name)))
                .bind(id.0)
                .bind(answer_rule)
                .execute(pool)
                .await
                .context("insert challenge answer")?;
        } else {
            let answers = vec![answer_rule.clone()];
            repo.create_challenge(
                org,
                NewChallenge {
                    id,
                    event_id: event,
                    created_by: owner,
                    name: challenge.name,
                    category: challenge.category,
                    description: challenge.description,
                    kind: &kind,
                    state: "published",
                    scoring: &scoring,
                    visibility: &visibility,
                    tags: &[],
                    max_attempts: Some(5),
                    writeups_enabled: false,
                    position,
                    survey: &survey,
                    answers: &answers,
                    hints: &[],
                    now: seed_created_at(),
                },
            )
            .await
            .map_err(|error| anyhow::anyhow!("create challenge {}: {error}", challenge.name))?;
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Registers every seed team for the event and replays the deterministic solve
/// plan through `SubmissionRepository::submit` when the stored ledger no
/// longer matches it. Returns `(solves, score_entries, reseeded)`.
#[allow(clippy::too_many_arguments)]
async fn seed_solves(
    pool: &PgPool,
    org: OrganizationId,
    event: EventId,
    roster: &[TeamSeed],
    team_ids: &BTreeMap<String, Uuid>,
    user_ids: &BTreeMap<String, Uuid>,
    challenge_ids: &[ChallengeId],
) -> Result<(usize, usize, bool)> {
    let plan = build_solve_plan(roster, team_ids, user_ids);
    let challenge_uuids: Vec<Uuid> = challenge_ids.iter().map(|id| id.0).collect();

    let existing: BTreeSet<(Uuid, Uuid, DateTime<Utc>)> = sqlx::query(
        "SELECT challenge_id, team_id, solved_at FROM challenge_solves WHERE challenge_id = ANY($1) AND team_id IS NOT NULL",
    )
    .bind(&challenge_uuids)
    .fetch_all(pool)
    .await
    .context("query existing solves")?
    .into_iter()
    .map(|row| {
        (
            row.get::<Uuid, _>("challenge_id"),
            row.get::<Uuid, _>("team_id"),
            row.get::<DateTime<Utc>, _>("solved_at"),
        )
    })
    .collect();
    let desired: BTreeSet<(Uuid, Uuid, DateTime<Utc>)> = plan
        .iter()
        .map(|p| (challenge_ids[p.challenge_index].0, p.team_id, p.occurred))
        .collect();
    let submissions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM submissions WHERE event_id = $1")
            .bind(event.0)
            .fetch_one(pool)
            .await
            .context("count submissions")?;
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM score_entries WHERE event_id = $1")
        .bind(event.0)
        .fetch_one(pool)
        .await
        .context("count score entries")?;
    let first_blood_challenges = plan
        .iter()
        .map(|p| p.challenge_index)
        .collect::<BTreeSet<_>>()
        .len();
    let plan_len = i64::try_from(plan.len()).context("plan length")?;
    let already_seeded = existing == desired
        && submissions == plan_len
        && entries
            == plan_len + i64::try_from(first_blood_challenges).context("first blood count")?;

    if !already_seeded {
        // Reset the seed-owned ledger (dev database only) before replaying.
        // challenge_solves references submissions with ON DELETE RESTRICT, so
        // it must go first.
        sqlx::query("DELETE FROM challenge_solves WHERE challenge_id = ANY($1)")
            .bind(&challenge_uuids)
            .execute(pool)
            .await
            .context("wipe solves")?;
        sqlx::query("DELETE FROM submissions WHERE event_id = $1")
            .bind(event.0)
            .execute(pool)
            .await
            .context("wipe submissions")?;
        sqlx::query("DELETE FROM score_entries WHERE event_id = $1")
            .bind(event.0)
            .execute(pool)
            .await
            .context("wipe score entries")?;
        sqlx::query("DELETE FROM event_participants WHERE event_id = $1")
            .bind(event.0)
            .execute(pool)
            .await
            .context("wipe event participants")?;
    }

    // Register every seed team so it appears on the scoreboard.
    let team_repo = TeamRepository::new(pool.clone());
    let mut sorted: Vec<&TeamSeed> = roster.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for (index, team) in sorted.iter().enumerate() {
        let captain = *user_ids
            .get(&team.members[0].email)
            .context("captain account")?;
        let registered_at =
            seed_created_at() + Duration::minutes(i64::try_from(index).unwrap_or(0));
        team_repo
            .register_event(org, event, UserId(captain), None, None, registered_at)
            .await
            .map_err(|error| anyhow::anyhow!("register team {}: {error}", team.name))?;
    }

    if already_seeded {
        return Ok((
            plan.len(),
            usize::try_from(entries).context("entries")?,
            false,
        ));
    }

    // Replay solves through the production write path in chronological order,
    // so first bloods land on the earliest solve per challenge.
    let submissions_repo = SubmissionRepository::new(pool.clone());
    for p in &plan {
        let challenge = &CHALLENGES[p.challenge_index];
        let result = submissions_repo
            .submit(NewSubmission {
                organization_id: org,
                event_id: event,
                challenge_id: challenge_ids[p.challenge_index],
                actor: UserId(p.captain_id),
                session_id: uuid5(&format!("kitsune-seed-session:{}", p.captain_email)),
                idempotency_key: uuid5(&format!(
                    "kitsune-seed-solve:{}:{}",
                    p.team_name, challenge.name
                )),
                answer: challenge.flag,
                sealed_answer: &[],
                plugin_verification: None,
                now: p.occurred,
            })
            .await
            .map_err(|error| {
                anyhow::anyhow!(
                    "submit solve {} by {}: {error}",
                    challenge.name,
                    p.team_name
                )
            })?;
        if result.replayed {
            bail!(
                "solve {} by {} unexpectedly replayed after ledger reset",
                challenge.name,
                p.team_name
            );
        }
    }

    let entries_now: i64 =
        sqlx::query_scalar("SELECT count(*) FROM score_entries WHERE event_id = $1")
            .bind(event.0)
            .fetch_one(pool)
            .await
            .context("count reseeded score entries")?;
    Ok((
        plan.len(),
        usize::try_from(entries_now).context("entries now")?,
        true,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_parser_handles_comments_quotes_and_exports() {
        let values = parse_dotenv_content(
            "# comment\nDATABASE_URL=postgres://example\nKITSUNE__DATABASE_URL=\"postgres://preferred\"\nexport OTHER='x'\n\nbroken line\n",
        );
        assert_eq!(
            values.get("DATABASE_URL").map(String::as_str),
            Some("postgres://example")
        );
        assert_eq!(
            values.get("KITSUNE__DATABASE_URL").map(String::as_str),
            Some("postgres://preferred")
        );
        assert_eq!(values.get("OTHER").map(String::as_str), Some("x"));
        assert!(!values.contains_key("broken line"));
    }

    #[test]
    fn challenge_uuids_match_the_reference_scheme() {
        assert_eq!(
            challenge_uuid("Read the Rules").to_string(),
            "614fc503-1dfe-525f-a48a-4e5b16eafc5c"
        );
        assert_eq!(
            challenge_uuid("Queue Jump").to_string(),
            "9b43c3a8-855b-5bb1-a4aa-5ffb83319468"
        );
    }

    #[test]
    fn foxden_leaves_after_hours_and_queue_jump_unsolved() {
        let chosen = chosen_challenges("Foxden", 1);
        assert_eq!(chosen.len(), 10);
        assert!(
            !chosen.contains(&5),
            "After Hours must stay unsolved by Foxden"
        );
        assert!(
            !chosen.contains(&11),
            "Queue Jump must stay unsolved by Foxden"
        );
    }

    #[test]
    fn solve_plan_stays_inside_the_event_window_and_is_chronological() {
        let roster = team_roster();
        let team_ids: BTreeMap<String, Uuid> = roster
            .iter()
            .map(|team| {
                (
                    team.name.clone(),
                    uuid5(&format!("kitsune-team:{}", team.name)),
                )
            })
            .collect();
        let user_ids: BTreeMap<String, Uuid> = roster
            .iter()
            .flat_map(|team| &team.members)
            .map(|member| {
                (
                    member.email.clone(),
                    uuid5(&format!("kitsune-user:{}", member.email)),
                )
            })
            .collect();
        let plan = build_solve_plan(&roster, &team_ids, &user_ids);
        assert!(plan.len() > 100);
        for p in &plan {
            assert!(p.occurred >= event_start(), "solve before event start");
            assert!(p.occurred < event_end(), "solve at or after event end");
        }
        for pair in plan.windows(2) {
            assert!(
                pair[0].occurred <= pair[1].occurred,
                "plan not chronological"
            );
        }
    }

    #[test]
    fn roster_has_unique_emails_and_one_captain_per_team() {
        let roster = team_roster();
        let mut emails = BTreeSet::new();
        for team in &roster {
            assert!(!team.members.is_empty());
            assert!(team.members.len() <= 3);
            assert_eq!(team.members.iter().filter(|m| m.captain).count(), 1);
            for member in &team.members {
                assert!(emails.insert(&member.email), "duplicate email");
            }
        }
        assert_eq!(roster.len(), 8 + 12 + 6);
    }
}
