//! Only the internal OAuth2 Proxy can assert an Authentik identity.
//! Public journey search never traverses this router.
use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use std::time::Duration;
const HOST: &str = "kyss.bjoroy.me";
const PROXY: &str = "http://kyss-session.kyss.svc.cluster.local:4180/oauth2";
const LOGIN: &str = "/oauth2/start";
const CALLBACK: &str = "/oauth2/callback";
const LOGOUT: &str = "/oauth2/sign_out";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Audience {
    Closed,
    Member(String),
    Group,
}

impl Audience {
    fn parse(value: &str) -> Self {
        match value {
            "group" => Self::Group,
            _ => match value.strip_prefix("user:") {
                Some(name) if !name.is_empty() && name == name.trim() => {
                    Self::Member(name.to_owned())
                }
                _ => Self::Closed,
            },
        }
    }

    fn admits(&self, name: &str) -> bool {
        match self {
            Self::Closed => false,
            Self::Member(owner) => owner == name,
            Self::Group => !name.trim().is_empty(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Identity {
    pub subject: String,
    pub name: String,
    pub athens: bool,
}

#[derive(Clone)]
struct Access {
    http: reqwest::Client,
    proxy: String,
    enabled: bool,
    owner: String,
    audience: Audience,
}
impl Access {
    fn configured() -> Self {
        Self {
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .expect("authentik client"),
            proxy: PROXY.into(),
            enabled: std::env::var("KYSS_AUTH_ENABLED").as_deref() == Ok("true"),
            owner: std::env::var("KYSS_ATHENS_SUBJECT").unwrap_or_default(),
            audience: Audience::parse(&std::env::var("KYSS_ATHENS_ACCESS").unwrap_or_default()),
        }
    }
    fn identity(&self, headers: &HeaderMap) -> Option<Identity> {
        let field = |key: &str| {
            headers
                .get(key)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
        };
        let name = field("x-auth-request-preferred-username");
        let subject = field("x-auth-request-user");
        if subject.len() != 64 || !subject.bytes().all(|v| v.is_ascii_hexdigit()) {
            return None;
        }
        let athens = self.audience.admits(name)
            && (self.audience == Audience::Group || self.owner == subject)
            && field("x-auth-request-groups")
                .split(',')
                .any(|s| s.trim() == "kyss-athens");
        Some(Identity {
            subject: subject.into(),
            name: if name.is_empty() {
                "Authentik".into()
            } else {
                name.into()
            },
            athens,
        })
    }
    async fn request(
        &self,
        path: &str,
        headers: &HeaderMap,
    ) -> Result<reqwest::Response, StatusCode> {
        if !self.enabled {
            return Err(StatusCode::NOT_FOUND);
        }
        let mut request = self
            .http
            .get(format!("{}/{path}", self.proxy))
            .header(header::HOST, HOST)
            .header("X-Forwarded-Proto", "https")
            .header("X-Forwarded-Host", HOST);
        if let Some(cookie) = headers.get(header::COOKIE) {
            request = request.header(header::COOKIE, cookie)
        }
        request
            .send()
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }
}

fn cookies(reply: &reqwest::Response, response: &mut Response) {
    for cookie in reply.headers().get_all(header::SET_COOKIE) {
        response
            .headers_mut()
            .append(header::SET_COOKIE, cookie.clone());
    }
}
async fn authorize(
    State((auth, athens)): State<(Access, bool)>,
    mut req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !auth.enabled || (athens && auth.audience == Audience::Closed) {
        return Err(StatusCode::NOT_FOUND);
    }
    if !req.headers().contains_key(header::COOKIE) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let reply = auth.request("auth", req.headers()).await?;
    let mut result = match reply.status() {
        StatusCode::ACCEPTED => match auth.identity(reply.headers()) {
            Some(id) if !athens || id.athens => {
                req.extensions_mut().insert(id);
                next.run(req).await
            }
            _ => StatusCode::FORBIDDEN.into_response(),
        },
        StatusCode::UNAUTHORIZED | StatusCode::FOUND => StatusCode::UNAUTHORIZED.into_response(),
        StatusCode::FORBIDDEN => StatusCode::FORBIDDEN.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    cookies(&reply, &mut result);
    Ok(result)
}

// The return destination is fixed. Never pass a user-supplied redirect,
// page URL, stop query or coordinates to the identity provider.
async fn login(
    State(auth): State<Access>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let path = if uri.path() == LOGOUT {
        "sign_out?rd=%2F".to_owned()
    } else if uri.path() == LOGIN {
        format!(
            "start?rd={}",
            urlencoding::encode(if uri.query() == Some("area=athens") {
                "/search?area=athens"
            } else {
                "/?profile=1"
            })
        )
    } else {
        format!("callback?{}", uri.query().ok_or(StatusCode::BAD_REQUEST)?)
    };
    let response = auth.request(&path, &headers).await?;
    if uri.path() == LOGOUT && response.status().is_success() {
        let mut result = axum::response::Redirect::to("/").into_response();
        cookies(&response, &mut result);
        return Ok(result);
    }
    if !response.status().is_redirection() {
        return Err(if response.status().is_client_error() {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::BAD_GATEWAY
        });
    }
    let location = response
        .headers()
        .get(header::LOCATION)
        .ok_or(StatusCode::BAD_GATEWAY)?;
    let target = location.to_str().map_err(|_| StatusCode::BAD_GATEWAY)?;
    if !(target.starts_with("https://sproyt-security.bjoroy.me/application/o/authorize/?")
        || matches!(target, "/" | "/?profile=1" | "/search?area=athens")
        || target.starts_with("/oauth2/callback?"))
    {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let mut result = Response::new(Body::empty());
    *result.status_mut() = response.status();
    result
        .headers_mut()
        .insert(header::LOCATION, location.clone());
    cookies(&response, &mut result);
    Ok(result)
}
async fn private(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store, private"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    response
}

pub fn router() -> Router {
    protect(crate::athens::api(), Access::configured())
}

fn protect(api: Router, auth: Access) -> Router {
    let profile = crate::profile::router().route_layer(middleware::from_fn_with_state(
        (auth.clone(), false),
        authorize,
    ));
    let api = api
        .route("/access", get(|| async { StatusCode::NO_CONTENT }))
        .route_layer(middleware::from_fn_with_state(
            (auth.clone(), true),
            authorize,
        ));
    Router::new()
        .route(LOGIN, get(login))
        .route(CALLBACK, get(login))
        .route(LOGOUT, get(login))
        .with_state(auth)
        .nest("/api/athens", api)
        .merge(profile)
        .layer(middleware::from_fn(private))
}

#[cfg(test)]
mod tests {
    use super::*;
    const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    async fn bind(routes: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        format!("http://{addr}")
    }
    async fn fake() -> Access {
        let fake = Router::new()
            .route(
                "/auth",
                get(|h: HeaderMap| async move {
                    assert!(!h.contains_key("x-original-url"));
                    assert!(
                        !h.contains_key("x-auth-request-preferred-username")
                            && !h.contains_key("authorization")
                    );
                    let c = h
                        .get("cookie")
                        .and_then(|c| c.to_str().ok())
                        .unwrap_or_default();
                    let (name, groups) = match c {
                        "fixture=allowed" => ("pilot", "friends,kyss-athens"),
                        "fixture=other" => ("other", "kyss-athens"),
                        "fixture=uid" => ("pilot", "kyss-athens"),
                        "fixture=wrong" => ("pilot", "kyss-athens-guest"),
                        "fixture=empty" => return StatusCode::ACCEPTED.into_response(),
                        "fixture=redirect" => return StatusCode::FOUND.into_response(),
                        _ => return StatusCode::UNAUTHORIZED.into_response(),
                    };
                    (
                        StatusCode::ACCEPTED,
                        [
                            ("x-auth-request-preferred-username", name),
                            (
                                "x-auth-request-user",
                                if c == "fixture=uid" { OTHER } else { OWNER },
                            ),
                            ("x-auth-request-groups", groups),
                        ],
                    )
                        .into_response()
                }),
            )
            .route(
                "/sign_out",
                get(|| async {
                    (
                        StatusCode::OK,
                        [(header::SET_COOKIE, "fixture=; Max-Age=0; Path=/")],
                    )
                }),
            )
            .route(
                "/start",
                get(|req: Uri| async move {
                    assert_eq!(req.query().unwrap(), "rd=%2F%3Fprofile%3D1");
                    (
                        StatusCode::FOUND,
                        [(header::LOCATION, "/oauth2/callback?code=test&state=mock")],
                    )
                }),
            )
            .route(
                "/callback",
                get(|req: Uri| async move {
                    assert_eq!(req.query(), Some("code=test&state=mock"));
                    (
                        StatusCode::FOUND,
                        [
                            (header::LOCATION, "/search?area=athens"),
                            (
                                header::SET_COOKIE,
                                "fixture=allowed; Path=/; HttpOnly; SameSite=Lax",
                            ),
                        ],
                    )
                }),
            );
        Access {
            proxy: bind(fake).await,
            enabled: true,
            owner: OWNER.into(),
            audience: Audience::parse("user:pilot"),
            ..Access::configured()
        }
    }
    #[test]
    fn missing_and_malformed_access_never_enable_the_group() {
        for setting in ["", "user:", "user: ", "group ", "pilot", "true"] {
            assert_eq!(Audience::parse(setting), Audience::Closed);
        }
        assert!(!Audience::parse("group").admits(""));
        assert!(!Audience::parse("user:pilot").admits("other"));
    }
    #[tokio::test]
    async fn group_mode_still_requires_the_correct_app_and_group() {
        let mut auth = fake().await;
        auth.audience = Audience::parse("group");
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-auth-request-preferred-username",
            "other".parse().unwrap(),
        );

        headers.insert("x-auth-request-groups", "kyss-athens".parse().unwrap());
        assert!(auth.identity(&headers).is_none());
        headers.insert("x-auth-request-user", OTHER.parse().unwrap());
        assert!(auth.identity(&headers).unwrap().athens);
        headers.insert(
            "x-auth-request-groups",
            "kyss-athens-guest".parse().unwrap(),
        );
        assert!(!auth.identity(&headers).unwrap().athens);
    }
    #[tokio::test]
    async fn only_the_proxy_can_grant_access_and_only_to_the_selected_group_member() {
        let auth = fake().await;
        let client = auth.http.clone();
        let server = bind(protect(crate::athens::api(), auth.clone())).await;
        for (cookie, expected) in [
            ("allowed", 204),
            ("wrong", 403),
            ("uid", 403),
            ("other", 403),
            ("empty", 403),
            ("expired", 401),
            ("redirect", 401),
        ] {
            let result = client
                .get(format!("{server}/api/athens/access"))
                .header("x-auth-request-preferred-username", "pilot")
                .header("authorization", "forged")
                .header(header::COOKIE, format!("fixture={cookie}"))
                .send()
                .await
                .unwrap();
            assert_eq!(result.status().as_u16(), expected);
            assert_eq!(result.headers()[header::CACHE_CONTROL], "no-store, private");
        }
        for path in [
            "stops/search?q=airport",
            "line?id=x",
            "stop?id=x",
            "vehicle?id=x",
            "access",
            "journey",
            "vehicles",
        ] {
            let url = format!("{server}/api/athens/{path}");
            let get = if matches!(path, "journey" | "vehicles") {
                client.post(url)
            } else {
                client.get(url)
            };
            let r = get
                .header("x-auth-request-preferred-username", "pilot")
                .header("x-auth-request-groups", "kyss-athens")
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 401, "{path}");
        }
        let r = client
            .get(format!("{server}{LOGIN}?rd=https://example.org"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 302);
        assert_eq!(
            r.headers()[header::LOCATION],
            "/oauth2/callback?code=test&state=mock"
        );
        let r = client
            .get(format!("{server}{CALLBACK}?code=test&state=mock"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 302);
        assert!(r.headers().contains_key(header::SET_COOKIE));
        assert_eq!(r.headers()[header::LOCATION], "/search?area=athens");
        let logout = client
            .get(format!("{server}{LOGOUT}?rd=https://example.org"))
            .send()
            .await
            .unwrap();
        assert_eq!(logout.headers()[header::LOCATION], "/");
        assert_eq!(
            logout.headers()[header::SET_COOKIE],
            "fixture=; Max-Age=0; Path=/"
        );
        let closed = bind(protect(
            crate::athens::api(),
            Access {
                audience: Audience::Closed,
                ..auth
            },
        ))
        .await;
        let r = client
            .get(format!("{closed}/api/athens/access"))
            .header(header::COOKIE, "fixture=allowed")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);
    }
}
