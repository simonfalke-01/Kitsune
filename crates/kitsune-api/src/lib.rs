//! Secured Kitsune HTTP, OpenAPI, WebSocket, and SSE transports.

mod audit;
mod auth;
pub mod challenge_source;
mod engagement;
mod error;
mod identity_admin;
mod notifications;
mod oauth;
mod oidc;
mod oidc_routes;
mod passkeys;
mod presence;
mod profiles;
mod realtime;
mod resources;
mod runtime;
mod saml;
mod saml_routes;
mod scoreboard_cache;
mod submissions;
mod teams;
mod telemetry;
mod tokens;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRef, State},
    http::{HeaderName, HeaderValue, Method},
    routing::{get, post},
};
use axum_extra::extract::cookie::Key;
use kitsune_automation::ScoreboardInvalidatingEventBus;
use kitsune_core::ports::{Cache, EventBus, Notifier};
use kitsune_db::{PostgresStore, auth::AuthRepository};
use kitsune_plugins::PluginHost;
use serde::Serialize;
use tower::ServiceBuilder;
use tower_http::{
    compression::CompressionLayer,
    cors::CorsLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use utoipa::{OpenApi, ToSchema};
use utoipa_swagger_ui::SwaggerUi;
use uuid::Uuid;

pub use auth::{Actor, AuthService, SessionIdentity};
pub use error::{ApiError, ApiResult, ErrorBody};
pub use oidc::OidcService;
pub use passkeys::PasskeyService;
pub use saml::{SamlCredentials, SamlService};
pub use tokens::TokenService;

/// Shared application dependencies. Trait objects keep scaled adapters
/// swappable without changing route code.
#[derive(Clone)]
pub struct AppState {
    /// PostgreSQL store.
    pub db: PostgresStore,
    /// Authentication repository.
    pub auth_repository: AuthRepository,
    /// Password/session service.
    pub auth: AuthService,
    /// PASETO v4.local programmatic-token service.
    pub tokens: tokens::TokenService,
    /// Rate-limit and ephemeral state adapter.
    pub cache: Arc<dyn Cache>,
    /// Typed realtime backbone.
    pub event_bus: Arc<dyn EventBus>,
    /// Optional external notification channel. Lean mode leaves this absent.
    pub notifier: Option<Arc<dyn Notifier>>,
    /// Cookie AEAD key.
    pub cookie_key: Key,
    /// Emit Secure cookie attribute.
    pub secure_cookies: bool,
    /// Secured OpenID Connect protocol client.
    pub oidc: OidcService,
    /// Exact-origin WebAuthn verifier.
    pub passkeys: PasskeyService,
    /// Signed SAML service provider. Installed once external auth is composed.
    pub saml: Option<SamlService>,
    /// Capability-bound Component Model runtime; absent when plugins are off.
    pub plugins: Option<Arc<PluginHost>>,
    /// Whether external identity routes are exposed for this runtime profile.
    pub external_auth_enabled: bool,
    /// Canonical browser-facing origin used for authentication callbacks.
    pub public_origin: url::Url,
    challenge_sources: Arc<BTreeMap<Uuid, challenge_source::GitChallengeLoader>>,
    challenge_release_loaders: Arc<BTreeMap<Uuid, challenge_source::release::GitReleaseLoader>>,
    challenge_sync_sources: Arc<BTreeMap<Uuid, challenge_source::sync::GitSyncSource>>,
    challenge_source_reads: Arc<tokio::sync::Semaphore>,
    telemetry: Option<telemetry::Recorder>,
    started_at: Instant,
}

impl AppState {
    /// Composes application state from explicit adapters.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: PostgresStore,
        auth_repository: AuthRepository,
        auth: AuthService,
        tokens: tokens::TokenService,
        cache: Arc<dyn Cache>,
        event_bus: Arc<dyn EventBus>,
        cookie_key: Key,
        secure_cookies: bool,
    ) -> Self {
        let event_bus: Arc<dyn EventBus> = Arc::new(
            ScoreboardInvalidatingEventBus::new(
                event_bus,
                Arc::clone(&cache),
                Duration::from_millis(100),
                4_096,
            )
            .expect("static scoreboard invalidation budgets are valid"),
        );
        Self {
            db,
            auth_repository,
            auth,
            tokens,
            cache,
            event_bus,
            notifier: None,
            cookie_key,
            secure_cookies,
            oidc: OidcService::default(),
            passkeys: PasskeyService::default(),
            saml: None,
            plugins: None,
            external_auth_enabled: false,
            public_origin: url::Url::parse("http://localhost:3000")
                .expect("static public origin is valid"),
            challenge_sources: Arc::default(),
            challenge_release_loaders: Arc::default(),
            challenge_sync_sources: Arc::default(),
            challenge_source_reads: Arc::new(tokio::sync::Semaphore::new(1)),
            telemetry: None,
            started_at: Instant::now(),
        }
    }

    /// Enables or disables external auth and installs its egress-aware client.
    #[must_use]
    pub fn with_oidc(mut self, oidc: OidcService, enabled: bool, public_origin: url::Url) -> Self {
        self.oidc = oidc;
        self.external_auth_enabled = enabled;
        self.public_origin = public_origin;
        self
    }

    /// Installs the passkey relying-party verifier derived from the canonical
    /// browser origin.
    #[must_use]
    pub fn with_passkeys(mut self, passkeys: PasskeyService) -> Self {
        self.passkeys = passkeys;
        self
    }

    /// Installs the SAML service-provider protocol boundary.
    #[must_use]
    pub fn with_saml(mut self, saml: SamlService) -> Self {
        self.saml = Some(saml);
        self
    }

    /// Installs the capability-bound Component Model plugin runtime.
    #[must_use]
    pub fn with_plugins(mut self, plugins: Arc<PluginHost>) -> Self {
        self.plugins = Some(plugins);
        self
    }

    /// Installs an optional external notification delivery adapter.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Links an operator-configured Git source to each event that can import challenges.
    #[must_use]
    pub fn with_challenge_sources(
        mut self,
        sources: BTreeMap<Uuid, challenge_source::GitChallengeLoader>,
    ) -> Self {
        self.challenge_sources = Arc::new(sources);
        self
    }

    /// Installs resolvers for publishing immutable artifacts from linked Git sources.
    #[must_use]
    pub fn with_challenge_release_loaders(
        mut self,
        loaders: BTreeMap<Uuid, challenge_source::release::GitReleaseLoader>,
    ) -> Self {
        self.challenge_release_loaders = Arc::new(loaders);
        self
    }

    /// Installs verified webhook bindings for explicitly enabled Git sources.
    #[must_use]
    pub fn with_challenge_sync_sources(
        mut self,
        sources: BTreeMap<Uuid, challenge_source::sync::GitSyncSource>,
    ) -> Self {
        self.challenge_sync_sources = Arc::new(sources);
        self
    }

    /// Records aggregate service metrics with an explicitly installed recorder.
    #[must_use]
    pub fn with_metrics(
        mut self,
        recorder: impl metrics::Recorder + Send + Sync + 'static,
    ) -> Self {
        telemetry::describe(&recorder);
        self.telemetry = Some(Arc::new(recorder));
        self
    }
}

impl FromRef<AppState> for Key {
    fn from_ref(state: &AppState) -> Self {
        state.cookie_key.clone()
    }
}

/// Health document.
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Stable status.
    status: &'static str,
    /// Server version.
    version: &'static str,
    /// Process uptime in seconds.
    uptime_seconds: u64,
}

/// Readiness document.
#[derive(Debug, Serialize, ToSchema)]
pub struct ReadinessResponse {
    /// Stable status.
    status: &'static str,
    /// PostgreSQL dependency state.
    postgres: &'static str,
}

/// Code-generated OpenAPI document.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Kitsune API",
        version = "0.1.0",
        description = "Typed organizer, player, integration, and realtime API"
    ),
    paths(
        runtime::current,
        runtime::request,
        runtime::stop,
        runtime::inventory,
        runtime::statistics,
        runtime::pools::get,
        runtime::pools::set,
        runtime::pools::reset,
        runtime::scaling::get,
        runtime::scaling::set,
        runtime::scaling::disable,
        runtime::stop_managed,
        runtime::start_shared,
        runtime::stop_shared,
        runtime::set_shared_replicas,
        runtime::logs::capture,
        runtime::logs::claim,
        runtime::logs::complete,
        runtime::health::claim,
        runtime::health::report,
        runtime::agents::list,
        runtime::agents::heartbeat,
        runtime::agents::set_placement,
        runtime::claim,
        runtime::complete,
        runtime::access,
        runtime::browser_access,
        runtime::relay_authorize,
        health,
        readiness,
        realtime::websocket,
        realtime::sse,
        audit::list_audit,
        notifications::list_notifications,
        notifications::mark_notification_read,
        notifications::list_announcements,
        notifications::create_announcement,
        notifications::retract_announcement,
        identity_admin::list_users,
        identity_admin::create_user,
        identity_admin::update_user,
        identity_admin::list_permissions,
        identity_admin::list_roles,
        identity_admin::create_role,
        identity_admin::update_role,
        identity_admin::delete_role,
        identity_admin::list_grants,
        identity_admin::create_grant,
        identity_admin::revoke_grant,
        auth::setup_status,
        auth::setup,
        auth::register,
        auth::login,
        auth::verify_email,
        auth::start_recovery,
        auth::complete_recovery,
        auth::current_session,
        auth::logout,
        auth::start_totp,
        auth::confirm_totp,
        auth::list_sessions,
        auth::revoke_session,
        tokens::list_api_tokens,
        tokens::create_api_token,
        tokens::revoke_api_token,
        oauth::list_oauth_clients,
        oauth::create_oauth_client,
        oauth::revoke_oauth_client,
        oauth::exchange_client_credentials,
        oidc_routes::list_oidc_providers,
        oidc_routes::create_oidc_provider,
        oidc_routes::update_oidc_provider,
        oidc_routes::public_oidc_providers,
        oidc_routes::start_oidc,
        oidc_routes::oidc_callback,
        saml_routes::list_saml_providers,
        saml_routes::create_saml_provider,
        saml_routes::update_saml_provider,
        saml_routes::public_saml_providers,
        saml_routes::saml_metadata,
        saml_routes::start_saml,
        saml_routes::saml_acs,
        passkeys::start_passkey_registration,
        passkeys::finish_passkey_registration,
        passkeys::start_passkey_login,
        passkeys::finish_passkey_login,
        passkeys::list_passkeys,
        passkeys::revoke_passkey,
        resources::list_events,
        resources::create_event,
        resources::update_event_state,
        resources::update_scoreboard_controls,
        resources::list_divisions,
        resources::create_division,
        resources::update_division,
        resources::delete_division,
        resources::list_brackets,
        resources::create_bracket,
        resources::update_bracket,
        resources::delete_bracket,
        resources::list_challenges,
        resources::create_challenge,
        challenge_source::preview_git_challenges,
        challenge_source::import_git_challenges,
        challenge_source::publication::claim,
        challenge_source::publication::complete,
        challenge_source::publication::recent,
        challenge_source::publication::status,
        challenge_source::publication::retry,
        challenge_source::release::current_release,
        challenge_source::release::publish_release,
        challenge_source::sync::receive_push,
        challenge_source::sync::recent_syncs,
        engagement::get_writeup,
        engagement::save_writeup,
        engagement::list_writeups,
        engagement::review_writeup,
        engagement::submit_survey,
        engagement::survey_summary,
        submissions::submit_answer,
        submissions::scoreboard,
        submissions::score_history,
        profiles::competitor_profile,
        submissions::list_hints,
        submissions::standings::list,
        submissions::unlock_hint,
        submissions::manual_review_queue,
        submissions::review_manual_submission,
        teams::list_teams,
        teams::list_admin_teams,
        teams::transfer_member_admin,
        teams::merge_team_admin,
        teams::create_team,
        teams::join_team,
        teams::transfer_captain,
        teams::rotate_invite,
        teams::remove_member,
        teams::leave_team,
        teams::event_registration,
        teams::register_event,
        teams::unregister_event,
        presence::challenge_presence,
        presence::update_challenge_presence
    ),
    components(schemas(
        HealthResponse,
        ReadinessResponse,
        ErrorBody,
        audit::AuditEntryResponse,
        audit::AuditPageResponse,
        notifications::NotificationResponse,
        notifications::NotificationPageResponse,
        notifications::AnnouncementResponse,
        notifications::CreateAnnouncementRequest,
        identity_admin::ManagedUserResponse,
        identity_admin::CreateManagedUserRequest,
        identity_admin::UpdateManagedUserRequest,
        identity_admin::ManagedRoleResponse,
        identity_admin::RoleMutationRequest,
        identity_admin::PermissionResponse,
        identity_admin::ManagedGrantResponse,
        identity_admin::CreateGrantRequest,
        auth::SetupStatusResponse,
        auth::SetupRequest,
        auth::LoginRequest,
        auth::RegisterRequest,
        auth::TokenRequest,
        auth::RecoveryStartRequest,
        auth::RecoveryCompleteRequest,
        auth::TotpEnrollmentResponse,
        auth::TotpConfirmRequest,
        auth::RecoveryCodesResponse,
        auth::SessionSummaryResponse,
        resources::EventStateInput,
        resources::ParticipationInput,
        resources::ModeInput,
        resources::CreateEventRequest,
        resources::UpdateEventStateRequest,
        resources::UpdateScoreboardControlsRequest,
        resources::EventResponse,
        resources::DivisionMutationRequest,
        resources::DivisionResponse,
        resources::BracketMutationRequest,
        resources::BracketResponse,
        resources::ChallengeKindInput,
        resources::ChallengeStateInput,
        resources::ScoringInput,
        resources::VisibilityInput,
        resources::AnswerInput,
        resources::HintInput,
        resources::SurveyInput,
        resources::CreateChallengeRequest,
        resources::ChallengeResponse,
        challenge_source::GitChallengeStatus,
        challenge_source::GitChallengePreview,
        challenge_source::GitChallengeSourcePreview,
        challenge_source::ImportGitChallengesRequest,
        challenge_source::ImportGitChallengesResponse,
        challenge_source::publication::PublicationClaimResponse,
        challenge_source::publication::PublicationJobResponse,
        challenge_source::publication::PublicationOutcome,
        runtime::ManagedInstanceResponse,
        runtime::ManagedInventoryEntry,
        runtime::ManagedInventoryResponse,
        runtime::ManagedRuntimeCounts,
        runtime::ManagedPoolStatistics,
        runtime::ManagedStatisticsResponse,
        runtime::SetSharedReplicasRequest,
        runtime::SharedReplicaStatus,
        runtime::pools::PoolLimits,
        runtime::pools::PoolLimitsResponse,
        runtime::scaling::PoolAutoscaleBounds,
        runtime::scaling::PoolAutoscaleResponse,
        runtime::logs::RuntimeLogsResponse,
        runtime::logs::RuntimeLogsClaimRequest,
        runtime::logs::RuntimeLogsClaimResponse,
        runtime::logs::RuntimeLogsResultRequest,
        runtime::RuntimeClaimRequest,
        runtime::RuntimeClaimResponse,
        runtime::RuntimeReportRequest,
        runtime::health::RuntimeHealthClaimRequest,
        runtime::health::RuntimeHealthClaimResponse,
        runtime::health::RuntimeHealthReportRequest,
        runtime::agents::RuntimeAgentList,
        runtime::agents::RuntimeAgentHeartbeat,
        runtime::RuntimeAccessResponse,
        runtime::BrowserAccessResponse,
        runtime::RelayAuthorizeRequest,
        runtime::RelayAuthorizeResponse,
        challenge_source::release::ManagedReleaseResponse,
        challenge_source::release::PublishManagedReleaseRequest,
        challenge_source::sync::GitHubPush,
        challenge_source::sync::GitSyncReceipt,
        challenge_source::sync::GitSyncResponse,
        engagement::SaveWriteupRequest,
        engagement::WriteupReviewStateInput,
        engagement::ReviewWriteupRequest,
        engagement::WriteupResponse,
        engagement::SubmitSurveyRequest,
        engagement::SurveyResponse,
        engagement::SurveyQuestionSummaryResponse,
        engagement::SurveySummaryResponse,
        submissions::SubmitAnswerRequest,
        submissions::SubmissionResponse,
        submissions::ScoreboardRowResponse,
        submissions::ScoreboardResponse,
        submissions::standings::StandingsResponse,
        submissions::ScoreHistoryPointResponse,
        submissions::ScoreHistorySeriesResponse,
        submissions::ScoreHistoryResponse,
        submissions::HintResponse,
        submissions::HintUnlockResponse,
        submissions::ManualReviewResponse,
        submissions::ReviewManualSubmissionRequest,
        profiles::ProfileStandingResponse,
        profiles::ProfileRegistrationResponse,
        profiles::ProfileMemberResponse,
        profiles::ProfileTeamResponse,
        profiles::ProfileSolveResponse,
        profiles::CompetitorProfileResponse,
        teams::TeamMemberResponse,
        teams::TeamResponse,
        teams::CreateTeamRequest,
        teams::CreateTeamResponse,
        teams::JoinTeamRequest,
        teams::TransferCaptainRequest,
        teams::RotateInviteResponse,
        teams::EventRegistrationRequest,
        teams::EventRegistrationResponse,
        teams::EventRegistrationStatusResponse,
        teams::AdminMemberTransferRequest,
        teams::AdminMemberTransferResponse,
        teams::AdminTeamMergeRequest,
        presence::UpdateChallengePresenceRequest,
        presence::ChallengePresenceMemberResponse,
        presence::ChallengePresenceResponse,
        auth::SessionResponse,
        auth::UserResponse,
        tokens::CreateApiTokenRequest,
        tokens::ApiTokenResponse,
        tokens::CreatedApiTokenResponse,
        oauth::CreateOAuthClientRequest,
        oauth::OAuthClientResponse,
        oauth::CreatedOAuthClientResponse,
        oauth::OAuthTokenRequest,
        oauth::OAuthTokenResponse,
        oauth::OAuthErrorResponse,
        oidc_routes::CreateOidcProviderRequest,
        oidc_routes::UpdateOidcProviderRequest,
        oidc_routes::OidcProviderResponse,
        oidc_routes::PublicOidcProviderResponse,
        saml_routes::CreateSamlProviderRequest,
        saml_routes::UpdateSamlProviderRequest,
        saml_routes::SamlProviderResponse,
        saml_routes::PublicSamlProviderResponse,
        saml_routes::SamlAcsForm,
        passkeys::StartPasskeyRegistrationRequest,
        passkeys::StartPasskeyLoginRequest,
        passkeys::PasskeyCeremonyResponse,
        passkeys::FinishPasskeyRequest,
        passkeys::PasskeyBrowserCredential,
        passkeys::PasskeyAuthenticatorResponse,
        passkeys::PasskeyResponse
    )),
    tags(
        (name = "system", description = "Health and diagnostics"),
        (name = "realtime", description = "Authenticated domain event streams"),
        (name = "audit", description = "Immutable organizer activity history"),
        (name = "notifications", description = "Player in-app notification feed"),
        (name = "announcements", description = "Organizer notification broadcasts"),
        (name = "identity administration", description = "Organizer accounts, roles, and scoped grants"),
        (name = "auth", description = "Setup, sessions, and authentication"),
        (name = "events", description = "Competition and workshop events"),
        (name = "divisions", description = "Event scoreboard classifications"),
        (name = "brackets", description = "Event tournament groupings"),
        (name = "challenges", description = "Challenge board and authoring"),
        (name = "writeups", description = "Player writeups and organizer review"),
        (name = "surveys", description = "Post-solve feedback and analytics"),
        (name = "submissions", description = "Challenge attempts and solves"),
        (name = "scoreboard", description = "Ranked event standings"),
        (name = "profiles", description = "Public competitor identities and event activity"),
        (name = "teams", description = "Player teams and captain controls"),
        (name = "team administration", description = "Organizer team transfer and merge controls")
    )
)]
pub struct ApiDoc;

/// Builds the complete API router and security middleware stack.
pub fn router(state: AppState) -> Router {
    let request_id = HeaderName::from_static("x-request-id");
    let cors = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::AUTHORIZATION,
            HeaderName::from_static("x-csrf-token"),
            request_id.clone(),
        ]);
    let middleware = ServiceBuilder::new()
        .layer(SetRequestIdLayer::new(request_id.clone(), MakeRequestUuid))
        .layer(PropagateRequestIdLayer::new(request_id))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static(
                "camera=(), microphone=(), geolocation=(), publickey-credentials-create=(self), publickey-credentials-get=(self)",
            ),
        ))
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .layer(cors);

    let router = Router::new()
        .route("/health", get(health))
        .route("/ready", get(readiness))
        .route("/api/v1/audit", get(audit::list_audit))
        .route(
            "/api/v1/notifications",
            get(notifications::list_notifications),
        )
        .route(
            "/api/v1/notifications/{notification_id}/read",
            post(notifications::mark_notification_read),
        )
        .route(
            "/api/v1/admin/announcements",
            get(notifications::list_announcements).post(notifications::create_announcement),
        )
        .route(
            "/api/v1/admin/announcements/{notification_id}",
            axum::routing::delete(notifications::retract_announcement),
        )
        .route(
            "/api/v1/admin/users",
            get(identity_admin::list_users).post(identity_admin::create_user),
        )
        .route(
            "/api/v1/admin/users/{user_id}",
            axum::routing::patch(identity_admin::update_user),
        )
        .route(
            "/api/v1/admin/permissions",
            get(identity_admin::list_permissions),
        )
        .route(
            "/api/v1/admin/roles",
            get(identity_admin::list_roles).post(identity_admin::create_role),
        )
        .route(
            "/api/v1/admin/roles/{role_id}",
            axum::routing::put(identity_admin::update_role).delete(identity_admin::delete_role),
        )
        .route(
            "/api/v1/admin/role-grants",
            get(identity_admin::list_grants).post(identity_admin::create_grant),
        )
        .route(
            "/api/v1/admin/role-grants/{grant_id}",
            axum::routing::delete(identity_admin::revoke_grant),
        )
        .route("/api/v1/setup", get(auth::setup_status).post(auth::setup))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/register", post(auth::register))
        .route("/api/v1/auth/email/verify", post(auth::verify_email))
        .route("/api/v1/auth/recovery", post(auth::start_recovery))
        .route(
            "/api/v1/auth/recovery/complete",
            post(auth::complete_recovery),
        )
        .route("/api/v1/auth/session", get(auth::current_session))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/auth/mfa/totp/start", post(auth::start_totp))
        .route("/api/v1/auth/mfa/totp/confirm", post(auth::confirm_totp))
        .route("/api/v1/auth/sessions", get(auth::list_sessions))
        .route(
            "/api/v1/auth/sessions/{session_id}",
            axum::routing::delete(auth::revoke_session),
        )
        .route(
            "/api/v1/auth/tokens",
            get(tokens::list_api_tokens).post(tokens::create_api_token),
        )
        .route(
            "/api/v1/auth/tokens/{token_id}",
            axum::routing::delete(tokens::revoke_api_token),
        )
        .route(
            "/api/v1/auth/oauth-clients",
            get(oauth::list_oauth_clients).post(oauth::create_oauth_client),
        )
        .route(
            "/api/v1/auth/oauth-clients/{client_id}",
            axum::routing::delete(oauth::revoke_oauth_client),
        )
        .route("/oauth/token", post(oauth::exchange_client_credentials))
        .route(
            "/api/v1/auth/oidc/providers/public",
            get(oidc_routes::public_oidc_providers),
        )
        .route(
            "/api/v1/auth/oidc/providers",
            get(oidc_routes::list_oidc_providers).post(oidc_routes::create_oidc_provider),
        )
        .route(
            "/api/v1/auth/oidc/providers/{provider_id}",
            axum::routing::put(oidc_routes::update_oidc_provider),
        )
        .route(
            "/api/v1/auth/oidc/{organization}/{provider_key}/start",
            get(oidc_routes::start_oidc),
        )
        .route(
            "/api/v1/auth/oidc/{organization}/{provider_key}/callback",
            get(oidc_routes::oidc_callback),
        )
        .route(
            "/api/v1/auth/saml/providers/public",
            get(saml_routes::public_saml_providers),
        )
        .route(
            "/api/v1/auth/saml/providers",
            get(saml_routes::list_saml_providers).post(saml_routes::create_saml_provider),
        )
        .route(
            "/api/v1/auth/saml/providers/{provider_id}",
            axum::routing::put(saml_routes::update_saml_provider),
        )
        .route(
            "/api/v1/auth/saml/{organization}/{provider_key}/metadata",
            get(saml_routes::saml_metadata),
        )
        .route(
            "/api/v1/auth/saml/{organization}/{provider_key}/start",
            get(saml_routes::start_saml),
        )
        .route(
            "/api/v1/auth/saml/{organization}/{provider_key}/acs",
            post(saml_routes::saml_acs),
        )
        .route("/api/v1/auth/passkeys", get(passkeys::list_passkeys))
        .route(
            "/api/v1/auth/passkeys/register/start",
            post(passkeys::start_passkey_registration),
        )
        .route(
            "/api/v1/auth/passkeys/register/finish",
            post(passkeys::finish_passkey_registration),
        )
        .route(
            "/api/v1/auth/passkeys/login/start",
            post(passkeys::start_passkey_login),
        )
        .route(
            "/api/v1/auth/passkeys/login/finish",
            post(passkeys::finish_passkey_login),
        )
        .route(
            "/api/v1/auth/passkeys/{credential_id}",
            axum::routing::delete(passkeys::revoke_passkey),
        )
        .route(
            "/api/v1/events",
            get(resources::list_events).post(resources::create_event),
        )
        .route(
            "/api/v1/events/{event_id}/state",
            axum::routing::patch(resources::update_event_state),
        )
        .route(
            "/api/v1/events/{event_id}/scoreboard-controls",
            axum::routing::patch(resources::update_scoreboard_controls),
        )
        .route(
            "/api/v1/events/{event_id}/divisions",
            get(resources::list_divisions).post(resources::create_division),
        )
        .route(
            "/api/v1/events/{event_id}/divisions/{division_id}",
            axum::routing::patch(resources::update_division).delete(resources::delete_division),
        )
        .route(
            "/api/v1/events/{event_id}/brackets",
            get(resources::list_brackets).post(resources::create_bracket),
        )
        .route(
            "/api/v1/events/{event_id}/brackets/{bracket_id}",
            axum::routing::patch(resources::update_bracket).delete(resources::delete_bracket),
        )
        .route(
            "/api/v1/events/{event_id}/challenges",
            get(resources::list_challenges).post(resources::create_challenge),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-import",
            get(challenge_source::preview_git_challenges)
                .post(challenge_source::import_git_challenges),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/webhook",
            post(challenge_source::sync::receive_push).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/syncs",
            get(challenge_source::sync::recent_syncs),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/releases/{challenge}",
            get(challenge_source::release::current_release)
                .post(challenge_source::release::publish_release)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/publication-jobs",
            get(challenge_source::publication::recent),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/publication-jobs/claim",
            post(challenge_source::publication::claim),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/publication-jobs/{job}",
            get(challenge_source::publication::status)
                .put(challenge_source::publication::complete)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-source/publication-jobs/{job}/retry",
            post(challenge_source::publication::retry),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instance",
            get(runtime::current)
                .post(runtime::request)
                .delete(runtime::stop),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instances",
            get(runtime::inventory),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/runtime-stats",
            get(runtime::statistics),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/pools/{pool_id}",
            get(runtime::pools::get)
                .put(runtime::pools::set)
                .delete(runtime::pools::reset)
                .layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/pools/{pool_id}/autoscale",
            get(runtime::scaling::get)
                .put(runtime::scaling::set)
                .delete(runtime::scaling::disable)
                .layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instances/{instance_id}",
            axum::routing::delete(runtime::stop_managed),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instances/{instance_id}/logs",
            post(runtime::logs::capture),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/shared-instance",
            post(runtime::start_shared).delete(runtime::stop_shared),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/shared-replicas",
            axum::routing::put(runtime::set_shared_replicas).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/logs/claim",
            post(runtime::logs::claim).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/logs/{request_id}",
            axum::routing::put(runtime::logs::complete).layer(DefaultBodyLimit::max(200 * 1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/claim",
            post(runtime::claim).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/health",
            post(runtime::health::claim)
                .put(runtime::health::report)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/agents",
            get(runtime::agents::list),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/agents/{agent_id}",
            axum::routing::put(runtime::agents::heartbeat).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/agents/{agent_id}/placement",
            axum::routing::put(runtime::agents::set_placement).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/{instance_id}",
            axum::routing::put(runtime::complete).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instance/access",
            post(runtime::access),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/instance/browser-access",
            post(runtime::browser_access),
        )
        .route(
            "/api/v1/events/{event_id}/runtime/{instance_id}/relay-authorize",
            post(runtime::relay_authorize).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/teams",
            get(teams::list_teams).post(teams::create_team),
        )
        .route("/api/v1/admin/teams", get(teams::list_admin_teams))
        .route(
            "/api/v1/admin/teams/{source_team_id}/members/{user_id}/transfer",
            post(teams::transfer_member_admin),
        )
        .route(
            "/api/v1/admin/teams/{source_team_id}/merge",
            post(teams::merge_team_admin),
        )
        .route("/api/v1/teams/join", post(teams::join_team))
        .route(
            "/api/v1/teams/{team_id}/captain",
            post(teams::transfer_captain),
        )
        .route("/api/v1/teams/{team_id}/invite", post(teams::rotate_invite))
        .route(
            "/api/v1/teams/{team_id}/members/{user_id}",
            axum::routing::delete(teams::remove_member),
        )
        .route(
            "/api/v1/teams/{team_id}/membership",
            axum::routing::delete(teams::leave_team),
        )
        .route(
            "/api/v1/events/{event_id}/registration",
            get(teams::event_registration)
                .put(teams::register_event)
                .delete(teams::unregister_event),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/submissions",
            post(submissions::submit_answer),
        )
        .route(
            "/api/v1/events/{event_id}/challenge-presence",
            get(presence::challenge_presence).put(presence::update_challenge_presence),
        )
        .route(
            "/api/v1/events/{event_id}/scoreboard",
            get(submissions::scoreboard),
        )
        .route(
            "/api/v1/events/{event_id}/score-history",
            get(submissions::score_history),
        )
        .route(
            "/api/v1/events/{event_id}/competitors/{competitor_kind}/{competitor_id}",
            get(profiles::competitor_profile),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/hints",
            get(submissions::list_hints),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/solves",
            get(submissions::standings::list),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/hints/{hint_id}/unlock",
            post(submissions::unlock_hint),
        )
        .route(
            "/api/v1/events/{event_id}/manual-reviews",
            get(submissions::manual_review_queue),
        )
        .route(
            "/api/v1/events/{event_id}/manual-reviews/{submission_id}",
            axum::routing::patch(submissions::review_manual_submission),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/writeup",
            get(engagement::get_writeup).put(engagement::save_writeup),
        )
        .route(
            "/api/v1/events/{event_id}/writeups",
            get(engagement::list_writeups),
        )
        .route(
            "/api/v1/events/{event_id}/writeups/{writeup_id}",
            axum::routing::patch(engagement::review_writeup),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/survey",
            post(engagement::submit_survey),
        )
        .route(
            "/api/v1/events/{event_id}/challenges/{challenge_id}/survey-summary",
            get(engagement::survey_summary),
        )
        .route("/api/v1/realtime/ws", get(realtime::websocket))
        .route("/api/v1/realtime/sse", get(realtime::sse))
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", ApiDoc::openapi()))
        .layer(middleware);
    let router = match state.telemetry.clone() {
        Some(recorder) => router.layer(axum::middleware::from_fn_with_state(
            recorder,
            telemetry::http,
        )),
        None => router,
    };
    router.with_state(state)
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "system",
    responses((status = 200, body = HealthResponse))
)]
async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        uptime_seconds: state.started_at.elapsed().as_secs(),
    })
}

#[utoipa::path(
    get,
    path = "/ready",
    tag = "system",
    responses(
        (status = 200, body = ReadinessResponse),
        (status = 503, body = ErrorBody)
    )
)]
async fn readiness(State(state): State<AppState>) -> ApiResult<Json<ReadinessResponse>> {
    state.db.ready().await.map_err(ApiError::from)?;
    Ok(Json(ReadinessResponse {
        status: "ready",
        postgres: "ready",
    }))
}

/// Returns OpenAPI 3.1 JSON for SDK and documentation generation.
pub fn openapi_json() -> serde_json::Value {
    let mut document = ApiDoc::openapi();
    document.openapi = utoipa::openapi::OpenApiVersion::Version31;
    serde_json::to_value(document).expect("OpenAPI document is serializable")
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, sync::Arc};

    use async_trait::async_trait;
    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use axum_extra::extract::cookie::Key;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use chrono::Utc;
    use ed25519_dalek::{Signer, SigningKey};
    use http_body_util::BodyExt;
    use kitsune_automation::{InProcessCache, InProcessEventBus};
    use kitsune_core::{
        DomainResult,
        identity::{ChallengeId, EventId, InstanceId, OrganizationId, UserId},
        ports::{Notification, Notifier},
        scoring::CompetitorId,
    };
    use kitsune_db::{
        MIGRATOR, PostgresStore,
        auth::AuthRepository,
        instances::{InstanceRepository, IssueReadyInstance},
    };
    use kitsune_plugins::{
        ManifestSignature, PluginBudgets, PluginCapability, PluginHost, PluginManifest,
        PluginTrustStore,
    };
    use secrecy::SecretString;
    use semver::Version;
    use sha2::{Digest, Sha256};
    use sqlx::PgPool;
    use totp_rs::{Algorithm as TotpAlgorithm, Secret, TOTP};
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::*;

    fn test_state(pool: PgPool) -> AppState {
        let store = PostgresStore::from_pool(pool.clone());
        AppState::new(
            store,
            AuthRepository::new(pool),
            AuthService::new().expect("auth"),
            TokenService::from_master_key(&[9_u8; 64]).expect("tokens"),
            Arc::new(InProcessCache::new(1_000).expect("cache")),
            Arc::new(InProcessEventBus::new(128).expect("bus")),
            Key::generate(),
            false,
        )
    }

    #[derive(Default)]
    struct RecordingNotifier {
        notifications: tokio::sync::Mutex<Vec<Notification>>,
    }

    #[async_trait]
    impl Notifier for RecordingNotifier {
        async fn notify(&self, notification: Notification) -> DomainResult<()> {
            self.notifications.lock().await.push(notification);
            Ok(())
        }
    }

    fn test_plugin_host() -> Arc<PluginHost> {
        let mut key_bytes = [0_u8; 32];
        rand::fill(&mut key_bytes);
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let mut trust = PluginTrustStore::default();
        trust
            .insert("api-test", signing_key.verifying_key())
            .expect("trust plugin publisher");
        let host = PluginHost::new(trust, PluginBudgets::default()).expect("plugin host");
        let artifact = include_str!("../../../plugins/foxfire-verifier/component.wat");
        let mut manifest = PluginManifest {
            name: "foxfire-verifier".into(),
            version: Version::new(1, 0, 0),
            artifact_sha256: hex::encode(Sha256::digest(artifact.as_bytes())),
            capabilities: BTreeSet::from([PluginCapability::ChallengeVerify]),
            challenge_kinds: BTreeSet::from(["memory-corruption".into()]),
            signature: ManifestSignature {
                key_id: "api-test".into(),
                signature: String::new(),
            },
        };
        let payload = manifest.signing_payload().expect("plugin signing payload");
        manifest.signature.signature =
            URL_SAFE_NO_PAD.encode(signing_key.sign(&payload).to_bytes());
        host.install(manifest, artifact.as_bytes())
            .expect("install test plugin");
        Arc::new(host)
    }

    #[test]
    fn generated_document_is_openapi_31() {
        assert_eq!(openapi_json()["openapi"], "3.1.0");
        assert!(openapi_json()["paths"]["/api/v1/auth/login"].is_object());
        assert!(openapi_json()["paths"]["/api/v1/notifications"].is_object());
        assert!(
            openapi_json()["paths"]["/api/v1/notifications/{notification_id}/read"].is_object()
        );
        assert!(openapi_json()["paths"]["/api/v1/admin/announcements"].is_object());
        assert!(
            openapi_json()["paths"]["/api/v1/admin/announcements/{notification_id}"].is_object()
        );
        assert!(openapi_json()["paths"]["/api/v1/events/{event_id}/divisions"].is_object());
        assert!(openapi_json()["paths"]["/api/v1/events/{event_id}/brackets"].is_object());
        assert!(
            openapi_json()["paths"]["/api/v1/auth/oidc/{organization}/{provider_key}/callback"]
                .is_object()
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn git_import_checks_revision_and_deduplicates_source_ids(pool: PgPool) {
        use crate::challenge_source::{
            GitChallenge, GitChallengeLoader, GitChallengeSource, GitVerification,
        };
        use kitsune_core::scoring::ScoringRule;

        let state = test_state(pool);
        let app = router(state.clone());
        let admin = setup_test_admin(
            &app,
            "Git import",
            "git-import",
            "Organizer",
            "organizer@git.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Practice", "practice").await;
        let event_id = event["id"].as_str().unwrap();
        let player = register_test_player(&app, "git-import", "Player", "player@git.test").await;
        let commit = "1".repeat(40);
        let loader: GitChallengeLoader = Arc::new({
            let commit = commit.clone();
            move || {
                Ok(GitChallengeSource {
                    branch: "release".into(),
                    commit: commit.clone(),
                    challenges: BTreeMap::from([(
                        "paper-trail".into(),
                        GitChallenge {
                            manifest: "paper-trail/challenge.yaml".into(),
                            name: "Paper Trail".into(),
                            category: "Warmup".into(),
                            description: "Find the repeated word.".into(),
                            delivery: "content".into(),
                            provider: None,
                            attachment_count: 0,
                            opens_at: None,
                            retires_at: None,
                            connection: None,
                            verification: GitVerification::Exact("paper-example-answer".into()),
                            hints: Vec::new(),
                            scoring: ScoringRule::Static { points: 100 },
                        },
                    )]),
                })
            }
        });
        let app = router(
            state.with_challenge_sources(BTreeMap::from([(event_id.parse().unwrap(), loader)])),
        );
        let path = format!("/api/v1/events/{event_id}/challenge-import");
        let forbidden = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&path)
                    .header(header::COOKIE, &player.cookies)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        let preview = authorized_json_request(&app, "GET", &path, &admin, None).await;
        assert_eq!(preview["challenges"][0]["status"], "new");
        assert!(!preview.to_string().contains("paper-example-answer"));
        let stale = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&path)
                    .header(header::COOKIE, &admin.cookies)
                    .header("x-csrf-token", &admin.csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::json!({"commit": "0".repeat(40)}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        let body = serde_json::json!({"commit": commit});
        let first = authorized_json_request(&app, "POST", &path, &admin, Some(body.clone())).await;
        assert_eq!(first["imported"], 1);
        let repeated = authorized_json_request(&app, "POST", &path, &admin, Some(body)).await;
        assert_eq!(repeated["imported"], 0);
        assert_eq!(repeated["skipped"], 1);
        let after = authorized_json_request(&app, "GET", &path, &admin, None).await;
        assert_eq!(after["challenges"][0]["status"], "imported");
        let catalog = authorized_json_request(
            &app,
            "GET",
            &format!("/api/v1/events/{event_id}/challenges"),
            &admin,
            None,
        )
        .await;
        assert_eq!(catalog.as_array().unwrap().len(), 1);
        assert_eq!(catalog[0]["state"], "draft");
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn managed_git_import_only_publishes_workloads_with_a_matching_release(pool: PgPool) {
        use crate::challenge_source::{
            GitChallenge, GitChallengeLoader, GitChallengeSource, GitVerification,
        };
        use kitsune_core::scoring::ScoringRule;

        let state = test_state(pool.clone());
        let app = router(state.clone());
        let admin = setup_test_admin(
            &app,
            "Managed import",
            "managed-import",
            "Owner",
            "owner@managed.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Releases", "releases").await;
        let event_id: Uuid = event["id"].as_str().unwrap().parse().unwrap();
        let commit = "a".repeat(40);
        let older = "b".repeat(40);
        let cases = [
            (
                "shared",
                "shared",
                Some((commit.as_str(), "docker")),
                "published",
            ),
            (
                "private",
                "on_demand",
                Some((commit.as_str(), "docker")),
                "published",
            ),
            ("missing", "shared", None, "draft"),
            ("old-draft", "shared", None, "draft"),
            ("stale", "shared", Some((older.as_str(), "docker")), "draft"),
            (
                "other-provider",
                "shared",
                Some((commit.as_str(), "podman")),
                "draft",
            ),
        ];
        for (id, mode, release, _) in cases {
            if let Some((revision, provider)) = release {
                sqlx::query(
                    "INSERT INTO managed_challenge_releases (id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact)
                     VALUES ($1,$2,$3,$4,repeat('a',64),$5)",
                )
                .bind(Uuid::now_v7())
                .bind(event_id)
                .bind(id)
                .bind(revision)
                .bind(serde_json::json!({"delivery":mode,"provider":provider,"pools":[{"id":"runner"}]}))
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        let loader: GitChallengeLoader = Arc::new({
            let commit = commit.clone();
            let manifest_modes = cases.map(|(id, mode, _, _)| (id, mode));
            move || {
                Ok(GitChallengeSource {
                    branch: "release".into(),
                    commit: commit.clone(),
                    challenges: manifest_modes
                        .into_iter()
                        .map(|(id, mode)| {
                            (
                                id.into(),
                                GitChallenge {
                                    manifest: format!("{id}/challenge.yml"),
                                    name: id.into(),
                                    category: "Warmup".into(),
                                    description: "Inspect the ready service.".into(),
                                    delivery: mode.into(),
                                    provider: Some("docker".into()),
                                    attachment_count: 0,
                                    opens_at: None,
                                    retires_at: None,
                                    connection: None,
                                    verification: if mode == "shared" {
                                        GitVerification::Manual
                                    } else {
                                        GitVerification::InstanceFlag
                                    },
                                    hints: Vec::new(),
                                    scoring: ScoringRule::Static { points: 100 },
                                },
                            )
                        })
                        .collect(),
                })
            }
        });
        let app = router(state.with_challenge_sources(BTreeMap::from([(event_id, loader)])));
        let path = format!("/api/v1/events/{event_id}");
        let imported = authorized_json_request(
            &app,
            "POST",
            &format!("{path}/challenge-import"),
            &admin,
            Some(serde_json::json!({"commit":commit,"publish":true})),
        )
        .await;
        assert_eq!(imported["imported"], cases.len());
        let catalog =
            authorized_json_request(&app, "GET", &format!("{path}/challenges"), &admin, None).await;
        for (id, _, _, expected) in cases {
            let row = catalog
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["name"] == id)
                .unwrap();
            assert_eq!(row["state"], expected, "{id}");
        }

        let drafts = catalog.as_array().unwrap();
        let original_id = drafts.iter().find(|row| row["name"] == "missing").unwrap()["id"].clone();
        sqlx::query("UPDATE challenge_git_imports SET source_commit = $2 WHERE event_id = $1 AND source_id = 'old-draft'")
            .bind(event_id).bind(&older).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO managed_challenge_releases (id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact)
             VALUES ($1,$2,'missing',$3,repeat('b',64),$4),($5,$2,'old-draft',$3,repeat('b',64),$4)",
        )
        .bind(Uuid::now_v7())
        .bind(event_id)
        .bind(&commit)
        .bind(serde_json::json!({"delivery":"shared","provider":"docker","pools":[{"id":"runner"}]}))
        .bind(Uuid::now_v7())
        .execute(&pool)
        .await
        .unwrap();
        let import_path = format!("{path}/challenge-import");
        let preview = authorized_json_request(&app, "GET", &import_path, &admin, None).await;
        let ready = preview["challenges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["status"] == "ready_to_publish")
            .collect::<Vec<_>>();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0]["source_id"], "missing");

        let publish = || {
            authorized_json_request(
                &app,
                "POST",
                &import_path,
                &admin,
                Some(serde_json::json!({"commit":commit,"publish":true})),
            )
        };
        let (first, second) = tokio::join!(publish(), publish());
        assert_eq!(first["imported"], 0);
        assert_eq!(second["imported"], 0);
        assert_eq!(
            first["published_drafts"].as_u64().unwrap()
                + second["published_drafts"].as_u64().unwrap(),
            1
        );

        let updated =
            authorized_json_request(&app, "GET", &format!("{path}/challenges"), &admin, None).await;
        let updated = updated.as_array().unwrap();
        assert_eq!(updated.len(), cases.len());
        let promoted = updated.iter().find(|row| row["name"] == "missing").unwrap();
        assert_eq!(promoted["id"], original_id);
        assert_eq!(promoted["state"], "published");
        assert!(
            updated
                .iter()
                .any(|row| row["name"] == "old-draft" && row["state"] == "draft")
        );
        let audited = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log WHERE event_id = $1 AND action = 'challenge.publish' AND resource_id = $2")
            .bind(event_id).bind(original_id.as_str().unwrap()).fetch_one(&pool).await.unwrap();
        assert_eq!(audited, 1);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn live_pool_limits_require_an_event_manager_and_a_published_pool(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Pool limits",
            "pool-limits",
            "Organizer",
            "admin@pools.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Pools", "pools").await;
        let event = event["id"].as_str().unwrap();
        sqlx::query(
            "INSERT INTO managed_challenge_releases (id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact)
             VALUES ($1,$2,'gateway',repeat('a',40),repeat('b',64),$3)",
        )
        .bind(Uuid::now_v7())
        .bind(event.parse::<Uuid>().unwrap())
        .bind(serde_json::json!({"pools":[{"id":"runner","provider":"docker","enabled":true,"max_active":4,"max_queued":4}]}))
        .execute(&pool)
        .await
        .unwrap();
        let path = format!("/api/v1/events/{event}/runtime/pools/runner");
        let limits = serde_json::json!({"max_active":2,"max_queued":1});
        let build = |method: &str, path: &str| {
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
        };
        let original = authorized_json_request(&app, "GET", &path, &admin, None).await;
        assert!(original["operator_limits"].is_null());
        let without_csrf = build("PUT", &path)
            .header(header::COOKIE, &admin.cookies)
            .body(Body::from(limits.to_string()))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(without_csrf).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        for (scopes, expected) in [
            (vec!["instance_manage"], StatusCode::FORBIDDEN),
            (vec!["event_manage"], StatusCode::OK),
        ] {
            let token = authorized_json_request(&app, "POST", "/api/v1/auth/tokens", &admin, Some(serde_json::json!({
                "name":"Pool verification", "scopes":scopes, "event_ids":[event], "expires_in_days":1
            }))).await;
            let token = token["token"].as_str().unwrap();
            let request = build("PUT", &path)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(limits.to_string()))
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), expected);
            if expected == StatusCode::OK {
                assert_eq!(response_json(response).await["operator_limits"], limits);
            }
        }
        let unknown = build("PUT", &format!("{path}-missing"))
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(limits.to_string()))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(unknown).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        let saved = authorized_json_request(&app, "GET", &path, &admin, None).await;
        assert_eq!(saved["operator_limits"], limits);
        let reset = authorized_json_request(&app, "DELETE", &path, &admin, None).await;
        assert!(reset["operator_limits"].is_null());
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn challenge_standings_follow_the_public_ledger(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Standings test",
            "standings",
            "First entrant",
            "first@standings.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Standings", "standings").await;
        let event = event["id"].as_str().unwrap();
        let event_id = event.parse::<Uuid>().unwrap();
        let user_id = admin.user_id.parse::<Uuid>().unwrap();
        let challenge = Uuid::new_v4();
        sqlx::query("INSERT INTO challenges (id,event_id,name,description,category,kind,state,scoring,visibility,created_at,updated_at)
            VALUES ($1,$2,'Challenge','','Testing','{\"type\":\"static_flag\"}','published','{\"kind\":\"static\",\"points\":10}',
                '{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
            .bind(challenge).bind(event_id).execute(&pool).await.unwrap();
        let catalogue = format!("/api/v1/events/{event}/challenges");
        let path = format!("{catalogue}/{challenge}/solves");
        let read = |uri: String| {
            let app = &app;
            let admin = &admin;
            async move { authorized_json_request(app, "GET", &uri, admin, None).await }
        };
        assert_eq!(read(catalogue.clone()).await[0]["solve_count"], 0);
        assert_eq!(read(path.clone()).await["total_solves"], 0);
        sqlx::query("INSERT INTO users (id,organization_id,email,email_normalized,display_name,created_at,updated_at)
            SELECT gen_random_uuid(),organization_id,n || '@standings.test',n || '@standings.test','Entrant ' || n,now(),now()
            FROM events CROSS JOIN generate_series(1,26) AS n WHERE events.id = $1")
            .bind(event_id).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO score_entries(event_id,sequence,user_id,points,reason,occurred_at,hidden_by_freeze)
            SELECT $1,row_number() OVER (ORDER BY u.email),u.id,10,$3,now(),u.id = $2
            FROM users u JOIN events e ON e.organization_id = u.organization_id WHERE e.id = $1")
            .bind(event_id).bind(user_id)
            .bind(serde_json::json!({"solve":{"challenge_id":challenge}})).execute(&pool).await.unwrap();
        let first = read(path.clone()).await;
        assert_eq!(first["total_solves"], 27);
        assert_eq!(first["entries"].as_array().unwrap().len(), 25);
        assert_eq!(first["next_after"], 25);
        assert_eq!(first["self_entry"]["rank"], 27);
        let second = read(format!("{path}?after=25")).await;
        assert_eq!(second["entries"][1]["is_self"], true);
        assert_eq!(second["entries"][1]["rank"], 27);
        assert!(second["next_after"].is_null());

        sqlx::query(
            "INSERT INTO score_entries(event_id,sequence,user_id,points,reason,occurred_at)
            VALUES ($1,28,$2,-10,'{\"reversal\":{\"entry_sequence\":1}}',now())",
        )
        .bind(event_id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE events SET scoreboard_frozen = true WHERE id = $1")
            .bind(event_id)
            .execute(&pool)
            .await
            .unwrap();
        let frozen = read(path.clone()).await;
        assert_eq!(frozen["total_solves"], 25);
        assert_eq!(frozen["frozen"], true);
        assert!(frozen["self_entry"].is_null());
        assert_eq!(read(catalogue.clone()).await[0]["solve_count"], 25);
        sqlx::query("UPDATE events SET scoreboard_hidden = true WHERE id = $1")
            .bind(event_id)
            .execute(&pool)
            .await
            .unwrap();
        let hidden = read(path.clone()).await;
        assert_eq!(hidden["hidden"], true);
        assert!(hidden["total_solves"].is_null());
        assert_eq!(hidden["entries"], serde_json::json!([]));
        assert!(read(catalogue).await[0].get("solve_count").is_none());
        sqlx::query("UPDATE challenges SET state = 'draft' WHERE id = $1")
            .bind(challenge)
            .execute(&pool)
            .await
            .unwrap();
        let request = Request::builder()
            .uri(path)
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.oneshot(request).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn challenge_agent_check_ins_are_scoped_and_expire(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Agent check-in",
            "agent-check-in",
            "Owner",
            "owner@agents.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Agent event", "agent-event").await;
        let other = create_test_event(&app, &admin, "Other event", "other-event").await;
        let event = event["id"].as_str().unwrap();
        let other = other["id"].as_str().unwrap();
        let agent = Uuid::new_v4();
        let list_path = format!("/api/v1/events/{event}/runtime/agents");
        let agent_path = format!("{list_path}/{agent}");
        let empty = authorized_json_request(&app, "GET", &list_path, &admin, None).await;
        assert_eq!(empty["agents"], serde_json::json!([]));
        let token = authorized_json_request(&app,"POST","/api/v1/auth/tokens",&admin, Some(serde_json::json!({
            "name":"Agent fixture","scopes":["instance_manage"],"event_ids":[event],"expires_in_days":1
        }))).await;
        let status =
            serde_json::json!({"provider":"docker","name":"East host","provider_reachable":true});
        let put = |path: &str, programmatic: bool, body: serde_json::Value| {
            let request = Request::builder()
                .method("PUT")
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json");
            let request = if programmatic {
                request.header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", token["token"].as_str().unwrap()),
                )
            } else {
                request
                    .header(header::COOKIE, &admin.cookies)
                    .header("x-csrf-token", &admin.csrf)
            };
            app.clone()
                .oneshot(request.body(Body::from(body.to_string())).unwrap())
        };
        assert_eq!(
            put(&agent_path, false, status.clone())
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let wrong = format!("/api/v1/events/{other}/runtime/agents/{agent}");
        assert_eq!(
            put(&wrong, true, status.clone()).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        let invalid =
            serde_json::json!({"provider":"docker","name":"bad\nname","provider_reachable":true});
        assert_eq!(
            put(&agent_path, true, invalid).await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            put(&agent_path, true, status.clone())
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let current = authorized_json_request(&app, "GET", &list_path, &admin, None).await;
        assert_eq!(current["agents"][0]["availability"], "connected");
        assert_eq!(current["agents"][0]["name"], "East host");
        let placement = format!("{agent_path}/placement");
        let pause = serde_json::json!({"accepts_placements":false});
        for _ in 0..2 {
            assert_eq!(
                put(&placement, false, pause.clone())
                    .await
                    .unwrap()
                    .status(),
                StatusCode::OK
            );
        }
        assert_eq!(
            put(&format!("{wrong}/placement"), true, pause)
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE action = 'runtime.agent.placement.update'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);

        let mut unreachable = status.clone();
        unreachable["provider_reachable"] = false.into();
        assert_eq!(
            put(&agent_path, true, unreachable).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let current = authorized_json_request(&app, "GET", &list_path, &admin, None).await;
        assert_eq!(current["agents"][0]["availability"], "engine_unreachable");
        sqlx::query(
            "UPDATE runtime_agents SET last_seen_at = now() - interval '45 seconds' WHERE id = $1",
        )
        .bind(agent)
        .execute(&pool)
        .await
        .unwrap();
        let current = authorized_json_request(&app, "GET", &list_path, &admin, None).await;
        assert_eq!(current["agents"][0]["availability"], "offline");
        assert_eq!(
            put(&agent_path, true, status).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let current = authorized_json_request(&app, "GET", &list_path, &admin, None).await;
        assert_eq!(current["agents"][0]["availability"], "connected");
        assert_eq!(current["agents"][0]["accepts_placements"], false);
        assert_eq!(current["agents"][0]["active_assignments"], 0);
        let other_path = format!("/api/v1/events/{other}/runtime/agents");
        assert_eq!(
            authorized_json_request(&app, "GET", &other_path, &admin, None).await["agents"],
            serde_json::json!([])
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn browser_tickets_are_bound_to_the_active_session_and_assigned_workload(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Browser routing",
            "browser-routing",
            "Owner",
            "owner@browser.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Workloads", "workloads").await;
        let event_id: Uuid = event["id"].as_str().unwrap().parse().unwrap();
        let user: Uuid = admin.user_id.parse().unwrap();
        let challenge = Uuid::now_v7();
        let release = Uuid::now_v7();
        let instance = Uuid::now_v7();
        let host = Uuid::now_v7();
        let event_path = format!("/api/v1/events/{event_id}");
        authorized_json_request(
            &app,
            "PATCH",
            &format!("{event_path}/state"),
            &admin,
            Some(serde_json::json!({"state":"live"})),
        )
        .await;
        authorized_json_request(
            &app,
            "PUT",
            &format!("{event_path}/registration"),
            &admin,
            Some(serde_json::json!({})),
        )
        .await;
        sqlx::query("INSERT INTO challenges(id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
             VALUES($1,$2,'Gateway','Operations','','{\"type\":\"dynamic_instance\",\"template\":\"gateway\"}',
                'published','{\"kind\":\"static\",\"points\":100}','{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
            .bind(challenge).bind(event_id).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO managed_challenge_releases(id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact)
             VALUES($1,$2,'gateway',repeat('a',40),repeat('b',64),'{\"provider\":\"docker\",\"service\":\"gateway\",\"port\":8080,\"browser\":true}')")
            .bind(release).bind(event_id).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO instances(id,event_id,challenge_id,user_id,orchestrator,template,state,connection,
             idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,runtime_agent_id)
             VALUES($1,$2,$3,$4,'docker','gateway','ready',$5,$1,now()+interval '1 hour',now(),now(),$6,'runner',$7)")
            .bind(instance).bind(event_id).bind(challenge).bind(user).bind(serde_json::json!({
                "relay_origin":"https://tcp.example.net", "browser_base":"https://play.example.net"
            })).bind(release).bind(host).execute(&pool).await.unwrap();

        let token = authorized_json_request(
            &app,
            "POST",
            "/api/v1/auth/tokens",
            &admin,
            Some(serde_json::json!({
                "name":"Runtime test","scopes":["instance_manage"],"event_ids":[event_id]
            })),
        )
        .await;
        let instance_path = format!("{event_path}/challenges/{challenge}/instance");
        let access = authorized_json_request(
            &app,
            "POST",
            &format!("{instance_path}/browser-access"),
            &admin,
            None,
        )
        .await;
        assert_eq!(
            access["launch_url"],
            format!(
                "https://{}.play.example.net/_kitsune/launch",
                instance.simple()
            )
        );
        let authorize = |agent: Uuid, browser: bool| {
            app.clone().oneshot(
            Request::post(format!("{event_path}/runtime/{instance}/relay-authorize"))
                .header(header::AUTHORIZATION,format!("Bearer {}", token["token"].as_str().unwrap()))
                .header(header::CONTENT_TYPE,"application/json")
                .body(Body::from(serde_json::json!({"agent":agent,"ticket":access["ticket"],"browser":browser}).to_string())).unwrap()
        )
        };
        assert_eq!(
            authorize(host, true).await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(
            authorize(host, false).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            authorize(Uuid::now_v7(), true).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1")
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            authorize(host, true).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn leased_gateway_checks_degrade_and_recover_only_the_assigned_workload(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Runtime health",
            "runtime-health",
            "Owner",
            "owner@runtime.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Gateways", "gateways").await;
        let event = event["id"].as_str().unwrap();
        let event_id = event.parse::<Uuid>().unwrap();
        let owner = admin.user_id.parse::<Uuid>().unwrap();
        let agent = Uuid::new_v4();
        let instance = Uuid::new_v4();
        let challenge = Uuid::new_v4();
        let release = Uuid::new_v4();
        let origin = serde_json::json!({"protocol":"tcp","transport":"websocket","relay_origin":"https://challenge.example.test"});
        sqlx::query("INSERT INTO challenges(id,event_id,name,category,description,kind,state,scoring,visibility,created_at,updated_at)
            VALUES($1,$2,'Gateway','Operations','','{\"type\":\"dynamic_instance\",\"template\":\"gateway\"}',
            'published','{\"kind\":\"static\",\"points\":100}','{\"division_ids\":[],\"prerequisites\":[]}',now(),now())")
            .bind(challenge).bind(event_id).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO managed_challenge_releases(id,event_id,challenge_source_id,source_commit,artifact_sha256,artifact)
            VALUES($1,$2,'gateway',repeat('a',40),repeat('b',64),$3)")
            .bind(release).bind(event_id).bind(serde_json::json!({"service":"gateway","port":8080,"readiness":{"type":"http","path":"/ready"}}))
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO instances(id,event_id,challenge_id,user_id,orchestrator,template,state,connection,
            idempotency_key,expires_at,created_at,updated_at,release_id,pool_id,runtime_agent_id)
            VALUES($1,$2,$3,$4,'docker','gateway','ready',$5,$1,now() + interval '1 hour',now(),now(),$6,'runner',$7)")
            .bind(instance).bind(event_id).bind(challenge).bind(owner).bind(&origin).bind(release).bind(agent)
            .execute(&pool).await.unwrap();

        let issue = |scope: &str| {
            let body = serde_json::json!({"name":"Health test","scopes":[scope],"event_ids":[event],"expires_in_days":1});
            authorized_json_request(&app, "POST", "/api/v1/auth/tokens", &admin, Some(body))
        };
        let token = issue("instance_manage").await;
        let read_only = issue("challenge_read").await;
        let path = format!("/api/v1/events/{event}/runtime/health");
        let call = |method: &str, token: Option<&serde_json::Value>, body: serde_json::Value| {
            let mut request = Request::builder()
                .method(method)
                .uri(&path)
                .header(header::CONTENT_TYPE, "application/json");
            request = match token {
                Some(token) => request.header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", token["token"].as_str().unwrap()),
                ),
                None => request
                    .header(header::COOKIE, &admin.cookies)
                    .header("x-csrf-token", &admin.csrf),
            };
            app.clone()
                .oneshot(request.body(Body::from(body.to_string())).unwrap())
        };
        let claim = serde_json::json!({"agent":agent,"provider":"docker"});
        assert_eq!(
            call("POST", None, claim.clone()).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call("POST", Some(&read_only), claim.clone())
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let wrong_host = Uuid::new_v4();
        assert_eq!(
            call(
                "POST",
                Some(&token),
                serde_json::json!({"agent":wrong_host,"provider":"docker"})
            )
            .await
            .unwrap()
            .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(
                "POST",
                Some(&token),
                serde_json::json!({"agent":agent,"provider":"podman"})
            )
            .await
            .unwrap()
            .status(),
            StatusCode::NO_CONTENT
        );

        let stats_path = format!("/api/v1/events/{event}/challenges/{challenge}/runtime-stats");
        let state = || {
            sqlx::query_as::<_, (String, Option<serde_json::Value>)>(
                "SELECT state,connection FROM instances WHERE id=$1",
            )
            .bind(instance)
            .fetch_one(&pool)
        };
        let due = || {
            sqlx::query("UPDATE instances SET runtime_health_due_at = now() WHERE id=$1")
                .bind(instance)
                .execute(&pool)
        };
        for (healthy, expected) in [(false, "ready"), (false, "unhealthy"), (true, "ready")] {
            due().await.unwrap();
            let response = call("POST", Some(&token), claim.clone()).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let work = response_json(response).await;
            assert_eq!(
                work["probes"],
                serde_json::json!([{"instance_id":instance,"service":"gateway","port":8080,"readiness":{"type":"http","path":"/ready"}}])
            );
            assert_eq!(
                call("POST", Some(&token), claim.clone())
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
            let result = serde_json::json!({"instance_id":instance,"healthy":healthy});
            let report = |reported_agent, results| serde_json::json!({"agent":reported_agent,"lease":work["lease"],"results":results});
            let duplicates = report(agent, vec![result.clone(), result.clone()]);
            assert_eq!(
                call("PUT", Some(&token), duplicates)
                    .await
                    .unwrap()
                    .status(),
                StatusCode::UNPROCESSABLE_ENTITY
            );
            let other_report = report(wrong_host, vec![result.clone()]);
            assert_eq!(
                call("PUT", Some(&token), other_report)
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
            let body = report(agent, vec![result]);
            for _ in 0..2 {
                assert_eq!(
                    call("PUT", Some(&token), body.clone())
                        .await
                        .unwrap()
                        .status(),
                    StatusCode::NO_CONTENT
                );
            }
            assert_eq!(
                state().await.unwrap(),
                (expected.into(), Some(origin.clone()))
            );
            let stats = authorized_json_request(&app, "GET", &stats_path, &admin, None).await;
            assert_eq!(stats["instances"][expected], 1);
        }
        due().await.unwrap();
        let work = response_json(call("POST", Some(&token), claim).await.unwrap()).await;
        let stop_path =
            format!("/api/v1/events/{event}/challenges/{challenge}/instances/{instance}");
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(stop_path)
                    .header(header::COOKIE, &admin.cookies)
                    .header("x-csrf-token", &admin.csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let stale = serde_json::json!({"agent":agent,"lease":work["lease"],"results":[{"instance_id":instance,"healthy":true}]});
        assert_eq!(
            call("PUT", Some(&token), stale).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(state().await.unwrap(), ("stopping".into(), None));
        let actions = sqlx::query_scalar::<_, String>("SELECT action FROM audit_log WHERE resource_id = $1 AND action IN ('instance.unhealthy','instance.ready') ORDER BY occurred_at,id")
            .bind(instance.to_string()).fetch_all(&pool).await.unwrap();
        assert_eq!(actions, ["instance.unhealthy", "instance.ready"]);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn an_agent_can_poll_a_manual_release_source_without_a_webhook(pool: PgPool) {
        let state = test_state(pool);
        let app = router(state.clone());
        let admin = setup_test_admin(
            &app,
            "Manual releases",
            "manual-releases",
            "Organizer",
            "admin@releases.test",
        )
        .await;
        let configured = create_test_event(&app, &admin, "Manual", "manual").await;
        let configured = configured["id"].as_str().unwrap();
        let unknown = Uuid::new_v4().to_string();
        let source: crate::challenge_source::GitChallengeLoader =
            Arc::new(|| panic!("Polling publication must not load the manual source"));
        let app = router(state.with_challenge_sources(BTreeMap::from([
            (configured.parse().unwrap(), source.clone()),
            (unknown.parse().unwrap(), source),
        ])));
        for (event, csrf, expected) in [
            (
                configured,
                Some(admin.csrf.as_str()),
                StatusCode::NO_CONTENT,
            ),
            (configured, None, StatusCode::FORBIDDEN),
            (
                unknown.as_str(),
                Some(admin.csrf.as_str()),
                StatusCode::NOT_FOUND,
            ),
        ] {
            let mut request = Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/events/{event}/challenge-source/publication-jobs/claim"
                ))
                .header(header::COOKIE, &admin.cookies);
            if let Some(csrf) = csrf {
                request = request.header("x-csrf-token", csrf);
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
        }
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn signed_git_pushes_are_durable_scoped_and_pinned(pool: PgPool) {
        use crate::challenge_source::sync::{GitSyncSource, process_next};
        use hmac::{Hmac, KeyInit, Mac};
        use kitsune_core::DomainError;
        use kitsune_db::challenge_sync::{SyncChanges, SyncReport};
        use sha2::Sha256;

        const SECRET: &str = "first-test-github-webhook-signing-key";
        let state = test_state(pool.clone());
        let app = router(state.clone());
        let admin = setup_test_admin(
            &app,
            "Git delivery",
            "git-delivery",
            "Organizer",
            "admin@delivery.test",
        )
        .await;
        let player =
            register_test_player(&app, "git-delivery", "Player", "player@delivery.test").await;
        let event = create_test_event(&app, &admin, "Practice", "practice").await;
        let event = event["id"].as_str().unwrap();
        let commit = "a".repeat(40);
        let previous = "b".repeat(40);
        let mirrored_tip = Arc::new(std::sync::Mutex::new(commit.clone()));
        let state = state.with_challenge_sync_sources(BTreeMap::from([(
            event.parse().unwrap(),
            GitSyncSource {
                repository_id: 123,
                branch: "release".into(),
                secret: SECRET.into(),
                tip: Arc::new({
                    let tip = Arc::clone(&mirrored_tip);
                    move || Ok(tip.lock().unwrap().clone())
                }),
                validate: Arc::new({
                    let commit = commit.clone();
                    let previous = previous.clone();
                    move |revision, before| {
                        if revision != commit {
                            return Err(DomainError::Validation(
                                "event.yml: version must be 1".into(),
                            ));
                        }
                        assert_eq!(before, Some(previous.as_str()));
                        Ok(SyncReport {
                            changes: Some(SyncChanges {
                                changed: vec!["paper-trail".into()],
                                ..SyncChanges::default()
                            }),
                            comparison_problem: None,
                            publications: vec!["paper-trail".into()],
                        })
                    }
                }),
            },
        )]));
        let app = router(state.clone());
        let hook = format!("/api/v1/events/{event}/challenge-source/webhook");
        let history = format!("/api/v1/events/{event}/challenge-source/syncs");
        let push = |reference: &str, after: &str, repo_id: i64| {
            serde_json::json!({"ref": reference, "before": previous, "after": after, "repository": {"id": repo_id}}).to_string()
        };
        let send = |payload: String, secret: &str| {
            let mut signer = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
            signer.update(payload.as_bytes());
            app.clone().oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&hook)
                    .header("x-github-event", "push")
                    .header(
                        "x-hub-signature-256",
                        format!("sha256={}", hex::encode(signer.finalize().into_bytes())),
                    )
                    .body(Body::from(payload))
                    .unwrap(),
            )
        };
        let payload = push("refs/heads/release", &commit.to_uppercase(), 123);
        assert_eq!(
            send(payload.clone(), "wrong").await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            send(push("refs/heads/release", &commit, 456), SECRET)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            send(push("refs/heads/main", &commit, 123), SECRET)
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            send(push("refs/heads/release", &"0".repeat(40), 123), SECRET)
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let initially_empty = authorized_json_request(&app, "GET", &history, &admin, None).await;
        assert_eq!(initially_empty, serde_json::json!([]));

        let (first, duplicate) =
            tokio::join!(send(payload.clone(), SECRET), send(payload.clone(), SECRET));
        let first = first.unwrap();
        let duplicate = duplicate.unwrap();
        assert_eq!(first.status(), StatusCode::ACCEPTED);
        assert_eq!(duplicate.status(), StatusCode::ACCEPTED);
        let receipt: serde_json::Value =
            serde_json::from_slice(&first.into_body().collect().await.unwrap().to_bytes()).unwrap();
        let replay: serde_json::Value =
            serde_json::from_slice(&duplicate.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(receipt, replay);
        let queued = authorized_json_request(&app, "GET", &history, &admin, None).await;
        assert_eq!(queued.as_array().unwrap().len(), 1);
        assert_eq!(queued[0]["status"], "queued");
        assert_eq!(queued[0]["id"], receipt["id"]);
        assert_eq!(queued[0]["commit"], commit);

        let forbidden = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&history)
                    .header(header::COOKIE, &player.cookies)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

        let repository = kitsune_db::challenge_sync::SyncRepository::new(&pool);
        let parsed = event.parse().unwrap();
        let token = Uuid::new_v4();
        let claimed = repository
            .claim(&[parsed], &[123], &["release"], token)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.attempts, 1);
        process_next(&state).await.unwrap();
        let running = authorized_json_request(&app, "GET", &history, &admin, None).await;
        assert_eq!(running[0]["status"], "validating");
        sqlx::query("UPDATE challenge_git_syncs SET claimed_until = now() WHERE id = $1")
            .bind(claimed.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(repository.resolve(claimed.id, token, None).await.is_err());

        let next = "c".repeat(40);
        assert_eq!(
            send(push("refs/heads/release", &next, 123), SECRET)
                .await
                .unwrap()
                .status(),
            StatusCode::ACCEPTED
        );
        let (worker_a, worker_b) = tokio::join!(process_next(&state), process_next(&state));
        worker_a.unwrap();
        worker_b.unwrap();
        let records = authorized_json_request(&app, "GET", &history, &admin, None).await;
        assert_eq!(records[0]["status"], "failed");
        assert_eq!(records[0]["problem"], "event.yml: version must be 1");
        assert_eq!(records[1]["status"], "validated");
        assert_eq!(records[1]["attempts"], 2);
        assert_eq!(
            records[1]["changes"]["changed"],
            serde_json::json!(["paper-trail"])
        );
        let replay = send(payload, SECRET).await.unwrap();
        assert_eq!(replay.status(), StatusCode::ACCEPTED);
        assert_eq!(
            authorized_json_request(&app, "GET", &history, &admin, None).await,
            records
        );
        let jobs_path = format!("/api/v1/events/{event}/challenge-source/publication-jobs");
        let claim_path = format!("{jobs_path}/claim");
        let jobs = authorized_json_request(&app, "GET", &jobs_path, &admin, None).await;
        assert_eq!(jobs.as_array().unwrap().len(), 1);
        assert_eq!(jobs[0]["challenge"], "paper-trail");
        assert_eq!(jobs[0]["source_commit"], commit);
        let request = |method: &str, path: &str, body: Body| {
            app.clone().oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header(header::COOKIE, &admin.cookies)
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("x-csrf-token", &admin.csrf)
                    .body(body)
                    .unwrap(),
            )
        };
        let lease = authorized_json_request(&app, "POST", &claim_path, &admin, None).await;
        assert_eq!(jobs[0]["id"], lease["id"]);
        assert_eq!(
            request("POST", &claim_path, Body::empty())
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let job = lease["id"].as_str().unwrap();
        let complete = format!("{jobs_path}/{job}");
        let retry_path = format!("{complete}/retry");
        assert_eq!(
            request("POST", &retry_path, Body::empty())
                .await
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
        let invalid = Body::from(
            serde_json::json!({
                "outcome": "preview_failed", "lease": Uuid::new_v4(),
            })
            .to_string(),
        );
        assert_eq!(
            request("PUT", &complete, invalid).await.unwrap().status(),
            StatusCode::CONFLICT
        );
        sqlx::query("UPDATE challenge_publication_jobs SET claimed_until = now() WHERE id = $1")
            .bind(job.parse::<Uuid>().unwrap())
            .execute(&pool)
            .await
            .unwrap();
        let retried = authorized_json_request(&app, "POST", &claim_path, &admin, None).await;
        assert_eq!(retried["id"], lease["id"]);
        assert_ne!(retried["lease"], lease["lease"]);
        let failure = Body::from(
            serde_json::json!({
                "outcome": "preview_failed", "lease": retried["lease"],
            })
            .to_string(),
        );
        assert_eq!(
            request("PUT", &complete, failure).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let jobs = authorized_json_request(&app, "GET", &jobs_path, &admin, None).await;
        assert_eq!(jobs[0]["failure"], "preview_failed");
        assert_eq!(jobs[0]["attempts"], 2);
        assert!(jobs[0]["release_id"].is_null());
        assert_eq!(
            authorized_json_request(&app, "GET", &complete, &admin, None).await,
            jobs[0]
        );
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::post(&retry_path)
                        .header(header::COOKIE, &admin.cookies)
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::post(&retry_path)
                        .header(header::COOKIE, &player.cookies)
                        .header("x-csrf-token", &player.csrf)
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        *mirrored_tip.lock().unwrap() = "d".repeat(40);
        assert_eq!(
            request("POST", &retry_path, Body::empty())
                .await
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
        *mirrored_tip.lock().unwrap() = commit.clone();
        let retry = || authorized_json_request(&app, "POST", &retry_path, &admin, None);
        let (first_retry, duplicate_retry) = tokio::join!(retry(), retry());
        assert_eq!(first_retry, duplicate_retry);
        assert_eq!(first_retry["retry_of"], job);
        assert_eq!(first_retry["source_commit"], commit);
        assert_eq!(first_retry["attempts"], 0);
        assert!(first_retry["failure"].is_null());
        assert_eq!(
            authorized_json_request(&app, "GET", &complete, &admin, None).await,
            jobs[0]
        );
        let claimed_retry = authorized_json_request(&app, "POST", &claim_path, &admin, None).await;
        assert_eq!(claimed_retry["id"], first_retry["id"]);
        assert_eq!(claimed_retry["source_commit"], commit);
        assert_ne!(claimed_retry["lease"], retried["lease"]);
        let audited: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE event_id = $1 AND action = 'challenge.publication.retry'",
        )
        .bind(parsed)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audited, 1);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn notification_feed_and_announcement_lifecycle_are_exposed(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Notification Shrine",
            "notification-shrine",
            "Announcement Keeper",
            "keeper@notification.test",
        )
        .await;
        let player = register_test_player(
            &app,
            "notification-shrine",
            "Feed Reader",
            "reader@notification.test",
        )
        .await;
        let event =
            create_test_event(&app, &admin, "Notification Event", "notification-event").await;
        let event_id = event["id"].as_str().expect("event ID");

        let announcement = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/announcements",
            &admin,
            Some(serde_json::json!({
                "event_id": event_id,
                "data": {
                    "title": "Round starts",
                    "body": "Scoring is now live."
                },
                "priority": 2,
                "expires_at": null
            })),
        )
        .await;
        let notification_id = announcement["id"]
            .as_str()
            .expect("notification ID")
            .to_owned();

        let forbidden = Request::builder()
            .uri("/api/v1/admin/announcements")
            .header(header::COOKIE, &player.cookies)
            .body(Body::empty())
            .expect("forbidden announcement request");
        let response = app
            .clone()
            .oneshot(forbidden)
            .await
            .expect("forbidden announcement response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let feed =
            authorized_json_request(&app, "GET", "/api/v1/notifications?limit=1", &player, None)
                .await;
        assert_eq!(feed["unread_count"], 1);
        assert_eq!(feed["items"][0]["id"], notification_id);
        assert!(feed["items"][0]["read_at"].is_null());

        let mark_read = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/notifications/{notification_id}/read"))
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::empty())
            .expect("mark notification read request");
        let response = app
            .clone()
            .oneshot(mark_read)
            .await
            .expect("mark notification read response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let duplicate_read = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/notifications/{notification_id}/read"))
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::empty())
            .expect("duplicate notification read request");
        let response = app
            .clone()
            .oneshot(duplicate_read)
            .await
            .expect("duplicate notification read response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let feed =
            authorized_json_request(&app, "GET", "/api/v1/notifications", &player, None).await;
        assert_eq!(feed["unread_count"], 0);
        assert!(feed["items"][0]["read_at"].is_string());

        let retract = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/admin/announcements/{notification_id}"))
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::empty())
            .expect("retract announcement request");
        let response = app
            .clone()
            .oneshot(retract)
            .await
            .expect("retract announcement response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let feed =
            authorized_json_request(&app, "GET", "/api/v1/notifications", &player, None).await;
        assert_eq!(feed["unread_count"], 0);
        assert_eq!(feed["items"].as_array().expect("feed items").len(), 0);
        let history =
            authorized_json_request(&app, "GET", "/api/v1/admin/announcements", &admin, None).await;
        assert_eq!(history[0]["id"], notification_id);
        assert!(history[0]["retracted_at"].is_string());

        let notification_audits =
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log WHERE action = ANY($1)")
                .bind(vec![
                    "announcement.create",
                    "notification.read",
                    "announcement.retract",
                ])
                .fetch_one(&pool)
                .await
                .expect("notification audit count");
        assert_eq!(notification_audits, 3);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn divisions_and_brackets_are_managed_and_assignment_safe(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Classification Shrine",
                    "organization_slug": "classification-shrine",
                    "display_name": "Tournament Keeper",
                    "email": "keeper@classification.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("setup request");
        let response = app.clone().oneshot(setup).await.expect("setup response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let admin_cookies = response_cookies(response.headers());
        let admin_session = response_json(response).await;
        let admin_csrf = admin_session["csrf_token"]
            .as_str()
            .expect("admin CSRF")
            .to_owned();

        let create_event = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Nine Tails Tournament",
                    "slug": "nine-tails-tournament",
                    "description": "Division and bracket resource coverage.",
                    "state": "draft",
                    "participation": "individual",
                    "modes": ["jeopardy"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": null
                })
                .to_string(),
            ))
            .expect("create event request");
        let response = app
            .clone()
            .oneshot(create_event)
            .await
            .expect("create event response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let event = response_json(response).await;
        let event_id = event["id"].as_str().expect("event ID");

        let create_division = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/divisions"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({"name": "Student", "position": 20}).to_string(),
            ))
            .expect("create division request");
        let response = app
            .clone()
            .oneshot(create_division)
            .await
            .expect("create division response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let division = response_json(response).await;
        let division_id = division["id"].as_str().expect("division ID");

        let duplicate_division = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/divisions"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({"name": "Student", "position": 30}).to_string(),
            ))
            .expect("duplicate division request");
        let response = app
            .clone()
            .oneshot(duplicate_division)
            .await
            .expect("duplicate division response");
        assert_eq!(response.status(), StatusCode::CONFLICT);

        let update_division = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/divisions/{division_id}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({"name": "University", "position": 10}).to_string(),
            ))
            .expect("update division request");
        let response = app
            .clone()
            .oneshot(update_division)
            .await
            .expect("update division response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await["name"], "University");

        let create_bracket = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/brackets"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({"name": "Qualifiers", "advancement_slots": 8}).to_string(),
            ))
            .expect("create bracket request");
        let response = app
            .clone()
            .oneshot(create_bracket)
            .await
            .expect("create bracket response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let bracket = response_json(response).await;
        let bracket_id = bracket["id"].as_str().expect("bracket ID");

        let update_bracket = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/brackets/{bracket_id}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", &admin_csrf)
            .body(Body::from(
                serde_json::json!({"name": "Finalists", "advancement_slots": 4}).to_string(),
            ))
            .expect("update bracket request");
        let response = app
            .clone()
            .oneshot(update_bracket)
            .await
            .expect("update bracket response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await["advancement_slots"], 4);

        let player = register_test_player(
            &app,
            "classification-shrine",
            "Bracket Runner",
            "runner@classification.test",
        )
        .await;
        let list_divisions = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/divisions"))
            .header(header::COOKIE, &player.cookies)
            .body(Body::empty())
            .expect("list divisions request");
        let response = app
            .clone()
            .oneshot(list_divisions)
            .await
            .expect("list divisions response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await[0]["name"], "University");

        let forbidden_create = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/brackets"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(
                serde_json::json!({"name": "Forbidden", "advancement_slots": 1}).to_string(),
            ))
            .expect("forbidden bracket request");
        let response = app
            .clone()
            .oneshot(forbidden_create)
            .await
            .expect("forbidden bracket response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let register = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/events/{event_id}/registration"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(
                serde_json::json!({
                    "division_id": division_id,
                    "bracket_id": bracket_id
                })
                .to_string(),
            ))
            .expect("register event request");
        let response = app
            .clone()
            .oneshot(register)
            .await
            .expect("register event response");
        assert_eq!(response.status(), StatusCode::OK);

        for uri in [
            format!("/api/v1/events/{event_id}/divisions/{division_id}"),
            format!("/api/v1/events/{event_id}/brackets/{bracket_id}"),
        ] {
            let request = Request::builder()
                .method("DELETE")
                .uri(uri)
                .header(header::COOKIE, &admin_cookies)
                .header("x-csrf-token", &admin_csrf)
                .body(Body::empty())
                .expect("assigned classification delete request");
            let response = app
                .clone()
                .oneshot(request)
                .await
                .expect("assigned classification delete response");
            assert_eq!(response.status(), StatusCode::CONFLICT);
        }

        let unregister = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/events/{event_id}/registration"))
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::empty())
            .expect("unregister event request");
        let response = app
            .clone()
            .oneshot(unregister)
            .await
            .expect("unregister event response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        for uri in [
            format!("/api/v1/events/{event_id}/divisions/{division_id}"),
            format!("/api/v1/events/{event_id}/brackets/{bracket_id}"),
        ] {
            let request = Request::builder()
                .method("DELETE")
                .uri(uri)
                .header(header::COOKIE, &admin_cookies)
                .header("x-csrf-token", &admin_csrf)
                .body(Body::empty())
                .expect("classification delete request");
            let response = app
                .clone()
                .oneshot(request)
                .await
                .expect("classification delete response");
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
        }

        let actions = sqlx::query_scalar!(
            r#"
            SELECT action
            FROM audit_log
            WHERE action LIKE 'division.%' OR action LIKE 'bracket.%'
            ORDER BY action
            "#,
        )
        .fetch_all(&pool)
        .await
        .expect("classification audit actions");
        assert_eq!(
            actions,
            vec![
                "bracket.create",
                "bracket.delete",
                "bracket.update",
                "division.create",
                "division.delete",
                "division.update",
            ]
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn audit_history_is_filtered_paginated_authorized_and_immutable(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Audit Shrine",
            "audit-shrine",
            "Trail Keeper",
            "keeper@audit.test",
        )
        .await;
        let event = create_test_event(&app, &admin, "Fox Trail", "fox-trail").await;
        let event_id = event["id"].as_str().expect("event ID");

        let schedule = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/state"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(
                serde_json::json!({"state": "scheduled"}).to_string(),
            ))
            .expect("event schedule request");
        let response = app
            .clone()
            .oneshot(schedule)
            .await
            .expect("event schedule response");
        assert_eq!(response.status(), StatusCode::OK);

        let first_page = Request::builder()
            .uri("/api/v1/audit?limit=1")
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .expect("first audit page request");
        let response = app
            .clone()
            .oneshot(first_page)
            .await
            .expect("first audit page response");
        assert_eq!(response.status(), StatusCode::OK);
        let first_page = response_json(response).await;
        assert_eq!(first_page["entries"].as_array().expect("entries").len(), 1);
        assert_eq!(first_page["entries"][0]["action"], "event.state.change");
        let first_id = first_page["entries"][0]["id"]
            .as_str()
            .expect("first audit ID");
        let next_cursor = first_page["next_cursor"]
            .as_str()
            .expect("next audit cursor");

        let second_page = Request::builder()
            .uri(format!("/api/v1/audit?limit=1&cursor={next_cursor}"))
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .expect("second audit page request");
        let response = app
            .clone()
            .oneshot(second_page)
            .await
            .expect("second audit page response");
        assert_eq!(response.status(), StatusCode::OK);
        let second_page = response_json(response).await;
        assert_eq!(second_page["entries"][0]["action"], "event.create");
        assert_ne!(second_page["entries"][0]["id"], first_id);
        assert!(second_page["next_cursor"].is_null());

        let filtered = Request::builder()
            .uri(format!(
                "/api/v1/audit?action=event.create&event_id={event_id}"
            ))
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .expect("filtered audit request");
        let response = app
            .clone()
            .oneshot(filtered)
            .await
            .expect("filtered audit response");
        assert_eq!(response.status(), StatusCode::OK);
        let filtered = response_json(response).await;
        assert_eq!(filtered["entries"].as_array().expect("entries").len(), 1);
        assert_eq!(filtered["entries"][0]["resource_type"], "event");

        let invalid_cursor = Request::builder()
            .uri("/api/v1/audit?cursor=not%2Bbase64")
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .expect("invalid cursor request");
        let response = app
            .clone()
            .oneshot(invalid_cursor)
            .await
            .expect("invalid cursor response");
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let player =
            register_test_player(&app, "audit-shrine", "Curious Player", "player@audit.test").await;
        let forbidden = Request::builder()
            .uri("/api/v1/audit")
            .header(header::COOKIE, &player.cookies)
            .body(Body::empty())
            .expect("forbidden audit request");
        let response = app
            .clone()
            .oneshot(forbidden)
            .await
            .expect("forbidden audit response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let update_error = sqlx::query!("UPDATE audit_log SET action = 'tampered'")
            .execute(&pool)
            .await
            .expect_err("audit update must fail");
        assert_eq!(
            update_error
                .as_database_error()
                .and_then(sqlx::error::DatabaseError::code)
                .as_deref(),
            Some("55000")
        );
        sqlx::query!("DELETE FROM audit_log")
            .execute(&pool)
            .await
            .expect_err("audit deletion must fail");
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn identity_roles_and_scoped_grants_preserve_administrator_access(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let admin = setup_test_admin(
            &app,
            "Access Shrine",
            "access-shrine",
            "Access Keeper",
            "keeper@access.test",
        )
        .await;
        let player =
            register_test_player(&app, "access-shrine", "Trail Author", "author@access.test").await;
        let event = create_test_event(&app, &admin, "Scoped Trail", "scoped-trail").await;
        let event_id = event["id"].as_str().expect("event ID");

        let forbidden = Request::builder()
            .uri("/api/v1/admin/users")
            .header(header::COOKIE, &player.cookies)
            .body(Body::empty())
            .expect("player user-list request");
        assert_eq!(
            app.clone()
                .oneshot(forbidden)
                .await
                .expect("player user-list response")
                .status(),
            StatusCode::FORBIDDEN
        );

        let users = authorized_json_request(&app, "GET", "/api/v1/admin/users", &admin, None).await;
        assert_eq!(users.as_array().expect("managed users").len(), 2);

        let role = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/roles",
            &admin,
            Some(serde_json::json!({
                "key": "challenge_reviewer",
                "name": "Challenge Reviewer",
                "permissions": ["submission_manage", "challenge_read", "submission_manage"]
            })),
        )
        .await;
        let role_id = role["id"].as_str().expect("custom role ID");
        assert_eq!(
            role["permissions"],
            serde_json::json!(["challenge_read", "submission_manage"])
        );

        let grant = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/role-grants",
            &admin,
            Some(serde_json::json!({
                "user_id": player.user_id,
                "role_id": role_id,
                "event_id": event_id,
                "team_id": null
            })),
        )
        .await;
        let grant_id = grant["id"].as_str().expect("grant ID");
        assert_eq!(grant["event_id"], event_id);

        let duplicate_grant = Request::builder()
            .method("POST")
            .uri("/api/v1/admin/role-grants")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(
                serde_json::json!({
                    "user_id": player.user_id,
                    "role_id": role_id,
                    "event_id": event_id,
                    "team_id": null
                })
                .to_string(),
            ))
            .expect("duplicate grant request");
        assert_eq!(
            app.clone()
                .oneshot(duplicate_grant)
                .await
                .expect("duplicate grant response")
                .status(),
            StatusCode::CONFLICT
        );

        for (uri, expected) in [
            (
                format!("/api/v1/admin/roles/{role_id}"),
                StatusCode::CONFLICT,
            ),
            (
                format!("/api/v1/admin/role-grants/{grant_id}"),
                StatusCode::NO_CONTENT,
            ),
            (
                format!("/api/v1/admin/roles/{role_id}"),
                StatusCode::NO_CONTENT,
            ),
        ] {
            let request = Request::builder()
                .method("DELETE")
                .uri(uri)
                .header(header::COOKIE, &admin.cookies)
                .header("x-csrf-token", &admin.csrf)
                .body(Body::empty())
                .expect("authorization delete request");
            assert_eq!(
                app.clone()
                    .oneshot(request)
                    .await
                    .expect("authorization delete response")
                    .status(),
                expected
            );
        }

        let identity_role = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/roles",
            &admin,
            Some(serde_json::json!({
                "key": "identity_operator",
                "name": "Identity Operator",
                "permissions": ["identity_manage"]
            })),
        )
        .await;
        let identity_role_id = identity_role["id"].as_str().expect("identity role ID");
        let identity_grant = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/role-grants",
            &admin,
            Some(serde_json::json!({
                "user_id": player.user_id,
                "role_id": identity_role_id,
                "event_id": null,
                "team_id": null
            })),
        )
        .await;
        let identity_grant_id = identity_grant["id"].as_str().expect("identity grant ID");
        let roles_for_identity_operator =
            authorized_json_request(&app, "GET", "/api/v1/admin/roles", &player, None).await;
        let super_role_id = roles_for_identity_operator
            .as_array()
            .expect("roles for identity operator")
            .iter()
            .find(|role| role["key"] == "super_admin")
            .and_then(|role| role["id"].as_str())
            .expect("super-admin role ID");
        let grants_for_identity_operator =
            authorized_json_request(&app, "GET", "/api/v1/admin/role-grants", &player, None).await;
        let platform_grant_id = grants_for_identity_operator
            .as_array()
            .expect("grants for identity operator")
            .iter()
            .find(|grant| grant["role_key"] == "super_admin")
            .and_then(|grant| grant["id"].as_str())
            .expect("platform grant ID");

        let escalate = Request::builder()
            .method("POST")
            .uri("/api/v1/admin/role-grants")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(
                serde_json::json!({
                    "user_id": player.user_id,
                    "role_id": super_role_id,
                    "event_id": null,
                    "team_id": null
                })
                .to_string(),
            ))
            .expect("platform escalation request");
        assert_eq!(
            app.clone()
                .oneshot(escalate)
                .await
                .expect("platform escalation response")
                .status(),
            StatusCode::FORBIDDEN
        );

        let edit_platform_manager = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/admin/users/{}", admin.user_id))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(
                serde_json::json!({
                    "display_name": "Access Keeper",
                    "email_verified": true,
                    "disabled": false,
                    "custom_fields": {}
                })
                .to_string(),
            ))
            .expect("platform manager edit request");
        assert_eq!(
            app.clone()
                .oneshot(edit_platform_manager)
                .await
                .expect("platform manager edit response")
                .status(),
            StatusCode::FORBIDDEN
        );

        let revoke_platform = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/admin/role-grants/{platform_grant_id}"))
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::empty())
            .expect("platform grant revoke request");
        assert_eq!(
            app.clone()
                .oneshot(revoke_platform)
                .await
                .expect("platform grant revoke response")
                .status(),
            StatusCode::FORBIDDEN
        );

        for uri in [
            format!("/api/v1/admin/role-grants/{identity_grant_id}"),
            format!("/api/v1/admin/roles/{identity_role_id}"),
        ] {
            let request = Request::builder()
                .method("DELETE")
                .uri(uri)
                .header(header::COOKIE, &admin.cookies)
                .header("x-csrf-token", &admin.csrf)
                .body(Body::empty())
                .expect("identity operator cleanup request");
            assert_eq!(
                app.clone()
                    .oneshot(request)
                    .await
                    .expect("identity operator cleanup response")
                    .status(),
                StatusCode::NO_CONTENT
            );
        }

        let created_user = authorized_json_request(
            &app,
            "POST",
            "/api/v1/admin/users",
            &admin,
            Some(serde_json::json!({
                "email": "created@access.test",
                "display_name": "Created Player",
                "password": "another correct foxfire battery",
                "email_verified": true,
                "custom_fields": {"school": "Inari Academy"}
            })),
        )
        .await;
        assert_eq!(created_user["email_verified"], true);
        assert!(created_user.get("password").is_none());
        let created_id = created_user["id"].as_str().expect("created user ID");
        let password_hash = sqlx::query_scalar!(
            "SELECT password_hash FROM users WHERE id = $1",
            Uuid::parse_str(created_id).expect("created user UUID"),
        )
        .fetch_one(&pool)
        .await
        .expect("created password query")
        .expect("created password hash");
        assert!(password_hash.starts_with("$argon2id$"));
        assert!(!password_hash.contains("another correct foxfire battery"));

        let self_disable = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/admin/users/{}", admin.user_id))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(
                serde_json::json!({
                    "display_name": "Access Keeper",
                    "email_verified": true,
                    "disabled": true,
                    "custom_fields": {}
                })
                .to_string(),
            ))
            .expect("self disable request");
        assert_eq!(
            app.clone()
                .oneshot(self_disable)
                .await
                .expect("self disable response")
                .status(),
            StatusCode::CONFLICT
        );

        let disabled = authorized_json_request(
            &app,
            "PATCH",
            &format!("/api/v1/admin/users/{}", player.user_id),
            &admin,
            Some(serde_json::json!({
                "display_name": "Trail Author",
                "email_verified": true,
                "disabled": true,
                "custom_fields": {"reviewed": true}
            })),
        )
        .await;
        assert_eq!(disabled["disabled"], true);
        let expired_session = Request::builder()
            .uri("/api/v1/auth/session")
            .header(header::COOKIE, &player.cookies)
            .body(Body::empty())
            .expect("disabled session request");
        assert_eq!(
            app.clone()
                .oneshot(expired_session)
                .await
                .expect("disabled session response")
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let roles = authorized_json_request(&app, "GET", "/api/v1/admin/roles", &admin, None).await;
        let super_role = roles
            .as_array()
            .expect("roles")
            .iter()
            .find(|role| role["key"] == "super_admin")
            .expect("super-admin role");
        let built_in_update = Request::builder()
            .method("PUT")
            .uri(format!(
                "/api/v1/admin/roles/{}",
                super_role["id"].as_str().expect("super role ID")
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(
                serde_json::json!({
                    "key": "super_admin",
                    "name": "Changed",
                    "permissions": ["audit_read"]
                })
                .to_string(),
            ))
            .expect("built-in role update request");
        assert_eq!(
            app.clone()
                .oneshot(built_in_update)
                .await
                .expect("built-in role update response")
                .status(),
            StatusCode::CONFLICT
        );

        let grants =
            authorized_json_request(&app, "GET", "/api/v1/admin/role-grants", &admin, None).await;
        let platform_grant = grants
            .as_array()
            .expect("grants")
            .iter()
            .find(|grant| grant["role_key"] == "super_admin")
            .expect("platform grant");
        let revoke_last_platform = Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/admin/role-grants/{}",
                platform_grant["id"].as_str().expect("platform grant ID")
            ))
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::empty())
            .expect("last platform grant revoke request");
        assert_eq!(
            app.clone()
                .oneshot(revoke_last_platform)
                .await
                .expect("last platform grant revoke response")
                .status(),
            StatusCode::CONFLICT
        );

        let actions = sqlx::query_scalar!(
            r#"
            SELECT action
            FROM audit_log
            WHERE action LIKE 'authorization.%' OR action LIKE 'identity.user.%'
            ORDER BY action
            "#,
        )
        .fetch_all(&pool)
        .await
        .expect("identity administration audit actions");
        assert!(actions.contains(&"authorization.role.create".to_owned()));
        assert!(actions.contains(&"authorization.grant.create".to_owned()));
        assert!(actions.contains(&"authorization.grant.revoke".to_owned()));
        assert!(actions.contains(&"authorization.role.delete".to_owned()));
        assert!(actions.contains(&"identity.user.create".to_owned()));
        assert!(actions.contains(&"identity.user.update".to_owned()));
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn setup_session_csrf_and_logout_are_end_to_end(pool: PgPool) {
        let app = router(test_state(pool));
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Night Shrine",
                    "organization_slug": "night-shrine",
                    "display_name": "Organizer",
                    "email": "organizer@example.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(setup).await.expect("setup response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let cookies = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(|value| value.split(';').next())
            .collect::<Vec<_>>()
            .join("; ");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let session: serde_json::Value = serde_json::from_slice(&body).expect("session JSON");
        let csrf = session["csrf_token"].as_str().expect("CSRF").to_owned();
        assert_eq!(session["user"]["email"], "organizer@example.test");

        let current = Request::builder()
            .uri("/api/v1/auth/session")
            .header(header::COOKIE, &cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(current)
            .await
            .expect("session response");
        assert_eq!(response.status(), StatusCode::OK);

        let without_csrf = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/logout")
            .header(header::COOKIE, &cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(without_csrf)
            .await
            .expect("logout response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let logout = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/logout")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(logout).await.expect("logout response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let revoked = Request::builder()
            .uri("/api/v1/auth/session")
            .header(header::COOKIE, cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.oneshot(revoked).await.expect("revoked response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn api_tokens_are_digest_only_scoped_and_revocable(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Token Shrine",
                    "organization_slug": "token-shrine",
                    "display_name": "Token Keeper",
                    "email": "keeper@example.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("setup request");
        let response = app.clone().oneshot(setup).await.expect("setup response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("setup body")
            .to_bytes();
        let session: serde_json::Value = serde_json::from_slice(&body).expect("session JSON");
        let csrf = session["csrf_token"].as_str().expect("CSRF token");

        let create_event = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Scoped Token Trials",
                    "slug": "scoped-token-trials",
                    "description": "An event used to prove API token boundaries.",
                    "state": "draft",
                    "participation": "individual",
                    "modes": ["jeopardy"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": null
                })
                .to_string(),
            ))
            .expect("event request");
        let response = app
            .clone()
            .oneshot(create_event)
            .await
            .expect("event response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("event body")
            .to_bytes();
        let event: serde_json::Value = serde_json::from_slice(&body).expect("event JSON");
        let event_id = event["id"].as_str().expect("event ID");

        let create_token = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/tokens")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Challenge reader",
                    "scopes": ["challenge_read"],
                    "event_ids": [event_id],
                    "expires_in_days": 7
                })
                .to_string(),
            ))
            .expect("token request");
        let response = app
            .clone()
            .oneshot(create_token)
            .await
            .expect("token response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("token body")
            .to_bytes();
        let created: serde_json::Value = serde_json::from_slice(&body).expect("token JSON");
        let token_id = created["id"].as_str().expect("token ID");
        let token = created["token"].as_str().expect("token value");
        assert!(token.starts_with("v4.local."));
        assert_eq!(created["scopes"], serde_json::json!(["challenge_read"]));
        assert_eq!(created["event_ids"], serde_json::json!([event_id]));

        let stored_digest = sqlx::query_scalar!(
            "SELECT token_digest FROM api_tokens WHERE id = $1",
            Uuid::parse_str(token_id).expect("token UUID"),
        )
        .fetch_one(&pool)
        .await
        .expect("stored token digest");
        assert_eq!(stored_digest, Sha256::digest(token.as_bytes()).as_slice());
        assert_ne!(stored_digest, token.as_bytes());

        let authorized = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("authorized request");
        let response = app
            .clone()
            .oneshot(authorized)
            .await
            .expect("authorized response");
        assert_eq!(response.status(), StatusCode::OK);

        let outside_event_resource = Request::builder()
            .uri("/api/v1/events")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("organization request");
        let response = app
            .clone()
            .oneshot(outside_event_resource)
            .await
            .expect("organization response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let outside_permission = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/scoreboard"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("scoreboard request");
        let response = app
            .clone()
            .oneshot(outside_permission)
            .await
            .expect("scoreboard response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let revoke = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/auth/tokens/{token_id}"))
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::empty())
            .expect("revoke request");
        let response = app.clone().oneshot(revoke).await.expect("revoke response");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let revoked = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("revoked request");
        let response = app.oneshot(revoked).await.expect("revoked response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let token_audit_count = sqlx::query_scalar!(
            r#"
            SELECT count(*) AS "count!"
            FROM audit_log
            WHERE resource_type = 'api_token'
            "#,
        )
        .fetch_one(&pool)
        .await
        .expect("token audit count");
        let token_event_count = sqlx::query_scalar!(
            r#"
            SELECT count(*) AS "count!"
            FROM event_outbox
            WHERE kind = 'auth.api_token.changed'
            "#,
        )
        .fetch_one(&pool)
        .await
        .expect("token outbox count");
        assert_eq!(token_audit_count, 2);
        assert_eq!(token_event_count, 2);
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn websocket_and_sse_deliver_only_authorized_tenant_events(pool: PgPool) {
        use futures::StreamExt as _;
        use kitsune_core::{EventEnvelope, events::DomainEvent};
        use tokio_tungstenite::{
            connect_async,
            tungstenite::{Error, client::IntoClientRequest},
        };

        async fn read_sse_frame(mut response: reqwest::Response) -> String {
            let mut frame = Vec::new();
            while !frame.ends_with(b"\n\n") {
                frame.extend_from_slice(&response.chunk().await.unwrap().expect("open SSE stream"));
            }
            String::from_utf8(frame).unwrap()
        }

        let recorder = metrics_exporter_prometheus::PrometheusBuilder::new()
            .set_buckets(&[0.1, 0.25, 1.0])
            .unwrap()
            .build_recorder();
        let scrape = recorder.handle();
        let state = test_state(pool).with_metrics(recorder);
        let bus = state.event_bus.clone();
        let app = router(state);
        let admin = setup_test_admin(
            &app,
            "Realtime Shrine",
            "realtime-shrine",
            "Organizer",
            "realtime@example.test",
        )
        .await;
        let request = Request::builder()
            .uri("/api/v1/auth/session")
            .header(header::COOKIE, &admin.cookies)
            .body(Body::empty())
            .unwrap();
        let session = response_json(app.clone().oneshot(request).await.unwrap()).await;
        let organization_id: OrganizationId =
            serde_json::from_value(session["user"]["organization_id"].clone()).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let websocket = format!("ws://{address}/api/v1/realtime/ws");
        let stream = format!("http://{address}/api/v1/realtime/sse");
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();

        assert!(
            matches!(connect_async(&websocket).await, Err(Error::Http(response)) if response.status() == StatusCode::UNAUTHORIZED)
        );
        assert_eq!(
            client.get(&stream).send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let mut request = (&websocket).into_client_request().unwrap();
        request
            .headers_mut()
            .insert(header::COOKIE, admin.cookies.parse().unwrap());
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("http://subdomain.localhost:3000"),
        );
        assert!(
            matches!(connect_async(request.clone()).await, Err(Error::Http(response)) if response.status() == StatusCode::FORBIDDEN)
        );
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:3000"),
        );
        let (mut socket, upgrade) = connect_async(request).await.unwrap();
        assert_eq!(upgrade.status(), StatusCode::SWITCHING_PROTOCOLS);
        let sse = client
            .get(&stream)
            .header(header::COOKIE, &admin.cookies)
            .send()
            .await
            .unwrap();
        let browser_sse = client
            .get(format!("{stream}?format=message"))
            .header(header::COOKIE, admin.cookies)
            .send()
            .await
            .unwrap();
        assert_eq!(sse.status(), StatusCode::OK);
        assert_eq!(browser_sse.status(), StatusCode::OK);
        assert_eq!(sse.headers()[header::CONTENT_TYPE], "text/event-stream");
        assert!(
            scrape
                .render()
                .contains("kitsune_realtime_connections{transport=\"sse\"} 2")
        );

        let event_id = EventId::new();
        let private_path =
            format!("http://{address}/api/v1/events/{event_id}/challenges?sample=private-query");
        assert_eq!(
            client.get(private_path).send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let envelope = |organization_id| {
            EventEnvelope::new(
                organization_id,
                Some(event_id),
                None,
                Uuid::now_v7(),
                Utc::now(),
                DomainEvent::EventChanged { event_id },
            )
        };
        let other_tenant = envelope(OrganizationId::new());
        let expected = envelope(organization_id);
        bus.publish(other_tenant).await.unwrap();
        bus.publish(expected.clone()).await.unwrap();

        let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let received: EventEnvelope = serde_json::from_str(message.to_text().unwrap()).unwrap();
        assert_eq!(received, expected);

        let named = read_sse_frame(sse).await;
        let browser = read_sse_frame(browser_sse).await;
        assert!(named.lines().any(|line| line == "event: event.changed"));
        assert!(!browser.lines().any(|line| line.starts_with("event:")));
        let id = format!("id: {}", expected.id);
        for frame in [named, browser] {
            assert!(frame.lines().any(|line| line == id));
            let data = frame
                .lines()
                .find_map(|line| line.strip_prefix("data: "))
                .unwrap();
            let received: EventEnvelope = serde_json::from_str(data).unwrap();
            assert_eq!(received, expected);
        }
        let samples = scrape.render();
        assert!(
            samples.contains("kitsune_realtime_dispatched_events_total{transport=\"websocket\"} 1")
        );
        assert!(samples.contains("kitsune_realtime_dispatched_events_total{transport=\"sse\"} 2"));
        assert!(samples.contains("kitsune_http_response_seconds_bucket{kind=\"read\",le=\"0.1\"}"));
        assert!(
            samples
                .lines()
                .any(|line| line.starts_with("kitsune_http_requests_total{")
                    && line.contains("route=\"/api/v1/events/{event_id}/challenges\""))
        );
        assert!(!samples.contains(&event_id.0.to_string()));
        assert!(!samples.contains(&organization_id.0.to_string()));
        assert!(!samples.contains("?format="));
        assert!(!samples.contains("private-query"));
        server.abort();
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn registration_totp_and_session_management_are_end_to_end(pool: PgPool) {
        let notifier = Arc::new(RecordingNotifier::default());
        let app = router(test_state(pool).with_notifier(notifier.clone()));
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Foxfire League",
                    "organization_slug": "foxfire",
                    "display_name": "Owner",
                    "email": "owner@example.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(setup).await.expect("setup");
        let cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let session: serde_json::Value = serde_json::from_slice(&body).expect("session");
        let csrf = session["csrf_token"].as_str().expect("csrf");

        let register = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "foxfire",
                    "display_name": "Player One",
                    "email": "player@example.test",
                    "password": "another correct foxfire secret"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(register).await.expect("register");
        assert_eq!(response.status(), StatusCode::CREATED);
        let verification_token = {
            let notifications = notifier.notifications.lock().await;
            assert_eq!(notifications.len(), 1);
            assert_eq!(notifications[0].template, "auth.email_verification");
            assert_eq!(notifications[0].recipient, "player@example.test");
            notification_token(&notifications[0], "/verify-email")
        };
        let verify = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/email/verify")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({"token": verification_token}).to_string(),
            ))
            .expect("verification request");
        assert_eq!(
            app.clone()
                .oneshot(verify)
                .await
                .expect("verify email")
                .status(),
            StatusCode::NO_CONTENT
        );

        let recovery = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/recovery")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "foxfire",
                    "email": "player@example.test"
                })
                .to_string(),
            ))
            .expect("recovery request");
        assert_eq!(
            app.clone()
                .oneshot(recovery)
                .await
                .expect("start recovery")
                .status(),
            StatusCode::ACCEPTED
        );
        let recovery_token = {
            let notifications = notifier.notifications.lock().await;
            assert_eq!(notifications.len(), 2);
            assert_eq!(notifications[1].template, "auth.account_recovery");
            assert_eq!(notifications[1].recipient, "player@example.test");
            notification_token(&notifications[1], "/recover")
        };

        let complete_recovery = || {
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/recovery/complete")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "token": &recovery_token,
                        "password": "replacement foxfire account secret"
                    })
                    .to_string(),
                ))
                .expect("complete recovery request")
        };
        assert_eq!(
            app.clone()
                .oneshot(complete_recovery())
                .await
                .expect("complete recovery")
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            app.clone()
                .oneshot(complete_recovery())
                .await
                .expect("replay recovery")
                .status(),
            StatusCode::NOT_FOUND
        );
        let recovered_login = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "foxfire",
                    "email": "player@example.test",
                    "password": "replacement foxfire account secret"
                })
                .to_string(),
            ))
            .expect("recovered login request");
        assert_eq!(
            app.clone()
                .oneshot(recovered_login)
                .await
                .expect("recovered login")
                .status(),
            StatusCode::OK
        );

        let unknown_recovery = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/recovery")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "foxfire",
                    "email": "unknown@example.test"
                })
                .to_string(),
            ))
            .expect("unknown recovery request");
        assert_eq!(
            app.clone()
                .oneshot(unknown_recovery)
                .await
                .expect("start unknown recovery")
                .status(),
            StatusCode::ACCEPTED
        );
        assert_eq!(notifier.notifications.lock().await.len(), 2);

        let start = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/mfa/totp/start")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(start).await.expect("start TOTP");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let enrollment: serde_json::Value = serde_json::from_slice(&body).expect("enrollment");
        let secret = Secret::Encoded(
            enrollment["secret"]
                .as_str()
                .expect("encoded secret")
                .to_owned(),
        )
        .to_bytes()
        .expect("decode secret");
        let generator = TOTP::new(
            TotpAlgorithm::SHA1,
            6,
            1,
            30,
            secret,
            Some("Kitsune".into()),
            "owner@example.test".into(),
        )
        .expect("TOTP");
        let code = generator.generate_current().expect("current code");
        let confirm = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/mfa/totp/confirm")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::from(serde_json::json!({"code": code}).to_string()))
            .expect("request");
        let response = app.clone().oneshot(confirm).await.expect("confirm TOTP");
        assert_eq!(response.status(), StatusCode::OK);

        let logout = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/logout")
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", csrf)
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            app.clone().oneshot(logout).await.expect("logout").status(),
            StatusCode::NO_CONTENT
        );

        let missing_mfa = local_login(None);
        let response = app.clone().oneshot(missing_mfa).await.expect("login");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let error: serde_json::Value = serde_json::from_slice(&body).expect("error");
        assert_eq!(error["code"], "mfa_required");

        let response = app
            .clone()
            .oneshot(local_login(Some(
                generator.generate_current().expect("current code"),
            )))
            .await
            .expect("MFA login");
        assert_eq!(response.status(), StatusCode::OK);
        let login_cookies = response_cookies(response.headers());
        let sessions = Request::builder()
            .uri("/api/v1/auth/sessions")
            .header(header::COOKIE, login_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.oneshot(sessions).await.expect("sessions");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let sessions: serde_json::Value = serde_json::from_slice(&body).expect("sessions");
        assert_eq!(sessions.as_array().expect("array").len(), 1);
        assert_eq!(sessions[0]["current"], true);
    }

    fn notification_token(notification: &Notification, expected_path: &str) -> String {
        let action_url = notification
            .data
            .get("action_url")
            .expect("notification action URL");
        let action_url = url::Url::parse(action_url).expect("valid notification action URL");
        assert_eq!(
            action_url.origin().ascii_serialization(),
            "http://localhost:3000"
        );
        assert_eq!(action_url.path(), expected_path);
        action_url
            .query_pairs()
            .find_map(|(key, value)| (key == "token").then(|| value.into_owned()))
            .expect("notification token")
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn team_administration_is_rbac_csrf_and_audit_guarded(pool: PgPool) {
        let app = router(test_state(pool.clone()));
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Team Operations",
                    "organization_slug": "team-operations",
                    "display_name": "Organizer",
                    "email": "organizer@example.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("setup request");
        let response = app.clone().oneshot(setup).await.expect("setup response");
        let admin_cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("setup body")
            .to_bytes();
        let admin_session: serde_json::Value = serde_json::from_slice(&body).expect("session");
        let admin_csrf = admin_session["csrf_token"].as_str().expect("admin CSRF");

        let first = register_test_player(
            &app,
            "team-operations",
            "First Captain",
            "first@example.test",
        )
        .await;
        let second = register_test_player(
            &app,
            "team-operations",
            "Second Member",
            "second@example.test",
        )
        .await;
        let third = register_test_player(
            &app,
            "team-operations",
            "Target Captain",
            "third@example.test",
        )
        .await;

        let source = create_test_team(&app, &first, "Source Operators").await;
        let target = create_test_team(&app, &third, "Target Operators").await;
        join_test_team(
            &app,
            &second,
            source["invite_code"].as_str().expect("invite code"),
        )
        .await;
        let source_id = source["team"]["id"].as_str().expect("source team ID");
        let target_id = target["team"]["id"].as_str().expect("target team ID");

        let forbidden_list = Request::builder()
            .uri("/api/v1/admin/teams")
            .header(header::COOKIE, &first.cookies)
            .body(Body::empty())
            .expect("forbidden list request");
        assert_eq!(
            app.clone()
                .oneshot(forbidden_list)
                .await
                .expect("forbidden list response")
                .status(),
            StatusCode::FORBIDDEN
        );

        let admin_list = Request::builder()
            .uri("/api/v1/admin/teams")
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("admin list request");
        let response = app
            .clone()
            .oneshot(admin_list)
            .await
            .expect("admin list response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("admin list body")
            .to_bytes();
        let teams: serde_json::Value = serde_json::from_slice(&body).expect("team list");
        assert_eq!(teams.as_array().expect("team array").len(), 2);

        let missing_csrf = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/admin/teams/{source_id}/members/{}/transfer",
                first.user_id
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .body(Body::from(
                serde_json::json!({
                    "target_team_id": target_id,
                    "replacement_captain_id": second.user_id
                })
                .to_string(),
            ))
            .expect("missing CSRF request");
        assert_eq!(
            app.clone()
                .oneshot(missing_csrf)
                .await
                .expect("missing CSRF response")
                .status(),
            StatusCode::FORBIDDEN
        );

        let transfer = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/admin/teams/{source_id}/members/{}/transfer",
                first.user_id
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "target_team_id": target_id,
                    "replacement_captain_id": second.user_id
                })
                .to_string(),
            ))
            .expect("transfer request");
        let response = app
            .clone()
            .oneshot(transfer)
            .await
            .expect("transfer response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("transfer body")
            .to_bytes();
        let transfer: serde_json::Value = serde_json::from_slice(&body).expect("transfer JSON");
        assert_eq!(
            transfer["source"]["members"]
                .as_array()
                .expect("source roster")
                .len(),
            1
        );
        assert_eq!(transfer["source"]["members"][0]["user_id"], second.user_id);
        assert_eq!(transfer["source"]["members"][0]["captain"], true);
        assert_eq!(
            transfer["target"]["members"]
                .as_array()
                .expect("target roster")
                .len(),
            2
        );

        let merge = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/admin/teams/{source_id}/merge"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({"target_team_id": target_id}).to_string(),
            ))
            .expect("merge request");
        let response = app.clone().oneshot(merge).await.expect("merge response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("merge body")
            .to_bytes();
        let merged: serde_json::Value = serde_json::from_slice(&body).expect("merged team");
        assert_eq!(merged["id"], target_id);
        assert_eq!(
            merged["members"].as_array().expect("merged roster").len(),
            3
        );
        assert_eq!(
            sqlx::query_scalar!(
                r#"
                SELECT count(*) AS "count!"
                FROM event_outbox
                WHERE kind IN ('identity.team.member_transferred','identity.team.merged')
                "#,
            )
            .fetch_one(&pool)
            .await
            .expect("team administration event count"),
            2
        );
        assert_eq!(
            sqlx::query_scalar!(
                r#"
                SELECT count(*) AS "count!"
                FROM audit_log
                WHERE action IN ('team.member.admin_transfer','team.merge')
                "#,
            )
            .fetch_one(&pool)
            .await
            .expect("team administration audit count"),
            2
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn event_and_challenge_resources_are_tenant_scoped_and_rbac_guarded(pool: PgPool) {
        let plugins = test_plugin_host();
        let recorder = metrics_exporter_prometheus::PrometheusBuilder::new().build_recorder();
        let scrape = recorder.handle();
        let app = router(
            test_state(pool.clone())
                .with_plugins(Arc::clone(&plugins))
                .with_metrics(recorder),
        );
        let setup = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": "Outfox Open",
                    "organization_slug": "outfox",
                    "display_name": "Organizer",
                    "email": "organizer@example.test",
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(setup).await.expect("setup");
        let admin_cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let admin_session: serde_json::Value = serde_json::from_slice(&body).expect("session");
        let admin_csrf = admin_session["csrf_token"].as_str().expect("csrf");
        let admin_id = admin_session["user"]["id"].as_str().expect("admin id");

        let create_event = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Outfox Open 2026",
                    "slug": "outfox-open-2026",
                    "description": "A live security competition.",
                    "state": "draft",
                    "participation": "individual",
                    "modes": ["jeopardy", "workshop"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": null
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(create_event)
            .await
            .expect("create event");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let event: serde_json::Value = serde_json::from_slice(&body).expect("event");
        let event_id = event["id"].as_str().expect("event id");

        let go_live = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/state"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"state":"live"}"#))
            .expect("request");
        let response = app.clone().oneshot(go_live).await.expect("go live");
        assert_eq!(response.status(), StatusCode::OK);

        let reopen_draft = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/state"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"state":"draft"}"#))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(reopen_draft)
                .await
                .expect("invalid transition")
                .status(),
            StatusCode::CONFLICT
        );

        for (name, state) in [("Hidden trail", "draft"), ("Foxfire 101", "published")] {
            let create = Request::builder()
                .method("POST")
                .uri(format!("/api/v1/events/{event_id}/challenges"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &admin_cookies)
                .header("x-csrf-token", admin_csrf)
                .body(Body::from(
                    serde_json::json!({
                        "name": name,
                        "category": "Web",
                        "description": "Find the foxfire.",
                        "kind": {"type": "static_flag"},
                        "state": state,
                        "scoring": {"kind": "dynamic", "initial": 500, "minimum": 100, "decay": 50},
                        "visibility": {
                            "visible_from": null,
                            "visible_until": null,
                            "division_ids": [],
                            "prerequisites": []
                        },
                        "tags": ["intro"],
                        "max_attempts": 10,
                        "writeups_enabled": true,
                        "position": 0,
                        "answers": [{
                            "kind": "exact",
                            "value": "kit{never-persist-plaintext}",
                            "case_insensitive": false
                        }],
                        "hints": [{"id": 1, "content": "Look closely.", "cost": 10}],
                        "survey": [{"key": "difficulty", "prompt": "How hard?", "range": [1, 5], "required": true}]
                    })
                    .to_string(),
                ))
                .expect("request");
            assert_eq!(
                app.clone()
                    .oneshot(create)
                    .await
                    .expect("create challenge")
                    .status(),
                StatusCode::CREATED
            );
        }

        let admin_list = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(admin_list).await.expect("admin list");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let challenges: serde_json::Value = serde_json::from_slice(&body).expect("challenges");
        assert_eq!(challenges.as_array().expect("array").len(), 2);
        assert!(challenges[0].get("answers").is_none());

        let register = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "outfox",
                    "display_name": "Player",
                    "email": "player@example.test",
                    "password": "another correct foxfire secret"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(register).await.expect("register");
        let player_cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let player_session: serde_json::Value = serde_json::from_slice(&body).expect("session");
        let player_csrf = player_session["csrf_token"].as_str().expect("csrf");
        let player_id = player_session["user"]["id"].as_str().expect("player id");

        let create_team = Request::builder()
            .method("POST")
            .uri("/api/v1/teams")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"name":"Nine Tails"}"#))
            .expect("request");
        let response = app.clone().oneshot(create_team).await.expect("create team");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let created_team: serde_json::Value = serde_json::from_slice(&body).expect("team");
        let team_id = created_team["team"]["id"].as_str().expect("team id");
        let invite_code = created_team["invite_code"].as_str().expect("invite code");
        let stored_invite_digest = sqlx::query_scalar!(
            "SELECT invite_code_digest FROM teams WHERE id = $1",
            Uuid::parse_str(team_id).expect("team UUID"),
        )
        .fetch_one(&pool)
        .await
        .expect("stored invite digest");
        assert_ne!(stored_invite_digest, invite_code.as_bytes());
        assert_eq!(
            stored_invite_digest.as_slice(),
            Sha256::digest(invite_code.as_bytes()).as_slice()
        );

        let join_team = Request::builder()
            .method("POST")
            .uri("/api/v1/teams/join")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({ "invite_code": invite_code }).to_string(),
            ))
            .expect("request");
        let response = app.clone().oneshot(join_team).await.expect("join team");
        assert_eq!(response.status(), StatusCode::OK);

        let transfer_captain = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/teams/{team_id}/captain"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({ "user_id": player_id }).to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(transfer_captain)
            .await
            .expect("transfer captain");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let team: serde_json::Value = serde_json::from_slice(&body).expect("team");
        assert_eq!(team["members"][0]["user_id"], player_id);
        assert_eq!(team["members"][0]["captain"], true);

        let captain_leave = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/teams/{team_id}/membership"))
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("captain leave request");
        assert_eq!(
            app.clone()
                .oneshot(captain_leave)
                .await
                .expect("captain leave")
                .status(),
            StatusCode::CONFLICT
        );

        let rotate_invite = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/teams/{team_id}/invite"))
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("rotate invite request");
        let response = app
            .clone()
            .oneshot(rotate_invite)
            .await
            .expect("rotate invite");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("rotate invite body")
            .to_bytes();
        let rotated: serde_json::Value = serde_json::from_slice(&body).expect("rotated invite");
        let rotated_invite = rotated["invite_code"]
            .as_str()
            .expect("rotated invite code");
        assert_ne!(rotated_invite, invite_code);

        let create_team_event = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Team Foxfire Cup",
                    "slug": "team-foxfire-cup",
                    "description": "A bounded team event.",
                    "state": "draft",
                    "participation": "team",
                    "modes": ["jeopardy"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": 2
                })
                .to_string(),
            ))
            .expect("team event request");
        let response = app
            .clone()
            .oneshot(create_team_event)
            .await
            .expect("create team event");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("team event body")
            .to_bytes();
        let team_event: serde_json::Value = serde_json::from_slice(&body).expect("team event");
        let team_event_id = team_event["id"].as_str().expect("team event id");

        let register_team = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/events/{team_event_id}/registration"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(r#"{"division_id":null,"bracket_id":null}"#))
            .expect("register team request");
        let response = app
            .clone()
            .oneshot(register_team)
            .await
            .expect("register team");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("registration body")
            .to_bytes();
        let registration: serde_json::Value = serde_json::from_slice(&body).expect("registration");
        assert_eq!(registration["competitor_kind"], "team");
        assert_eq!(registration["competitor_id"], team_id);

        let registration_status = Request::builder()
            .uri(format!("/api/v1/events/{team_event_id}/registration"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("registration status request");
        let response = app
            .clone()
            .oneshot(registration_status)
            .await
            .expect("registration status");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("registration status body")
            .to_bytes();
        let status: serde_json::Value = serde_json::from_slice(&body).expect("registration status");
        assert_eq!(status["registration"]["competitor_id"], team_id);

        let create_team_challenge = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{team_event_id}/challenges"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Shared Trail",
                    "category": "Web",
                    "description": "Coordinate without leaking team state.",
                    "kind": {"type": "static_flag"},
                    "state": "published",
                    "scoring": {"kind": "static", "points": 100},
                    "visibility": {
                        "visible_from": null,
                        "visible_until": null,
                        "division_ids": [],
                        "prerequisites": []
                    },
                    "tags": [],
                    "max_attempts": null,
                    "writeups_enabled": false,
                    "position": 0,
                    "answers": [{
                        "kind": "exact",
                        "value": "kit{shared-trail}",
                        "case_insensitive": false
                    }],
                    "hints": [],
                    "survey": []
                })
                .to_string(),
            ))
            .expect("team challenge request");
        let response = app
            .clone()
            .oneshot(create_team_challenge)
            .await
            .expect("create team challenge");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("team challenge body")
            .to_bytes();
        let team_challenge: serde_json::Value =
            serde_json::from_slice(&body).expect("team challenge");
        let team_challenge_id = team_challenge["id"].as_str().expect("team challenge id");

        let update_presence = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/events/{team_event_id}/challenge-presence"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({"challenge_id": team_challenge_id}).to_string(),
            ))
            .expect("presence update request");
        assert_eq!(
            app.clone()
                .oneshot(update_presence)
                .await
                .expect("presence update")
                .status(),
            StatusCode::OK
        );

        let teammate_presence = Request::builder()
            .uri(format!("/api/v1/events/{team_event_id}/challenge-presence"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("teammate presence request");
        let response = app
            .clone()
            .oneshot(teammate_presence)
            .await
            .expect("teammate presence");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("teammate presence body")
            .to_bytes();
        let presence: serde_json::Value = serde_json::from_slice(&body).expect("presence");
        assert_eq!(presence["members"][0]["user_id"], admin_id);
        assert_eq!(presence["members"][0]["display_name"], "Organizer");
        assert_eq!(presence["members"][0]["challenge_id"], team_challenge_id);

        let clear_presence = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/events/{team_event_id}/challenge-presence"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"challenge_id":null}"#))
            .expect("clear presence request");
        assert_eq!(
            app.clone()
                .oneshot(clear_presence)
                .await
                .expect("clear presence")
                .status(),
            StatusCode::OK
        );

        let team_profile = Request::builder()
            .uri(format!(
                "/api/v1/events/{team_event_id}/competitors/team/{team_id}"
            ))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("team profile request");
        let response = app
            .clone()
            .oneshot(team_profile)
            .await
            .expect("team profile");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("team profile body")
            .to_bytes();
        let team_profile: serde_json::Value = serde_json::from_slice(&body).expect("team profile");
        assert_eq!(team_profile["name"], "Nine Tails");
        assert!(team_profile["registration"]["division_name"].is_null());
        assert_eq!(
            team_profile["members"]
                .as_array()
                .expect("team profile members")
                .len(),
            2
        );
        assert!(team_profile["standing"].is_null());

        let replay_registration = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/events/{team_event_id}/registration"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(r#"{"division_id":null,"bracket_id":null}"#))
            .expect("replay registration request");
        let response = app
            .clone()
            .oneshot(replay_registration)
            .await
            .expect("replay registration");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("replay registration body")
            .to_bytes();
        let replayed: serde_json::Value =
            serde_json::from_slice(&body).expect("replayed registration");
        assert_eq!(
            replayed["registered_at"],
            status["registration"]["registered_at"]
        );

        let register_third = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "outfox",
                    "display_name": "Third Player",
                    "email": "third@example.test",
                    "password": "third correct foxfire secret"
                })
                .to_string(),
            ))
            .expect("third registration request");
        let response = app
            .clone()
            .oneshot(register_third)
            .await
            .expect("register third player");
        assert_eq!(response.status(), StatusCode::CREATED);
        let third_cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("third registration body")
            .to_bytes();
        let third_session: serde_json::Value =
            serde_json::from_slice(&body).expect("third session");
        let third_csrf = third_session["csrf_token"].as_str().expect("third csrf");

        let stale_join = Request::builder()
            .method("POST")
            .uri("/api/v1/teams/join")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &third_cookies)
            .header("x-csrf-token", third_csrf)
            .body(Body::from(
                serde_json::json!({ "invite_code": invite_code }).to_string(),
            ))
            .expect("stale invite request");
        assert_eq!(
            app.clone()
                .oneshot(stale_join)
                .await
                .expect("stale invite")
                .status(),
            StatusCode::NOT_FOUND
        );

        let over_limit_join = Request::builder()
            .method("POST")
            .uri("/api/v1/teams/join")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &third_cookies)
            .header("x-csrf-token", third_csrf)
            .body(Body::from(
                serde_json::json!({ "invite_code": rotated_invite }).to_string(),
            ))
            .expect("over-limit join request");
        assert_eq!(
            app.clone()
                .oneshot(over_limit_join)
                .await
                .expect("over-limit join")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let remove_admin = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/teams/{team_id}/members/{admin_id}"))
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("remove member request");
        let response = app
            .clone()
            .oneshot(remove_admin)
            .await
            .expect("remove member");
        assert_eq!(response.status(), StatusCode::OK);

        let join_after_space = Request::builder()
            .method("POST")
            .uri("/api/v1/teams/join")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &third_cookies)
            .header("x-csrf-token", third_csrf)
            .body(Body::from(
                serde_json::json!({ "invite_code": rotated_invite }).to_string(),
            ))
            .expect("join after space request");
        assert_eq!(
            app.clone()
                .oneshot(join_after_space)
                .await
                .expect("join after space")
                .status(),
            StatusCode::OK
        );

        let leave_team = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/teams/{team_id}/membership"))
            .header(header::COOKIE, &third_cookies)
            .header("x-csrf-token", third_csrf)
            .body(Body::empty())
            .expect("leave team request");
        assert_eq!(
            app.clone()
                .oneshot(leave_team)
                .await
                .expect("leave team")
                .status(),
            StatusCode::NO_CONTENT
        );

        let unregister_team = Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/events/{team_event_id}/registration"))
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("unregister team request");
        assert_eq!(
            app.clone()
                .oneshot(unregister_team)
                .await
                .expect("unregister team")
                .status(),
            StatusCode::NO_CONTENT
        );

        let player_list = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(player_list).await.expect("player list");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let challenges: serde_json::Value = serde_json::from_slice(&body).expect("challenges");
        assert_eq!(challenges.as_array().expect("array").len(), 1);
        assert_eq!(challenges[0]["name"], "Foxfire 101");
        let published_challenge_id = challenges[0]["id"]
            .as_str()
            .expect("published challenge id");

        let incorrect = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/submissions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "idempotency_key": Uuid::now_v7(),
                    "answer": "kit{wrong-trail}"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(incorrect)
            .await
            .expect("incorrect submission");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let receipt: serde_json::Value = serde_json::from_slice(&body).expect("receipt");
        assert_eq!(receipt["outcome"], "incorrect");
        assert_eq!(receipt["attempts_remaining"], 9);

        let list_hints = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/hints"
            ))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(list_hints).await.expect("list hints");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let hints: serde_json::Value = serde_json::from_slice(&body).expect("hints");
        assert_eq!(hints[0]["cost"], 10);
        assert_eq!(hints[0]["unlocked"], false);
        assert_eq!(hints[0]["content"], serde_json::Value::Null);

        let hint_path =
            format!("/api/v1/events/{event_id}/challenges/{published_challenge_id}/hints/1/unlock");
        let unlock_hint = Request::builder()
            .method("POST")
            .uri(&hint_path)
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(unlock_hint).await.expect("unlock hint");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let unlocked: serde_json::Value = serde_json::from_slice(&body).expect("unlocked hint");
        assert_eq!(unlocked["hint"]["content"], "Look closely.");
        assert_eq!(unlocked["charged"], 10);
        assert_eq!(unlocked["replayed"], false);

        let replay_hint = Request::builder()
            .method("POST")
            .uri(&hint_path)
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(replay_hint)
            .await
            .expect("replay hint unlock");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let replayed_hint: serde_json::Value =
            serde_json::from_slice(&body).expect("replayed hint");
        assert_eq!(replayed_hint["charged"], 0);
        assert_eq!(replayed_hint["replayed"], true);

        let solve_idempotency_key = Uuid::now_v7();
        let correct_body = serde_json::json!({
            "idempotency_key": solve_idempotency_key,
            "answer": "kit{never-persist-plaintext}"
        })
        .to_string();
        let correct = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/submissions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(correct_body.clone()))
            .expect("request");
        let response = app
            .clone()
            .oneshot(correct)
            .await
            .expect("correct submission");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let solved: serde_json::Value = serde_json::from_slice(&body).expect("solve receipt");
        assert_eq!(solved["outcome"], "correct");
        assert_eq!(solved["awarded_points"], 550);
        assert_eq!(solved["first_blood"], true);
        assert_eq!(solved["replayed"], false);

        let retry = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/submissions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(correct_body))
            .expect("request");
        let response = app.clone().oneshot(retry).await.expect("idempotent retry");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let replayed: serde_json::Value = serde_json::from_slice(&body).expect("replayed receipt");
        assert_eq!(replayed["id"], solved["id"]);
        assert_eq!(replayed["replayed"], true);
        let samples = scrape.render();
        assert!(samples.contains("kitsune_submissions_total{outcome=\"correct\"} 1\n"));
        assert!(samples.contains("kitsune_submissions_total{outcome=\"incorrect\"} 1\n"));

        let duplicate = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/submissions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "idempotency_key": Uuid::now_v7(),
                    "answer": "kit{never-persist-plaintext}"
                })
                .to_string(),
            ))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(duplicate)
                .await
                .expect("duplicate solve")
                .status(),
            StatusCode::CONFLICT
        );

        let survey_path =
            format!("/api/v1/events/{event_id}/challenges/{published_challenge_id}/survey");
        let invalid_survey = Request::builder()
            .method("POST")
            .uri(&survey_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(r#"{"answers":{"difficulty":6}}"#))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(invalid_survey)
                .await
                .expect("invalid survey")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let survey = Request::builder()
            .method("POST")
            .uri(&survey_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(r#"{"answers":{"difficulty":4}}"#))
            .expect("request");
        let response = app.clone().oneshot(survey).await.expect("submit survey");
        assert_eq!(response.status(), StatusCode::OK);

        let writeup_path =
            format!("/api/v1/events/{event_id}/challenges/{published_challenge_id}/writeup");
        let save_draft = Request::builder()
            .method("PUT")
            .uri(&writeup_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "body": "A careful draft about tracing the disappearing endpoint.",
                    "submit": false
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(save_draft)
            .await
            .expect("save writeup draft");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let draft: serde_json::Value = serde_json::from_slice(&body).expect("writeup draft");
        assert_eq!(draft["state"], "draft");

        let submit_writeup = Request::builder()
            .method("PUT")
            .uri(&writeup_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "body": "A careful draft about tracing the disappearing endpoint.",
                    "submit": true
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(submit_writeup)
            .await
            .expect("submit writeup");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let submitted: serde_json::Value =
            serde_json::from_slice(&body).expect("submitted writeup");
        assert_eq!(submitted["state"], "submitted");
        let writeup_id = submitted["id"].as_str().expect("writeup id");

        let review_queue = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/writeups?state=submitted"
            ))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(review_queue)
            .await
            .expect("writeup queue");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let queue: serde_json::Value = serde_json::from_slice(&body).expect("writeup queue");
        assert_eq!(queue.as_array().expect("queue").len(), 1);
        assert_eq!(queue[0]["competitor_name"], "Player");

        let review_path = format!("/api/v1/events/{event_id}/writeups/{writeup_id}");
        let request_changes = Request::builder()
            .method("PATCH")
            .uri(&review_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                r#"{"state":"changes_requested","feedback":"Explain the final request path."}"#,
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(request_changes)
            .await
            .expect("request writeup changes");
        assert_eq!(response.status(), StatusCode::OK);

        let player_writeup = Request::builder()
            .uri(&writeup_path)
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(player_writeup)
            .await
            .expect("player writeup");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let changes: serde_json::Value = serde_json::from_slice(&body).expect("writeup changes");
        assert_eq!(changes["state"], "changes_requested");
        assert_eq!(changes["feedback"], "Explain the final request path.");

        let resubmit = Request::builder()
            .method("PUT")
            .uri(&writeup_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "body": "The final request path appears after tracing and normalizing the endpoint.",
                    "submit": true
                })
                .to_string(),
            ))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(resubmit)
                .await
                .expect("resubmit writeup")
                .status(),
            StatusCode::OK
        );

        for state in ["approved", "published"] {
            let review = Request::builder()
                .method("PATCH")
                .uri(&review_path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &admin_cookies)
                .header("x-csrf-token", admin_csrf)
                .body(Body::from(
                    serde_json::json!({ "state": state, "feedback": null }).to_string(),
                ))
                .expect("request");
            let response = app.clone().oneshot(review).await.expect("review writeup");
            assert_eq!(response.status(), StatusCode::OK);
        }

        let survey_summary = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{published_challenge_id}/survey-summary"
            ))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(survey_summary)
            .await
            .expect("survey summary");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let summary: serde_json::Value = serde_json::from_slice(&body).expect("survey summary");
        assert_eq!(summary["response_count"], 1);
        assert_eq!(summary["questions"][0]["average"], 4.0);

        let invalid_dynamic = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Unsafe dynamic verifier",
                    "category": "Pwn",
                    "description": "This authoring request must be rejected.",
                    "kind": {"type": "dynamic_instance", "template": "pwnbox-v1"},
                    "state": "published",
                    "scoring": {"kind": "static", "points": 200},
                    "visibility": {
                        "visible_from": null,
                        "visible_until": null,
                        "division_ids": [],
                        "prerequisites": []
                    },
                    "tags": ["dynamic"],
                    "max_attempts": 5,
                    "writeups_enabled": false,
                    "position": 1,
                    "answers": [{
                        "kind": "exact",
                        "value": "kit{static-bypass}",
                        "case_insensitive": false
                    }],
                    "hints": [],
                    "survey": []
                })
                .to_string(),
            ))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(invalid_dynamic)
                .await
                .expect("invalid dynamic challenge")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let create_dynamic = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Per-player pwnbox",
                    "category": "Pwn",
                    "description": "Outfox an isolated service instance.",
                    "kind": {"type": "dynamic_instance", "template": "pwnbox-v1"},
                    "state": "published",
                    "scoring": {"kind": "static", "points": 200},
                    "visibility": {
                        "visible_from": null,
                        "visible_until": null,
                        "division_ids": [],
                        "prerequisites": []
                    },
                    "tags": ["dynamic"],
                    "max_attempts": 5,
                    "writeups_enabled": false,
                    "position": 1,
                    "answers": [{"kind": "dynamic"}],
                    "hints": [],
                    "survey": []
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(create_dynamic)
            .await
            .expect("create dynamic challenge");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let dynamic_challenge: serde_json::Value =
            serde_json::from_slice(&body).expect("dynamic challenge");
        let dynamic_challenge_id = dynamic_challenge["id"]
            .as_str()
            .expect("dynamic challenge id");
        let dynamic_path =
            format!("/api/v1/events/{event_id}/challenges/{dynamic_challenge_id}/submissions");
        let unavailable_submission = Request::builder()
            .method("POST")
            .uri(&dynamic_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "idempotency_key": Uuid::now_v7(),
                    "answer": "kit{not-issued-yet}"
                })
                .to_string(),
            ))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(unavailable_submission)
                .await
                .expect("unavailable dynamic verifier")
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );

        let dynamic_flag = "kit{player-bound-foxfire-6d83619d}";
        let now = Utc::now();
        let event_uuid = Uuid::parse_str(event_id).expect("event UUID");
        let organization_id = sqlx::query_scalar!(
            "SELECT organization_id FROM events WHERE id = $1",
            event_uuid,
        )
        .fetch_one(&pool)
        .await
        .expect("event organization");
        let connection = serde_json::json!({"protocol": "https", "host": "instance.example.test"});
        let secret_flag = SecretString::from(dynamic_flag);
        InstanceRepository::new(pool.clone())
            .issue_ready(IssueReadyInstance {
                organization_id: OrganizationId(organization_id),
                event_id: EventId(event_uuid),
                challenge_id: ChallengeId(
                    Uuid::parse_str(dynamic_challenge_id).expect("challenge UUID"),
                ),
                instance_id: InstanceId::new(),
                competitor: CompetitorId::User(UserId(
                    Uuid::parse_str(player_id).expect("player UUID"),
                )),
                actor: None,
                orchestrator: "kubernetes",
                provider_id: "outfox/pwnbox-player",
                template: "pwnbox-v1",
                connection: &connection,
                flag: &secret_flag,
                idempotency_key: Uuid::now_v7(),
                expires_at: now + chrono::Duration::minutes(30),
                correlation_id: Uuid::now_v7(),
                now,
            })
            .await
            .expect("ready dynamic instance");

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/tokens")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &player_cookies)
                    .header("x-csrf-token", player_csrf)
                    .body(Body::from(
                        serde_json::json!({
                            "name":"Submission test", "scopes":["submission_create"],
                            "event_ids":[event_id], "expires_in_days":1
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let programmatic = response_json(response).await;
        let token = programmatic["token"].as_str().unwrap();
        for (answer, expected) in [
            ("kit{someone-elses-flag}", "incorrect"),
            (dynamic_flag, "correct"),
        ] {
            let submission = Request::builder()
                .method("POST")
                .uri(&dynamic_path)
                .header(header::CONTENT_TYPE, "application/json");
            let submission = if expected == "correct" {
                submission.header(header::AUTHORIZATION, format!("Bearer {token}"))
            } else {
                submission
                    .header(header::COOKIE, &player_cookies)
                    .header("x-csrf-token", player_csrf)
            };
            let submission = submission
                .body(Body::from(
                    serde_json::json!({
                        "idempotency_key": Uuid::now_v7(),
                        "answer": answer
                    })
                    .to_string(),
                ))
                .expect("request");
            let response = app
                .clone()
                .oneshot(submission)
                .await
                .expect("dynamic submission");
            assert_eq!(response.status(), StatusCode::OK);
            let body = response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes();
            let receipt: serde_json::Value =
                serde_json::from_slice(&body).expect("dynamic receipt");
            assert_eq!(receipt["outcome"], expected);
            let id = receipt["id"].as_str().unwrap().parse::<Uuid>().unwrap();
            let browser_session: Option<Uuid> =
                sqlx::query_scalar("SELECT session_id FROM submissions WHERE id = $1")
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(browser_session.is_some(), expected == "incorrect");
        }

        let create_plugin = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Component verifier",
                    "category": "Reversing",
                    "description": "Verified inside a signed, bounded WebAssembly component.",
                    "kind": {
                        "type": "plugin",
                        "plugin": "foxfire-verifier",
                        "kind": "memory-corruption",
                        "config": {"strict": true}
                    },
                    "state": "published",
                    "scoring": {"kind": "static", "points": 150},
                    "visibility": {
                        "visible_from": null,
                        "visible_until": null,
                        "division_ids": [],
                        "prerequisites": []
                    },
                    "tags": ["plugin", "wasm"],
                    "max_attempts": 5,
                    "writeups_enabled": false,
                    "position": 2,
                    "answers": [{"kind": "plugin"}],
                    "hints": [],
                    "survey": []
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(create_plugin)
            .await
            .expect("create plugin challenge");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let plugin_challenge: serde_json::Value =
            serde_json::from_slice(&body).expect("plugin challenge");
        let plugin_challenge_id = plugin_challenge["id"]
            .as_str()
            .expect("plugin challenge id");
        let plugin_path =
            format!("/api/v1/events/{event_id}/challenges/{plugin_challenge_id}/submissions");
        let plugin_correct_key = Uuid::now_v7();
        for (answer, expected, idempotency_key) in [
            ("kit{component-rejected}", "incorrect", Uuid::now_v7()),
            ("kit{component-verified}", "correct", plugin_correct_key),
        ] {
            let submission = Request::builder()
                .method("POST")
                .uri(&plugin_path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &player_cookies)
                .header("x-csrf-token", player_csrf)
                .body(Body::from(
                    serde_json::json!({
                        "idempotency_key": idempotency_key,
                        "answer": answer
                    })
                    .to_string(),
                ))
                .expect("request");
            let response = app
                .clone()
                .oneshot(submission)
                .await
                .expect("plugin submission");
            assert_eq!(response.status(), StatusCode::OK);
            let body = response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes();
            let receipt: serde_json::Value = serde_json::from_slice(&body).expect("plugin receipt");
            assert_eq!(receipt["outcome"], expected);
        }
        assert!(
            plugins
                .remove("foxfire-verifier")
                .expect("remove test plugin")
        );
        let replay_plugin_submission = Request::builder()
            .method("POST")
            .uri(&plugin_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "idempotency_key": plugin_correct_key,
                    "answer": "kit{component-verified}"
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(replay_plugin_submission)
            .await
            .expect("replay plugin submission after removal");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let replayed: serde_json::Value =
            serde_json::from_slice(&body).expect("plugin replay receipt");
        assert_eq!(replayed["outcome"], "correct");
        assert_eq!(replayed["replayed"], true);

        let create_manual = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/events/{event_id}/challenges"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Explain the exploit",
                    "category": "Review",
                    "description": "Submit a concise proof for organizer review.",
                    "kind": {"type": "manual_verification"},
                    "state": "published",
                    "scoring": {"kind": "static", "points": 300},
                    "visibility": {
                        "visible_from": null,
                        "visible_until": null,
                        "division_ids": [],
                        "prerequisites": []
                    },
                    "tags": ["manual"],
                    "max_attempts": null,
                    "writeups_enabled": false,
                    "position": 1,
                    "answers": [{"kind": "manual"}],
                    "hints": [],
                    "survey": []
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(create_manual)
            .await
            .expect("create manual challenge");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let manual_challenge: serde_json::Value =
            serde_json::from_slice(&body).expect("manual challenge");
        let manual_challenge_id = manual_challenge["id"]
            .as_str()
            .expect("manual challenge id");
        let manual_answer = "The evidence follows a bounded reproduction path.";
        let manual_submission = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/events/{event_id}/challenges/{manual_challenge_id}/submissions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "idempotency_key": Uuid::now_v7(),
                    "answer": manual_answer
                })
                .to_string(),
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(manual_submission)
            .await
            .expect("manual submission");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let pending: serde_json::Value = serde_json::from_slice(&body).expect("pending receipt");
        assert_eq!(pending["outcome"], "pending");
        let manual_submission_id = pending["id"].as_str().expect("manual submission id");

        let forbidden_queue = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/manual-reviews"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(forbidden_queue)
                .await
                .expect("forbidden manual queue")
                .status(),
            StatusCode::FORBIDDEN
        );

        let manual_queue = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/manual-reviews"))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(manual_queue)
            .await
            .expect("manual review queue");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let manual_queue: serde_json::Value = serde_json::from_slice(&body).expect("manual queue");
        assert_eq!(manual_queue.as_array().expect("queue").len(), 1);
        assert_eq!(manual_queue[0]["answer"], manual_answer);

        let accept_manual = Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/events/{event_id}/manual-reviews/{manual_submission_id}"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(
                r#"{"accepted":true,"note":"Reproduction verified."}"#,
            ))
            .expect("request");
        let response = app
            .clone()
            .oneshot(accept_manual)
            .await
            .expect("accept manual submission");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let accepted: serde_json::Value =
            serde_json::from_slice(&body).expect("accepted manual submission");
        assert_eq!(accepted["outcome"], "correct");
        assert_eq!(accepted["awarded_points"], 350);
        assert_eq!(accepted["first_blood"], true);
        let ciphertext = sqlx::query_scalar!(
            "SELECT answer_ciphertext FROM submissions WHERE id = $1",
            Uuid::parse_str(manual_submission_id).expect("submission UUID"),
        )
        .fetch_one(&pool)
        .await
        .expect("manual ciphertext")
        .expect("encrypted evidence");
        assert_ne!(ciphertext, manual_answer.as_bytes());

        let scoreboard = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/scoreboard"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(scoreboard).await.expect("scoreboard");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let board: serde_json::Value = serde_json::from_slice(&body).expect("scoreboard");
        assert_eq!(board["rows"][0]["name"], "Player");
        assert_eq!(board["rows"][0]["score"], 1340);
        assert_eq!(board["rows"][0]["solves"], 4);
        assert_eq!(
            board["rows"][0]["solved_challenge_ids"]
                .as_array()
                .expect("solved challenge ids")
                .len(),
            4
        );
        assert_eq!(
            board["rows"][0]["first_blood_ids"]
                .as_array()
                .expect("first blood ids")
                .len(),
            4
        );

        let competitor_profile = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/competitors/user/{player_id}"
            ))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("competitor profile request");
        let response = app
            .clone()
            .oneshot(competitor_profile)
            .await
            .expect("competitor profile");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("competitor profile body")
            .to_bytes();
        let profile: serde_json::Value = serde_json::from_slice(&body).expect("competitor profile");
        assert_eq!(profile["name"], "Player");
        assert_eq!(profile["standing"]["rank"], 1);
        assert_eq!(profile["standing"]["score"], 1340);
        assert_eq!(
            profile["recent_solves"]
                .as_array()
                .expect("recent solves")
                .len(),
            4
        );
        assert_eq!(profile["teams"][0]["team_name"], "Nine Tails");

        let invalid_competitor_kind = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/competitors/organization/{player_id}"
            ))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("invalid competitor kind request");
        assert_eq!(
            app.clone()
                .oneshot(invalid_competitor_kind)
                .await
                .expect("invalid competitor kind")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let score_history = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/score-history"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(score_history)
            .await
            .expect("score history");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let history: serde_json::Value = serde_json::from_slice(&body).expect("score history");
        assert_eq!(history["series"].as_array().expect("series").len(), 1);
        assert_eq!(
            history["series"][0]["points"]
                .as_array()
                .expect("history points")
                .len(),
            9
        );
        assert_eq!(history["series"][0]["points"][8]["score"], 1340);

        let hide_scoreboard = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/scoreboard-controls"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"frozen":false,"hidden":true}"#))
            .expect("request");
        assert_eq!(
            app.clone()
                .oneshot(hide_scoreboard)
                .await
                .expect("hide scoreboard")
                .status(),
            StatusCode::OK
        );
        let hidden_board = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/scoreboard"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(hidden_board)
            .await
            .expect("hidden board");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let hidden: serde_json::Value = serde_json::from_slice(&body).expect("hidden board");
        assert_eq!(hidden["hidden"], true);
        assert_eq!(hidden["rows"].as_array().expect("rows").len(), 0);
        let hidden_history = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/score-history"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(hidden_history)
            .await
            .expect("hidden score history");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let hidden_history: serde_json::Value =
            serde_json::from_slice(&body).expect("hidden score history");
        assert_eq!(hidden_history["hidden"], true);
        assert_eq!(
            hidden_history["series"].as_array().expect("series").len(),
            0
        );

        let hidden_profile = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/competitors/user/{player_id}"
            ))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("hidden competitor profile request");
        let response = app
            .clone()
            .oneshot(hidden_profile)
            .await
            .expect("hidden competitor profile");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("hidden competitor profile body")
            .to_bytes();
        let hidden_profile: serde_json::Value =
            serde_json::from_slice(&body).expect("hidden competitor profile");
        assert_eq!(hidden_profile["scoreboard_hidden"], true);
        assert!(hidden_profile["standing"].is_null());
        assert_eq!(
            hidden_profile["recent_solves"]
                .as_array()
                .expect("hidden recent solves")
                .len(),
            0
        );

        let organizer_profile = Request::builder()
            .uri(format!(
                "/api/v1/events/{event_id}/competitors/user/{player_id}"
            ))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("organizer competitor profile request");
        let response = app
            .clone()
            .oneshot(organizer_profile)
            .await
            .expect("organizer competitor profile");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("organizer competitor profile body")
            .to_bytes();
        let organizer_profile: serde_json::Value =
            serde_json::from_slice(&body).expect("organizer competitor profile");
        assert_eq!(organizer_profile["standing"]["score"], 1340);
        assert_eq!(
            organizer_profile["recent_solves"]
                .as_array()
                .expect("organizer recent solves")
                .len(),
            4
        );

        let freeze_scoreboard = Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/events/{event_id}/scoreboard-controls"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin_cookies)
            .header("x-csrf-token", admin_csrf)
            .body(Body::from(r#"{"frozen":true,"hidden":false}"#))
            .expect("request");
        let response = app
            .clone()
            .oneshot(freeze_scoreboard)
            .await
            .expect("freeze scoreboard");
        assert_eq!(response.status(), StatusCode::OK);
        sqlx::query!(
            r#"
            INSERT INTO score_entries (
                event_id,sequence,user_id,team_id,division_id,points,reason,
                occurred_at,hidden_by_freeze
            ) VALUES ($1,nextval('score_entry_sequence'),$2,NULL,NULL,100,$3,$4,true)
            "#,
            Uuid::parse_str(event_id).expect("event UUID"),
            Uuid::parse_str(player_id).expect("player UUID"),
            serde_json::json!({"adjustment":{"reason":"freeze regression"}}),
            Utc::now(),
        )
        .execute(&pool)
        .await
        .expect("frozen score entry");

        let frozen_public_board = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/scoreboard"))
            .header(header::COOKIE, &player_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(frozen_public_board)
            .await
            .expect("frozen public board");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let frozen_public: serde_json::Value =
            serde_json::from_slice(&body).expect("frozen public board");
        assert_eq!(frozen_public["rows"][0]["score"], 1340);

        let frozen_admin_board = Request::builder()
            .uri(format!("/api/v1/events/{event_id}/scoreboard"))
            .header(header::COOKIE, &admin_cookies)
            .body(Body::empty())
            .expect("request");
        let response = app
            .clone()
            .oneshot(frozen_admin_board)
            .await
            .expect("frozen admin board");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let frozen_admin: serde_json::Value =
            serde_json::from_slice(&body).expect("frozen admin board");
        assert_eq!(frozen_admin["rows"][0]["score"], 1440);

        let forbidden = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, player_cookies)
            .header("x-csrf-token", player_csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": "Forbidden Event",
                    "slug": "forbidden-event",
                    "description": "This write must not reach the repository.",
                    "state": "draft",
                    "participation": "individual",
                    "modes": ["jeopardy"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": null
                })
                .to_string(),
            ))
            .expect("request");
        assert_eq!(
            app.oneshot(forbidden).await.expect("forbidden").status(),
            StatusCode::FORBIDDEN
        );

        let answer_json = sqlx::query_scalar!("SELECT rule::text FROM challenge_answers LIMIT 1")
            .fetch_one(&pool)
            .await
            .expect("answer rule query")
            .expect("answer rule");
        assert!(!answer_json.contains("never-persist-plaintext"));
        let submitted_digests =
            sqlx::query_scalar!("SELECT answer_digest FROM submissions ORDER BY submitted_at")
                .fetch_all(&pool)
                .await
                .expect("submission digests");
        assert_eq!(submitted_digests.len(), 7);
        assert!(submitted_digests.iter().flatten().all(|digest| {
            digest.as_slice() != b"kit{never-persist-plaintext}"
                && digest.as_slice() != b"kit{wrong-trail}"
                && digest.as_slice() != dynamic_flag.as_bytes()
                && digest.as_slice() != b"kit{component-verified}"
        }));
        let audit_count = sqlx::query_scalar!("SELECT count(*) AS \"count!\" FROM audit_log")
            .fetch_one(&pool)
            .await
            .expect("audit count");
        let outbox_count = sqlx::query_scalar!("SELECT count(*) AS \"count!\" FROM event_outbox")
            .fetch_one(&pool)
            .await
            .expect("outbox count");
        assert_eq!(audit_count, 51);
        assert_eq!(outbox_count, 51);
    }

    struct TestPlayerSession {
        cookies: String,
        csrf: String,
        user_id: String,
    }

    async fn authorized_json_request(
        app: &Router,
        method: &str,
        uri: &str,
        actor: &TestPlayerSession,
        body: Option<serde_json::Value>,
    ) -> serde_json::Value {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &actor.cookies)
            .header("x-csrf-token", &actor.csrf);
        if body.is_some() {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        let request = request
            .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .expect("authorized JSON request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("authorized JSON response");
        assert!(
            response.status().is_success(),
            "{method} {uri} returned {}",
            response.status()
        );
        response_json(response).await
    }

    async fn setup_test_admin(
        app: &Router,
        organization_name: &str,
        organization_slug: &str,
        display_name: &str,
        email: &str,
    ) -> TestPlayerSession {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/setup")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization_name": organization_name,
                    "organization_slug": organization_slug,
                    "display_name": display_name,
                    "email": email,
                    "password": "correct horse foxfire battery"
                })
                .to_string(),
            ))
            .expect("setup test admin request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("setup test admin response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let cookies = response_cookies(response.headers());
        let session = response_json(response).await;
        TestPlayerSession {
            cookies,
            csrf: session["csrf_token"]
                .as_str()
                .expect("admin CSRF")
                .to_owned(),
            user_id: session["user"]["id"].as_str().expect("admin ID").to_owned(),
        }
    }

    async fn create_test_event(
        app: &Router,
        admin: &TestPlayerSession,
        name: &str,
        slug: &str,
    ) -> serde_json::Value {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/events")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &admin.cookies)
            .header("x-csrf-token", &admin.csrf)
            .body(Body::from(
                serde_json::json!({
                    "name": name,
                    "slug": slug,
                    "description": "A test event with a complete audit trail.",
                    "state": "draft",
                    "participation": "individual",
                    "modes": ["jeopardy"],
                    "starts_at": null,
                    "ends_at": null,
                    "team_size_limit": null
                })
                .to_string(),
            ))
            .expect("create test event request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("create test event response");
        assert_eq!(response.status(), StatusCode::CREATED);
        response_json(response).await
    }

    async fn register_test_player(
        app: &Router,
        organization: &str,
        display_name: &str,
        email: &str,
    ) -> TestPlayerSession {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": organization,
                    "display_name": display_name,
                    "email": email,
                    "password": "another correct foxfire secret"
                })
                .to_string(),
            ))
            .expect("register test player request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("register test player response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let cookies = response_cookies(response.headers());
        let body = response
            .into_body()
            .collect()
            .await
            .expect("register test player body")
            .to_bytes();
        let session: serde_json::Value = serde_json::from_slice(&body).expect("player session");
        TestPlayerSession {
            cookies,
            csrf: session["csrf_token"]
                .as_str()
                .expect("player CSRF")
                .to_owned(),
            user_id: session["user"]["id"]
                .as_str()
                .expect("player ID")
                .to_owned(),
        }
    }

    async fn create_test_team(
        app: &Router,
        player: &TestPlayerSession,
        name: &str,
    ) -> serde_json::Value {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/teams")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(serde_json::json!({"name": name}).to_string()))
            .expect("create test team request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("create test team response");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("create test team body")
            .to_bytes();
        serde_json::from_slice(&body).expect("created team JSON")
    }

    async fn join_test_team(app: &Router, player: &TestPlayerSession, invite_code: &str) {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/teams/join")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &player.cookies)
            .header("x-csrf-token", &player.csrf)
            .body(Body::from(
                serde_json::json!({"invite_code": invite_code}).to_string(),
            ))
            .expect("join test team request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("join test team response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    fn response_cookies(headers: &axum::http::HeaderMap) -> String {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(|value| value.split(';').next())
            .collect::<Vec<_>>()
            .join("; ")
    }

    async fn response_json(response: axum::response::Response) -> serde_json::Value {
        let body = response
            .into_body()
            .collect()
            .await
            .expect("response body")
            .to_bytes();
        serde_json::from_slice(&body).expect("response JSON")
    }

    fn local_login(mfa_code: Option<String>) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/api/v1/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "organization": "foxfire",
                    "email": "owner@example.test",
                    "password": "correct horse foxfire battery",
                    "mfa_code": mfa_code
                })
                .to_string(),
            ))
            .expect("request")
    }
}
