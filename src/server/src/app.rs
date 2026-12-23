//! Request plumbing: shared state, the per-request context, rendering with
//! the base template context, errors, and the single dispatcher that maps the
//! Django-style route table to handlers.

use minijinja::value::Serde;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use minijinja::Environment;
use minijinja::value::Value;
use serde::Serialize;
use sqlx::PgPool;

use crate::auth::{self, User};
use crate::catalog;
use crate::config::Config;
use crate::handlers;
use crate::routes::{self, Resolved};

pub struct AppState {
    pub config: Config,
    pub db: PgPool,
    pub env: Environment<'static>,
}

pub type Shared = Arc<AppState>;

/// Largest upload request (all files and fields together). Nginx's
/// `client_max_body_size` must be at least this.
pub const MAX_UPLOAD_BYTES: usize = 128 * 1024 * 1024;
/// Largest single uploaded file. Phone camera originals are 2-15 MB; the
/// upload page shrinks them before sending, so this only guards originals.
pub const MAX_UPLOAD_FILE_BYTES: usize = 40 * 1024 * 1024;
const MAX_FORM_BYTES: usize = 16 * 1024 * 1024;
const MAX_LOOKUP_BYTES: usize = 4 * 1024;

pub struct Req {
    pub method: Method,
    /// Raw (percent-encoded) path.
    pub raw_path: String,
    /// Decoded path, like Django's request.path.
    pub path: String,
    pub raw_query: Option<String>,
    pub query: Vec<(String, String)>,
    pub headers: HeaderMap,
    pub route: Resolved,
    pub user: Option<User>,
    pub csrf_token: String,
    pub new_csrf: bool,
    pub body: Mutex<Option<Body>>,
}

impl Req {
    /// Last value for a query key, like Django's QueryDict.get().
    pub fn get(&self, key: &str) -> Option<&str> {
        self.query.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn is_ajax(&self) -> bool {
        self.headers.get("x-requested-with").and_then(|v| v.to_str().ok()) == Some("XMLHttpRequest")
    }

    pub fn is_post(&self) -> bool {
        self.method == Method::POST
    }

    pub fn full_path(&self) -> String {
        match &self.raw_query {
            Some(q) if !q.is_empty() => format!("{}?{}", self.raw_path, q),
            _ => self.raw_path.clone(),
        }
    }

    /// Whether the client reached us over HTTPS (Nginx sets the header).
    pub fn secure(&self, _config: &Config) -> bool {
        ["x-forwarded-proto", "x-forwarded-protocol"].iter().any(|h| self.headers.get(*h).and_then(|v| v.to_str().ok()) == Some("https"))
    }

    /// Parse an urlencoded form body and check its CSRF token.
    pub async fn form(&mut self) -> Result<Vec<(String, String)>, AppError> {
        let body = self.body.lock().unwrap().take().unwrap_or_default();
        let bytes = axum::body::to_bytes(body, MAX_FORM_BYTES).await.map_err(|_| AppError::BadRequest("form too large".into()))?;
        let form: Vec<(String, String)> = serde_urlencoded::from_bytes(&bytes).unwrap_or_default();
        let token = form.iter().find(|(k, _)| k == "csrfmiddlewaretoken").map(|(_, v)| v.as_str());
        self.check_csrf(token)?;
        Ok(form)
    }

    /// Parse a small urlencoded body without a CSRF check: only for lookups
    /// that change nothing and are sent by POST to keep what is looked up out
    /// of the URL (and so out of the access log).
    pub async fn lookup_form(&self) -> Result<Vec<(String, String)>, AppError> {
        let body = self.body.lock().unwrap().take().unwrap_or_default();
        let bytes = axum::body::to_bytes(body, MAX_LOOKUP_BYTES).await.map_err(|_| AppError::BadRequest("form too large".into()))?;
        serde_urlencoded::from_bytes(&bytes).map_err(|_| AppError::BadRequest("invalid form".into()))
    }

    /// Multipart body (uploads). The caller checks CSRF with the form field.
    ///
    /// Size limits are set here, not by axum's `Multipart` extractor: the body
    /// was already taken out of the original request, so that extractor would
    /// fall back to its 2 MB default and reject every phone photo.
    pub async fn multipart(&mut self) -> Result<multer::Multipart<'static>, AppError> {
        let body = self.body.lock().unwrap().take().unwrap_or_default();
        let boundary = self
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|ct| multer::parse_boundary(ct).ok())
            .ok_or_else(|| AppError::BadRequest("multipart body required".into()))?;
        let limits = multer::SizeLimit::new().whole_stream(MAX_UPLOAD_BYTES as u64).per_field(MAX_UPLOAD_FILE_BYTES as u64);
        Ok(multer::Multipart::with_constraints(body.into_data_stream(), boundary, multer::Constraints::new().size_limit(limits)))
    }

    /// Django-compatible CSRF check: form field `csrfmiddlewaretoken` or
    /// header `X-CSRFToken` must equal the `csrftoken` cookie.
    pub fn check_csrf(&self, form_token: Option<&str>) -> Result<(), AppError> {
        let header_token = self.headers.get("x-csrftoken").and_then(|v| v.to_str().ok());
        let submitted = form_token.or(header_token).unwrap_or("");
        if !self.new_csrf && auth::csrf_matches(&self.csrf_token, submitted) {
            Ok(())
        } else {
            Err(AppError::Forbidden("CSRF 검증에 실패했습니다. 페이지를 새로고침한 뒤 다시 시도하세요.".into()))
        }
    }
}

/// Words for a failed multipart read, shown on the upload forms.
pub fn upload_error_message(error: &multer::Error) -> String {
    match error {
        multer::Error::FieldSizeExceeded { .. } => {
            format!("사진 한 장이 너무 큽니다. 한 장에 {}MB까지 올릴 수 있습니다.", MAX_UPLOAD_FILE_BYTES / 1024 / 1024)
        }
        multer::Error::StreamSizeExceeded { .. } => {
            format!("한 번에 올리는 사진이 너무 큽니다. 모두 합쳐 {}MB까지 올릴 수 있으니 나눠서 올리세요.", MAX_UPLOAD_BYTES / 1024 / 1024)
        }
        _ => "업로드 중 연결이 끊겼습니다. 네트워크 상태를 확인하고 다시 시도하세요.".into(),
    }
}

#[derive(Debug)]
pub enum AppError {
    NotFound,
    BadRequest(String),
    Forbidden(String),
    Internal(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(error: E) -> Self {
        AppError::Internal(error.into())
    }
}

pub type HandlerResult = Result<Response, AppError>;

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(value) = value.to_str() else { continue };
        for pair in value.split(';') {
            if let Some((k, v)) = pair.trim().split_once('=') {
                if k == name {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

fn reverse_or_root(name: &str) -> String {
    crate::routes::reverse(name, &[]).unwrap_or_else(|| "/".into())
}

/// The tool menu (every category with its tools) as a template value. The
/// catalog is fixed at build time, so it is converted once, not per request.
static TOOL_CATEGORIES: LazyLock<Value> = LazyLock::new(|| {
    let categories: Vec<catalog::CategoryView> = catalog::CATEGORIES.iter().map(|c| c.view()).collect();
    Value::from(Serde(&categories))
});

/// Blog categories for the menu on every page. They change only when edited
/// in the admin, so they are read at most once a minute instead of once per
/// request (every page and every bot 404 used to cost a query).
async fn blog_categories(db: &PgPool) -> Value {
    static CACHE: Mutex<Option<(std::time::Instant, Value)>> = Mutex::new(None);
    const TTL: std::time::Duration = std::time::Duration::from_secs(60);
    if let Some((at, value)) = CACHE.lock().unwrap().as_ref() {
        if at.elapsed() < TTL {
            return value.clone();
        }
    }
    let Ok(rows) = sqlx::query_as::<_, (i64, String)>("SELECT id::int8, name FROM blog_category ORDER BY id").fetch_all(db).await else {
        return Value::from(Serde(Vec::<serde_json::Value>::new()));
    };
    let list: Vec<_> = rows
        .into_iter()
        .map(|(id, name)| serde_json::json!({"id": id, "label": crate::handlers::blog::category_label(&name), "name": name}))
        .collect();
    let value = Value::from(Serde(list));
    *CACHE.lock().unwrap() = Some((std::time::Instant::now(), value.clone()));
    value
}

/// Context shared by every page (Django context processors).
async fn base_context(app: &AppState, req: &Req) -> BTreeMap<String, Value> {
    let mut ctx = BTreeMap::new();
    let site_url = app.config.site_url.clone();
    // Same percent-encoding as the sitemap and reverse() (Korean blog categories).
    let mut canonical = format!("{site_url}{}", crate::routes::encode_path(&req.path));
    if let Some(page) = req.get("page") {
        if !page.is_empty() && page.chars().all(|c| c.is_ascii_digit()) && page.parse::<u64>().map(|p| p > 1).unwrap_or(true) {
            canonical.push_str("?page=");
            canonical.push_str(page);
        }
    }
    ctx.insert("site_url".into(), Value::from(site_url));
    ctx.insert("canonical_url".into(), Value::from(canonical));
    ctx.insert("ad_slots".into(), Value::from(Serde(&app.config.ad_slots)));
    ctx.insert(
        "request".into(),
        Value::from(Serde(serde_json::json!({
            "path": req.path,
            "resolver_match": {"url_name": req.route.url_name(), "namespace": req.route.namespace()},
        }))),
    );

    ctx.insert("tool_categories".into(), TOOL_CATEGORIES.clone());
    let found = catalog::find_tool(req.route.url_name(), &req.route.args);
    let mut current_category = found.map(|(_, c)| c);
    if current_category.is_none() && req.route.name == "tools_category" {
        current_category = catalog::category_by_slug(req.route.param("category"));
    }
    if let Some((tool, category)) = found {
        ctx.insert("current_tool".into(), Value::from(Serde(tool.view())));
        ctx.insert("related_tools".into(), Value::from(Serde(catalog::related_tools(tool, category, 6))));
        ctx.insert("guides".into(), Value::from(Serde(crate::handlers::blog::guides(&app.db, tool.url_name).await)));
    }
    // Seasonal strip under the menu (December to February): 연말정산 and new-year pages.
    let month = chrono::Datelike::month(&crate::util::today_kst());
    if matches!(month, 12 | 1 | 2) {
        let year = crate::holidays::featured_year(crate::util::today_kst());
        let mut links = vec![serde_json::json!({"title": "연말정산 계산기", "url": reverse_or_root("year_end_tax_calculator")})];
        if month != 2 {
            links.push(serde_json::json!({"title": format!("{year} 공휴일·연차 계획"), "url": reverse_or_root("public_holidays")}));
            // 자동차세 1월 연납 (1월 16일~말일): announce from December.
            links.push(serde_json::json!({"title": "자동차세 1월 연납 할인", "url": reverse_or_root("car_tax_calculator")}));
            links.push(serde_json::json!({"title": "연봉 실수령액 표", "url": reverse_or_root("salary_table")}));
        }
        let label = if month == 12 { "새해 준비" } else { "연말정산 시즌" };
        ctx.insert("season".into(), Value::from(Serde(serde_json::json!({"label": label, "links": links}))));
    }
    // Originals box for everyone outside that category (pages per visit).
    if current_category.map(|c| c.slug) != Some("originals") {
        ctx.insert("originals".into(), Value::from(Serde(catalog::originals())));
    }
    if let Some(category) = current_category {
        ctx.insert("current_category".into(), Value::from(Serde(category.view())));
    }

    ctx.insert("blog_categories".into(), blog_categories(&app.db).await);

    let user = match &req.user {
        Some(u) => serde_json::json!({"is_authenticated": true, "username": u.username, "is_staff": u.is_staff, "id": u.id}),
        None => serde_json::json!({"is_authenticated": false}),
    };
    ctx.insert("user".into(), Value::from(Serde(user)));
    ctx.insert("csrf_token".into(), Value::from(req.csrf_token.clone()));
    ctx
}

pub async fn render_with_status<T: Serialize>(app: &AppState, req: &Req, status: StatusCode, template: &str, page: T) -> HandlerResult {
    let mut ctx = base_context(app, req).await;
    if let serde_json::Value::Object(map) = serde_json::to_value(page)? {
        for (k, v) in map {
            ctx.insert(k, Value::from(Serde(v)));
        }
    }
    let tmpl = app.env.get_template(template)?;
    let html = tmpl.render(Value::from(ctx))?;
    let mut response = (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response();
    if req.new_csrf {
        if let Ok(v) = HeaderValue::from_str(&auth::csrf_cookie(&req.csrf_token, req.secure(&app.config))) {
            response.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    Ok(response)
}

pub async fn render<T: Serialize>(app: &AppState, req: &Req, template: &str, page: T) -> HandlerResult {
    render_with_status(app, req, StatusCode::OK, template, page).await
}

pub fn redirect(location: &str, permanent: bool) -> Response {
    let status = if permanent { StatusCode::MOVED_PERMANENTLY } else { StatusCode::FOUND };
    (status, [(header::LOCATION, location.to_string())]).into_response()
}

pub fn json<T: Serialize>(value: &T) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], crate::util::python_json(&serde_json::to_value(value).unwrap_or_default()))
        .into_response()
}

pub fn text(content_type: &'static str, body: String) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

async fn error_response(app: &AppState, req: &Req, error: AppError) -> Response {
    match error {
        AppError::NotFound => render_with_status(app, req, StatusCode::NOT_FOUND, "404.html", serde_json::json!({}))
            .await
            .unwrap_or_else(|_| (StatusCode::NOT_FOUND, "Not Found").into_response()),
        AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg).into_response(),
        AppError::Forbidden(msg) => (StatusCode::FORBIDDEN, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], msg).into_response(),
        AppError::Internal(err) => {
            tracing::error!(path = %req.path, "internal error: {err:#}");
            let body = if app.config.debug { format!("Server Error\n\n{err:#}") } else { "Server Error (500)".to_string() };
            (StatusCode::INTERNAL_SERVER_ERROR, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
        }
    }
}

fn security_headers(headers: &mut HeaderMap) {
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
}

pub async fn dispatch(State(app): State<Shared>, request: Request<Body>) -> Response {
    let (parts, body) = request.into_parts();
    let raw_path = parts.uri.path().to_string();
    let path = percent_encoding::percent_decode_str(&raw_path).decode_utf8_lossy().into_owned();
    let raw_query = parts.uri.query().map(String::from);
    let query: Vec<(String, String)> = raw_query.as_deref().map(|q| serde_urlencoded::from_str(q).unwrap_or_default()).unwrap_or_default();

    let Some(route) = routes::resolve(&path) else {
        // Django APPEND_SLASH: redirect /x to /x/ when that exists.
        if !path.ends_with('/') && routes::resolve(&format!("{path}/")).is_some() {
            let mut location = format!("{raw_path}/");
            if let Some(q) = &raw_query {
                location.push('?');
                location.push_str(q);
            }
            let mut response = redirect(&location, true);
            security_headers(response.headers_mut());
            return response;
        }
        let req = Req {
            method: parts.method,
            raw_path,
            path,
            raw_query,
            query,
            headers: parts.headers,
            route: Resolved::default(),
            user: None,
            csrf_token: String::new(),
            new_csrf: false,
            body: Mutex::new(None),
        };
        let mut response = error_response(&app, &req, AppError::NotFound).await;
        security_headers(response.headers_mut());
        return response;
    };

    let user = match cookie_value(&parts.headers, auth::SESSION_COOKIE) {
        Some(v) => auth::user_from_session(&app.db, &app.config.secret_key, &v).await,
        None => None,
    };
    let (csrf_token, new_csrf) = match cookie_value(&parts.headers, auth::CSRF_COOKIE) {
        Some(t) if t.len() >= 32 && t.chars().all(|c| c.is_ascii_alphanumeric()) => (t, false),
        _ => (auth::random_token(32), true),
    };
    let req = Req {
        method: parts.method,
        raw_path,
        path,
        raw_query,
        query,
        headers: parts.headers,
        route,
        user,
        csrf_token,
        new_csrf,
        body: Mutex::new(Some(body)),
    };
    let snapshot = Req {
        method: req.method.clone(),
        raw_path: req.raw_path.clone(),
        path: req.path.clone(),
        raw_query: req.raw_query.clone(),
        query: req.query.clone(),
        headers: req.headers.clone(),
        route: req.route.clone(),
        user: req.user.clone(),
        csrf_token: req.csrf_token.clone(),
        new_csrf: req.new_csrf,
        body: Mutex::new(None),
    };
    let mut response = match handlers::route(&app, req).await {
        Ok(r) => r,
        Err(e) => error_response(&app, &snapshot, e).await,
    };
    security_headers(response.headers_mut());
    response
}
