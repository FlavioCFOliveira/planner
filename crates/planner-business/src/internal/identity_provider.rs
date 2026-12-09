//! `IIdentityProvider` and its `openidconnect` implementation `IdentityProvider` (LA11;
//! layered-architecture.md, Internal components; security.md SE1, OIDC login, steps 1–5).
//!
//! The Identity unit generates `state`, `nonce` and the PKCE verifier and keeps them in the
//! pre-login cookie content; this component only talks to the provider: it builds the
//! authorization URL, exchanges the code and validates the ID Token, and reads the `UserInfo`
//! claims. Every call completes before the login transaction begins (L6).
//!
//! Provider metadata (security.md, OIDC login, step 1): with explicit endpoints the client is
//! built with `Client::new` and the endpoint setters, and the JWKS is read from the configured
//! URI; otherwise `<issuer>/.well-known/openid-configuration` is read on first use, its `issuer`
//! must equal the configured issuer exactly (checked by `ProviderMetadata::discover_async`), and
//! the metadata is cached for the process lifetime. The JWKS is re-fetched once when an ID Token
//! names an unknown key. HTTP goes through `reqwest` with `rustls`, passed as an async HTTP
//! client closure, with redirects disabled against SSRF (security.md source S52).
//!
//! ID Token algorithms (FR-IDN-024): with explicit endpoints the verifier accepts every
//! algorithm of `ID_TOKEN_SIGNING_ALGS`, with discovery only those the metadata also lists in
//! `id_token_signing_alg_values_supported`. The library's own defaults are replaced on both
//! paths: without metadata it accepts RS256 only, and with metadata it accepts every advertised
//! algorithm, an advertised HS256/384/512 verified with the client secret. `none` is refused by
//! the library whatever the allowed set.

use std::error::Error;
use std::fmt;
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

use openidconnect::core::{
    CoreAuthenticationFlow, CoreClient, CoreClientAuthMethod, CoreIdTokenVerifier, CoreJsonWebKey,
    CoreJsonWebKeySet, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm,
    CoreProviderMetadata, CoreTokenResponse,
};
use openidconnect::{
    AccessToken, AuthType, AuthUrl, AuthorizationCode, ClaimsVerificationError, ClientId,
    ClientSecret, CodeTokenRequest, ConfigurationError, CsrfToken, EndpointMaybeSet,
    EndpointNotSet, EndpointSet, HttpRequest, HttpResponse, IssuerUrl, JsonWebKeySet,
    JsonWebKeySetUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl,
    Scope, SignatureVerificationError, StandardErrorResponse, SubjectIdentifier, TokenResponse,
    TokenUrl, UserInfoRequest, UserInfoUrl, core::CoreErrorResponseType,
};

/// The asymmetric JWS algorithms an ID Token may be signed with (FR-IDN-024): RS256, RS384,
/// RS512, PS256, PS384, PS512, ES256, ES384 and `EdDSA`, verified with the provider's JWKS. The
/// symmetric HS256/384/512 and `none` are deliberately absent.
const ID_TOKEN_SIGNING_ALGS: [CoreJwsSigningAlgorithm; 9] = [
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha384,
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha512,
    CoreJwsSigningAlgorithm::RsaSsaPssSha256,
    CoreJwsSigningAlgorithm::RsaSsaPssSha384,
    CoreJwsSigningAlgorithm::RsaSsaPssSha512,
    CoreJwsSigningAlgorithm::EcdsaP256Sha256,
    CoreJwsSigningAlgorithm::EcdsaP384Sha384,
    CoreJwsSigningAlgorithm::EdDsa,
];

/// The identity the provider asserted for a completed login (security.md, OIDC login, steps
/// 4–5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdpIdentity {
    /// The ID Token `sub`, unvalidated: the Identity unit checks it is an `IdpSubject` (DM1).
    pub subject: String,
    /// The `name` claim of `UserInfo`, else of the ID Token; `None` when neither has one.
    pub name: Option<String>,
    /// The `email` claim of `UserInfo`, else of the ID Token; `None` when neither has one.
    pub email: Option<String>,
}

/// Why a call to the provider failed (security.md, OIDC login, Login refusals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdpError {
    /// The provider is unreachable or its response is invalid (`AUTH_IDP_UNAVAILABLE`); the
    /// text says what failed, for the ERROR log.
    Unavailable(String),
    /// The ID Token `nonce` differs from the stored one (`AUTH_LOGIN_INVALID`).
    NonceMismatch,
}

impl fmt::Display for IdpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(what) => write!(f, "identity provider unavailable: {what}"),
            Self::NonceMismatch => f.write_str("ID Token nonce mismatch"),
        }
    }
}

impl Error for IdpError {}

/// The Identity Provider (LA2 naming: `IIdentityProvider` / [`IdentityProvider`]). An
/// interface so that business tests use a fake (LA24).
pub trait IIdentityProvider: Send + Sync {
    /// The authorization endpoint URL for `state`, `nonce` and the PKCE challenge of
    /// `pkce_verifier`, with `response_type=code`, `scope=openid profile email`, `client_id`,
    /// `redirect_uri` and `code_challenge_method=S256` (security.md, OIDC login, step 2).
    fn authorization_url(
        &self,
        state: &str,
        nonce: &str,
        pkce_verifier: &str,
    ) -> impl Future<Output = Result<String, IdpError>> + Send;

    /// Exchanges `code` with `pkce_verifier` at the token endpoint, validates the ID Token
    /// (signature, `iss`, `aud`, `exp`, `nonce`), and reads `name` and `email` from `UserInfo`,
    /// falling back to the ID Token claims when `UserInfo` is not offered or fails (security.md,
    /// OIDC login, steps 3–5; FR-IDN-023).
    fn complete(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> impl Future<Output = Result<IdpIdentity, IdpError>> + Send;
}

/// The explicit endpoints of a provider without discovery (`PLANNER_OIDC_AUTH_ENDPOINT`,
/// `PLANNER_OIDC_TOKEN_ENDPOINT`, `PLANNER_OIDC_JWKS_URI`, `PLANNER_OIDC_USERINFO_ENDPOINT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplicitEndpoints {
    /// The authorization endpoint.
    pub authorization: String,
    /// The token endpoint.
    pub token: String,
    /// The JWKS URI.
    pub jwks: String,
    /// The `UserInfo` endpoint, optional.
    pub userinfo: Option<String>,
}

/// The configuration of [`IdentityProvider`] (operations.md, Configuration; security.md SE1).
#[derive(Clone, PartialEq, Eq)]
pub struct IdentityProviderConfig {
    /// `PLANNER_OIDC_ISSUER`.
    pub issuer: String,
    /// `PLANNER_OIDC_CLIENT_ID`.
    pub client_id: String,
    /// `PLANNER_OIDC_CLIENT_SECRET` (secret).
    pub client_secret: String,
    /// `PLANNER_PUBLIC_URL` + `/auth/callback`.
    pub redirect_url: String,
    /// The explicit endpoints; `None` uses discovery.
    pub endpoints: Option<ExplicitEndpoints>,
}

impl fmt::Debug for IdentityProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentityProviderConfig")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("redirect_url", &self.redirect_url)
            .field("endpoints", &self.endpoints)
            .finish()
    }
}

/// A configuration [`IdentityProvider::new`] refuses.
#[derive(Debug)]
pub enum IdpConfigError {
    /// A URL of the configuration does not parse; the text names it.
    Url(String),
    /// The HTTP client could not be built.
    Http(reqwest::Error),
}

impl fmt::Display for IdpConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(what) => write!(f, "invalid OIDC URL: {what}"),
            Self::Http(e) => write!(f, "cannot build the OIDC HTTP client: {e}"),
        }
    }
}

impl Error for IdpConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Url(_) => None,
            Self::Http(e) => Some(e),
        }
    }
}

/// The validated explicit endpoints.
#[derive(Debug, Clone)]
struct Explicit {
    authorization: AuthUrl,
    token: TokenUrl,
    jwks: JsonWebKeySetUrl,
    userinfo: Option<UserInfoUrl>,
}

/// The provider as last read: its metadata (discovery) and its JWKS.
#[derive(Debug, Clone)]
enum Provider {
    /// Discovered metadata, with the JWKS inside it.
    Discovered(Box<CoreProviderMetadata>),
    /// Explicit endpoints and the JWKS read from the configured URI.
    Explicit(CoreJsonWebKeySet),
}

impl Provider {
    /// The algorithms the ID Token verifier accepts (FR-IDN-024): all of
    /// [`ID_TOKEN_SIGNING_ALGS`] with explicit endpoints; with discovery, those of them the
    /// provider advertises in `id_token_signing_alg_values_supported`, so an advertised
    /// symmetric algorithm or `none` is never accepted.
    fn id_token_algs(&self) -> Vec<CoreJwsSigningAlgorithm> {
        match self {
            Self::Explicit(_) => ID_TOKEN_SIGNING_ALGS.to_vec(),
            Self::Discovered(metadata) => {
                let advertised = metadata.id_token_signing_alg_values_supported();
                ID_TOKEN_SIGNING_ALGS
                    .iter()
                    .filter(|alg| advertised.contains(alg))
                    .cloned()
                    .collect()
            }
        }
    }
}

/// `IIdentityProvider` on `openidconnect` 4.1.0 over a `reqwest` 0.13.5 client with `rustls`
/// and redirects disabled (security.md SE1, OIDC login, step 1).
pub struct IdentityProvider {
    http: reqwest::Client,
    issuer: IssuerUrl,
    client_id: ClientId,
    client_secret: ClientSecret,
    redirect_url: RedirectUrl,
    explicit: Option<Explicit>,
    provider: RwLock<Option<Arc<Provider>>>,
}

impl fmt::Debug for IdentityProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentityProvider")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("redirect_url", &self.redirect_url)
            .finish_non_exhaustive()
    }
}

impl IdentityProvider {
    /// The provider of `config`; refuses a URL that does not parse. No request is made: the
    /// metadata is read on first use.
    pub fn new(config: IdentityProviderConfig) -> Result<Self, IdpConfigError> {
        let url = |what: &str, e: openidconnect::url::ParseError| {
            IdpConfigError::Url(format!("{what}: {e}"))
        };
        let explicit = match config.endpoints {
            None => None,
            Some(e) => Some(Explicit {
                authorization: AuthUrl::new(e.authorization)
                    .map_err(|err| url("authorization endpoint", err))?,
                token: TokenUrl::new(e.token).map_err(|err| url("token endpoint", err))?,
                jwks: JsonWebKeySetUrl::new(e.jwks).map_err(|err| url("JWKS URI", err))?,
                userinfo: e
                    .userinfo
                    .map(UserInfoUrl::new)
                    .transpose()
                    .map_err(|err| url("UserInfo endpoint", err))?,
            }),
        };
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(IdpConfigError::Http)?;
        Ok(Self {
            http,
            issuer: IssuerUrl::new(config.issuer).map_err(|e| url("issuer", e))?,
            client_id: ClientId::new(config.client_id),
            client_secret: ClientSecret::new(config.client_secret),
            redirect_url: RedirectUrl::new(config.redirect_url)
                .map_err(|e| url("redirect URL", e))?,
            explicit,
            provider: RwLock::new(None),
        })
    }

    /// The provider as cached, read on first use.
    async fn provider(&self) -> Result<Arc<Provider>, IdpError> {
        let cached = self
            .provider
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match cached {
            Some(provider) => Ok(provider),
            None => self.refresh().await,
        }
    }

    /// Reads the provider afresh (metadata and JWKS) and caches it.
    async fn refresh(&self) -> Result<Arc<Provider>, IdpError> {
        let http = http_client(&self.http);
        let provider = match &self.explicit {
            Some(explicit) => Provider::Explicit(
                JsonWebKeySet::fetch_async(&explicit.jwks, &http)
                    .await
                    .map_err(|e| IdpError::Unavailable(format!("JWKS: {e}")))?,
            ),
            None => Provider::Discovered(Box::new(
                CoreProviderMetadata::discover_async(self.issuer.clone(), &http)
                    .await
                    .map_err(|e| IdpError::Unavailable(format!("discovery: {e}")))?,
            )),
        };
        let provider = Arc::new(provider);
        *self
            .provider
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&provider));
        Ok(provider)
    }

    /// The client authentication of the token request (security.md, OIDC login, step 3):
    /// `client_secret_basic` when the metadata omits the methods or lists it, otherwise
    /// `client_secret_post` when listed; with neither the login fails.
    fn auth_type(provider: &Provider) -> Result<AuthType, IdpError> {
        let Provider::Discovered(metadata) = provider else {
            return Ok(AuthType::BasicAuth);
        };
        match metadata.token_endpoint_auth_methods_supported() {
            None => Ok(AuthType::BasicAuth),
            Some(methods) if methods.contains(&CoreClientAuthMethod::ClientSecretBasic) => {
                Ok(AuthType::BasicAuth)
            }
            Some(methods) if methods.contains(&CoreClientAuthMethod::ClientSecretPost) => {
                Ok(AuthType::RequestBody)
            }
            Some(_) => Err(IdpError::Unavailable(
                "the provider offers neither client_secret_basic nor client_secret_post".into(),
            )),
        }
    }

    /// One attempt of [`IIdentityProvider::complete`] with `provider`.
    async fn complete_with(
        &self,
        provider: &Provider,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<IdpIdentity, Attempt> {
        let auth_type = Self::auth_type(provider).map_err(Attempt::Failed)?;
        let algs = provider.id_token_algs();
        match (provider, &self.explicit) {
            (Provider::Discovered(metadata), _) => {
                let client = CoreClient::from_provider_metadata(
                    (**metadata).clone(),
                    self.client_id.clone(),
                    Some(self.client_secret.clone()),
                )
                .set_redirect_uri(self.redirect_url.clone())
                .set_auth_type(auth_type);
                self.exchange(&client, &algs, code, pkce_verifier, nonce)
                    .await
            }
            (Provider::Explicit(jwks), Some(explicit)) => {
                let client =
                    CoreClient::new(self.client_id.clone(), self.issuer.clone(), jwks.clone())
                        .set_client_secret(self.client_secret.clone())
                        .set_auth_uri(explicit.authorization.clone())
                        .set_token_uri(explicit.token.clone())
                        .set_redirect_uri(self.redirect_url.clone())
                        .set_auth_type(auth_type);
                match &explicit.userinfo {
                    Some(userinfo) => {
                        let client = client.set_user_info_url(userinfo.clone());
                        self.exchange(&client, &algs, code, pkce_verifier, nonce)
                            .await
                    }
                    None => {
                        self.exchange(&client, &algs, code, pkce_verifier, nonce)
                            .await
                    }
                }
            }
            (Provider::Explicit(_), None) => Err(Attempt::Failed(IdpError::Unavailable(
                "explicit provider state without explicit endpoints".into(),
            ))),
        }
    }

    /// The code exchange, ID Token validation and `UserInfo` read with `client`; the ID Token
    /// must be signed with one of `algs` (FR-IDN-024).
    async fn exchange<Cl: OidcClient>(
        &self,
        client: &Cl,
        algs: &[CoreJwsSigningAlgorithm],
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<IdpIdentity, Attempt> {
        let http = http_client(&self.http);
        let unavailable = |what: String| Attempt::Failed(IdpError::Unavailable(what));
        let response = client
            .code_request(AuthorizationCode::new(code.to_owned()))
            .map_err(|e| unavailable(format!("token request: {e}")))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_owned()))
            .request_async(&http)
            .await
            .map_err(|e| unavailable(format!("token endpoint: {e}")))?;
        let id_token = response
            .id_token()
            .ok_or_else(|| unavailable("the token response has no ID Token".into()))?;
        let nonce = Nonce::new(nonce.to_owned());
        let verifier = client.verifier().set_allowed_algs(algs.iter().cloned());
        let claims = match id_token.claims(&verifier, &nonce) {
            Ok(claims) => claims,
            Err(ClaimsVerificationError::InvalidNonce(_)) => {
                return Err(Attempt::Failed(IdpError::NonceMismatch));
            }
            Err(ClaimsVerificationError::SignatureVerification(
                SignatureVerificationError::NoMatchingKey,
            )) => return Err(Attempt::UnknownKey),
            // The cause is part of the text: "Signature verification failed" alone does not say
            // that the algorithm was refused (FR-IDN-024) or the signature did not verify.
            Err(e) => {
                let cause = e.source().map_or_default(|c| format!(": {c}"));
                return Err(unavailable(format!("ID Token: {e}{cause}")));
            }
        };
        let subject = claims.subject().clone();
        let mut name = claims
            .name()
            .and_then(|n| n.get(None))
            .map(|n| n.as_str().to_owned());
        let mut email = claims.email().map(|e| e.as_str().to_owned());
        // A `UserInfo` failure never blocks the login (FR-IDN-023): the ID Token claims stay.
        if let Some(request) =
            client.user_info_request(response.access_token().clone(), subject.clone())
        {
            match request.request_async::<openidconnect::EmptyAdditionalClaims, _, openidconnect::core::CoreGenderClaim>(&http).await {
                Ok(info) => {
                    name = info
                        .name()
                        .and_then(|n| n.get(None))
                        .map(|n| n.as_str().to_owned())
                        .or(name);
                    email = info.email().map(|e| e.as_str().to_owned()).or(email);
                }
                Err(e) => tracing::warn!(error = %e, "UserInfo request failed; ID Token claims used"),
            }
        }
        Ok(IdpIdentity {
            subject: subject.as_str().to_owned(),
            name,
            email,
        })
    }
}

/// The outcome of one exchange attempt that did not produce an identity.
#[derive(Debug)]
enum Attempt {
    /// The ID Token names a key absent from the cached JWKS: re-fetch and retry once.
    UnknownKey,
    /// Any other failure.
    Failed(IdpError),
}

impl IIdentityProvider for IdentityProvider {
    async fn authorization_url(
        &self,
        state: &str,
        nonce: &str,
        pkce_verifier: &str,
    ) -> Result<String, IdpError> {
        let provider = self.provider().await?;
        let authorization = match (&*provider, &self.explicit) {
            (Provider::Discovered(metadata), _) => metadata.authorization_endpoint().clone(),
            (Provider::Explicit(_), Some(explicit)) => explicit.authorization.clone(),
            (Provider::Explicit(_), None) => {
                return Err(IdpError::Unavailable(
                    "explicit provider state without explicit endpoints".into(),
                ));
            }
        };
        let client = CoreClient::new(
            self.client_id.clone(),
            self.issuer.clone(),
            CoreJsonWebKeySet::default(),
        )
        .set_auth_uri(authorization)
        .set_redirect_uri(self.redirect_url.clone());
        let challenge = PkceCodeChallenge::from_code_verifier_sha256(&PkceCodeVerifier::new(
            pkce_verifier.to_owned(),
        ));
        let state = CsrfToken::new(state.to_owned());
        let nonce = Nonce::new(nonce.to_owned());
        let (url, _, _) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                move || state,
                move || nonce,
            )
            .add_scope(Scope::new("profile".to_owned()))
            .add_scope(Scope::new("email".to_owned()))
            .set_pkce_challenge(challenge)
            .url();
        Ok(url.into())
    }

    async fn complete(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<IdpIdentity, IdpError> {
        let provider = self.provider().await?;
        match self
            .complete_with(&provider, code, pkce_verifier, nonce)
            .await
        {
            Ok(identity) => Ok(identity),
            Err(Attempt::Failed(error)) => Err(error),
            Err(Attempt::UnknownKey) => {
                // An unknown `kid`: the provider may have rotated its keys (security.md, OIDC
                // login, step 1).
                let provider = self.refresh().await?;
                match self
                    .complete_with(&provider, code, pkce_verifier, nonce)
                    .await
                {
                    Ok(identity) => Ok(identity),
                    Err(Attempt::Failed(error)) => Err(error),
                    Err(Attempt::UnknownKey) => Err(IdpError::Unavailable(
                        "the ID Token names a key absent from the provider's JWKS".into(),
                    )),
                }
            }
        }
    }
}

/// The future of one HTTP exchange with the provider. It owns its client handle, so it is
/// `'static`: the `Send` proof of the login futures then needs no higher-ranked lifetime.
type Exchange = Pin<Box<dyn Future<Output = Result<HttpResponse, reqwest::Error>> + Send>>;

/// The async HTTP client closure passed to `openidconnect` (security.md, OIDC login, step 1):
/// each request goes through a handle of `client` (a reference-counted pool), whose redirect
/// policy is `none`.
fn http_client(client: &reqwest::Client) -> impl Fn(HttpRequest) -> Exchange + Sync + 'static {
    let client = client.clone();
    move |request| {
        let client = client.clone();
        Box::pin(async move { send(&client, request).await })
    }
}

/// Sends `request` with `client` and returns the response with its status, headers and body:
/// the async HTTP client of `openidconnect` (security.md, OIDC login, step 1).
async fn send(
    client: &reqwest::Client,
    request: HttpRequest,
) -> Result<HttpResponse, reqwest::Error> {
    let response = client.execute(reqwest::Request::try_from(request)?).await?;
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.bytes().await?.to_vec();
    let mut out = HttpResponse::new(body);
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    Ok(out)
}

/// The token request type of the core client.
type CodeRequest<'a> =
    CodeTokenRequest<'a, StandardErrorResponse<CoreErrorResponseType>, CoreTokenResponse>;

/// The `UserInfo` request type of the core client.
type InfoRequest<'a> = UserInfoRequest<'a, CoreJweContentEncryptionAlgorithm, CoreJsonWebKey>;

/// The operations of the three client shapes (discovered metadata; explicit endpoints with and
/// without `UserInfo`), whose endpoint type states differ.
trait OidcClient: Sync {
    /// The token request for `code`.
    fn code_request(&self, code: AuthorizationCode) -> Result<CodeRequest<'_>, ConfigurationError>;
    /// The ID Token verifier: signature against the JWKS, `iss`, `aud`, `exp`. Its allowed
    /// algorithms are the library's defaults; [`IdentityProvider::exchange`] replaces them
    /// (FR-IDN-024).
    fn verifier(&self) -> CoreIdTokenVerifier<'_>;
    /// The `UserInfo` request, when the provider offers the endpoint.
    fn user_info_request(
        &self,
        token: AccessToken,
        subject: SubjectIdentifier,
    ) -> Option<InfoRequest<'_>>;
}

/// The client built from discovered metadata.
type DiscoveredClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// The client built from explicit endpoints without `UserInfo`.
type ExplicitClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointNotSet,
>;

/// The client built from explicit endpoints with `UserInfo`.
type ExplicitUserInfoClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointSet,
>;

impl OidcClient for DiscoveredClient {
    fn code_request(&self, code: AuthorizationCode) -> Result<CodeRequest<'_>, ConfigurationError> {
        self.exchange_code(code)
    }

    fn verifier(&self) -> CoreIdTokenVerifier<'_> {
        self.id_token_verifier()
    }

    fn user_info_request(
        &self,
        token: AccessToken,
        subject: SubjectIdentifier,
    ) -> Option<InfoRequest<'_>> {
        self.user_info(token, Some(subject)).ok()
    }
}

impl OidcClient for ExplicitClient {
    fn code_request(&self, code: AuthorizationCode) -> Result<CodeRequest<'_>, ConfigurationError> {
        Ok(self.exchange_code(code))
    }

    fn verifier(&self) -> CoreIdTokenVerifier<'_> {
        self.id_token_verifier()
    }

    fn user_info_request(
        &self,
        _token: AccessToken,
        _subject: SubjectIdentifier,
    ) -> Option<InfoRequest<'_>> {
        None
    }
}

impl OidcClient for ExplicitUserInfoClient {
    fn code_request(&self, code: AuthorizationCode) -> Result<CodeRequest<'_>, ConfigurationError> {
        Ok(self.exchange_code(code))
    }

    fn verifier(&self) -> CoreIdTokenVerifier<'_> {
        self.id_token_verifier()
    }

    fn user_info_request(
        &self,
        token: AccessToken,
        subject: SubjectIdentifier,
    ) -> Option<InfoRequest<'_>> {
        Some(self.user_info(token, Some(subject)))
    }
}
