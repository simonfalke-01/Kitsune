# Configure Kitsune

Start with `kit init` when installing Kitsune. It writes the deployment
files for the selected profile and origin. Run `kit up` after changing
challenge source settings with `kit orchestrate source`.
[Deployment workflow](DEPLOYMENT.md#create-an-instance)

The following settings are the server and developer reference.

The API reads built-in defaults, `kit.toml`, an optional `config.*`, and
exported environment variables in that order. Put API configuration files
in the API process's working directory. Later sources override earlier
values. The optional `config.*` layer supports `.toml`, `.json`, `.yaml`,
`.yml`, `.ini`, `.ron`, and `.json5`. Use TOML for stable settings and a protected service environment
for credentials. Restart the corresponding process when its configuration changes.

## Environment files

| File                                                    | Reader and purpose                                                                                                                                                                                                            |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Root .env.example](../.env.example)                    | Optional template for native development. Copy it to root `.env` if you want to use `just serve`, `just dev`, SQLx tools, or `kit seed` with settings from a file. Match the port and credentials to your PostgreSQL instance |
| [Compose .env.example](../deploy/compose/.env.example)  | Template for the checkout-based Compose development stack. Compose substitutes its variables into the service definitions                                                                                                     |
| Systemd `EnvironmentFile` or Compose service `env_file` | Passes settings and secrets into a service process                                                                                                                                                                            |

You can skip the root template when using Compose or supplying native
settings through configuration files and the process environment. `just`
loads root `.env` into its recipes. A directly started API reads exported
variables and configuration files. The server uses `KITSUNE__DATABASE_URL`
or `database_url`. SQLx development tools and database tests use
`DATABASE_URL`. `kit seed` checks both exported variables in that order,
then checks both keys in `.env` in its working directory.

## API server settings

Use `KITSUNE__` for the API prefix and double underscores for nesting.
For example, `KITSUNE__SMTP__PORT=587` sets `smtp.port`. Use lowercase
`true` or `false` in Boolean environment values. Set trusted-origin lists
as arrays in TOML.

| TOML key                         | Environment key                     | Accepted values and default                                                                                                                          |
| -------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `profile`                        | `KITSUNE__PROFILE`                  | `lean` (default) or `full`                                                                                                                           |
| `database_url`                   | `KITSUNE__DATABASE_URL`             | PostgreSQL URL. Default `postgres://kitsune:kitsune@127.0.0.1:5432/kitsune`. Percent-encode reserved characters in credentials                       |
| `database_max_connections`       | `KITSUNE__DATABASE_MAX_CONNECTIONS` | Positive pool size per API process. Default `20`                                                                                                     |
| `listen`                         | `KITSUNE__LISTEN`                   | Numeric IP and port, such as `127.0.0.1:3001` or `[::1]:3001`. Default `0.0.0.0:3000`                                                                |
| `metrics_listen`                 | `KITSUNE__METRICS_LISTEN`           | Optional numeric IP and port for a separate Prometheus `/metrics` listener. Unset by default. Use a loopback or private network address |
| `data_dir`                       | `KITSUNE__DATA_DIR`                 | Writable directory for installation secrets. Default `data`, relative to the API working directory                                                   |
| `auto_migrate`                   | `KITSUNE__AUTO_MIGRATE`             | Boolean. Default `true`                                                                                                                              |
| `public_origin`                  | `KITSUNE__PUBLIC_ORIGIN`            | Browser-facing HTTP(S) scheme, host and optional port or trailing slash. Default `http://localhost:3000`                                             |
| `secure_cookies`                 | `KITSUNE__SECURE_COOKIES`           | Boolean. Default `false`. `true` requires an HTTPS `public_origin`                                                                                   |
| `redis_url`                      | `KITSUNE__REDIS_URL`                | Redis connection URL. Omit for the built-in cache                                                                                                    |
| `redis_namespace`                | `KITSUNE__REDIS_NAMESPACE`          | Default `kitsune`. 1–80 ASCII letters, digits, hyphens, underscores, or colons                                                                       |
| `nats_url`                       | `KITSUNE__NATS_URL`                 | NATS URL for a JetStream-enabled cluster. Omit for the local event bus                                                                               |
| `nats_namespace`                 | `KITSUNE__NATS_NAMESPACE`           | Default `kitsune`. 1–48 lowercase ASCII letters, digits, hyphens, or underscores                                                                     |
| `oidc_trusted_origins`           | Set in TOML                         | Array of exact HTTPS origins that may resolve to private addresses for OIDC. Default `[]`                                                            |
| `saml_trusted_origins`           | Set in TOML                         | Array of exact HTTPS origins that may resolve to private addresses for SAML. Default `[]`                                                            |
| `features.<name>`                | `KITSUNE__FEATURES__<NAME>`         | Boolean override for one feature                                                                                                                     |
| `challenge_sources.<event-uuid>` | Set in TOML                         | Optional map keyed by destination event UUID. Each source requires a local Git `repository` path and a local `branch` name. See the Git source guide |
| `challenge_sources.<event-uuid>.github_repository_id` | Set in TOML    | Optional numeric GitHub repository ID. Enables push validation when the event's webhook signing secret is configured. [Git webhook setup](CHALLENGE_RELEASES.md#queue-validation-from-a-github-push) |
| `smtp`                           | `KITSUNE__SMTP__<FIELD>`            | Optional relay settings. See the table below                                                                                                         |

`RUST_LOG` controls log filtering separately. Use a level such as `info`
(the default), `debug`, or `warn`. For example, `info,kitsune_api=debug`
raises the verbosity of the API module.

For development against a private OIDC origin, use a server configuration like
the following example. Create the provider record and enter its registered client
credentials through Admin or the API. [Identity provider requests](API_OPTIONS.md#configure-identity-providers)

```toml
profile = "lean"
listen = "127.0.0.1:3001"
public_origin = "http://localhost:3000"
oidc_trusted_origins = ["https://identity.example.org:8443"]

[features]
external_auth = true
```

### Feature flags

`lean` sets `jeopardy` to true and every other flag to false. `full` sets
all flags to true. An override affects only the flag you set.

| Flag keys                                                     | Current effect                                                                |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `external_auth`                                               | Enables configured OIDC and SAML sign-in flows                                |
| `smtp`                                                        | Enables SMTP delivery when a relay is configured                              |
| `plugins`                                                     | Initializes the Component Model host                                          |
| `jeopardy`, `koth`, `attack_defense`, `workshop`              | Mode capability flags. The event API accepts these mode keys independently    |
| `orchestration`, `automation`, `marketplace`, `discord`, `s3` | Flags for features at various stages of development. See current availability |

[Feature availability](REFERENCE.md#feature-availability)

### SMTP

Set `features.smtp = true` and supply the relay configuration. The
`smtp` table rejects unknown keys. Supply both credentials for an
authenticated relay or omit both for an unauthenticated relay.

| `[smtp]` key           | Accepted values and default                                                                                      |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `relay`                | Required nonempty hostname or IP                                                                                 |
| `port`                 | Required integer from 1 through 65535                                                                            |
| `security`             | `start_tls` (default, commonly port 587), `implicit_tls` (commonly 465), or `plain_local`                        |
| `from`                 | Required sender mailbox such as `ctf@example.org` or `Kitsune <ctf@example.org>`                                 |
| `timeout_seconds`      | Integer from 1 through 120. Default `10`                                                                         |
| `username`, `password` | Optional string pair. Use `KITSUNE__SMTP__USERNAME` and `KITSUNE__SMTP__PASSWORD` in the API process environment |

`plain_local` accepts `localhost`, `127.0.0.1`, `::1`, or `[::1]`.
Choose a TLS option for a relay in a separate container on the network.
[Optional services](DEPLOYMENT.md#configure-staff-and-optional-features)
[Test SMTP from a checkout](DEVELOPMENT_STACK.md#test-smtp-delivery)

[Git source configuration](CHALLENGE_RELEASES.md#configure-a-git-source)
[Test a manually mounted Git source](DEVELOPMENT_STACK.md#test-a-manually-mounted-git-source)

## Web and Compose development settings

| Key                            | Accepted values and default                                                                                                                                                                                                    |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `KITSUNE_API_ORIGIN`           | Internal HTTP(S) API address. Next uses it at build time for rewrites and at runtime for server requests. Default `http://127.0.0.1:3000`. The native template sets `http://127.0.0.1:3001` and Compose uses `http://api:3001` |
| `KITSUNE_PUBLIC_DEMO`          | Literal string `true` enables the signed-out demo. Default is the sign-in gate                                                                                                                                                 |
| `POSTGRES_USER`, `POSTGRES_DB` | Compose database role and database. Both default to `kitsune`                                                                                                                                                                  |
| `POSTGRES_PASSWORD`            | Required by Compose. Use a generated hex string because the recipe interpolates it in the database URL                                                                                                                         |

Compose's project `.env` feeds variables used by the Compose manifest. Pass
additional API settings using a service `env_file` or an explicit
`environment` entry in a Compose override. [Compose deployment](../deploy/compose/README.md)
