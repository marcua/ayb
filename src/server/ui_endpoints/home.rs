use crate::error::AybError;
use crate::server::config::AybConfig;
use crate::server::ui_endpoints::auth::{
    authentication_details, init_ayb_client, COOKIE_FOR_LOGOUT,
};
use crate::server::ui_endpoints::templates::ok_response;
use actix_web::{
    get,
    http::header::{HeaderValue, LOCATION, SET_COOKIE},
    web, HttpRequest, HttpResponse, Result,
};

#[get("/")]
pub async fn home(req: HttpRequest, ayb_config: web::Data<AybConfig>) -> Result<HttpResponse> {
    let client = init_ayb_client(&ayb_config, &req);

    // Logged-in users go to their profile, which serves as a dashboard.
    let mut has_invalid_token = false;
    if let Some(details) = authentication_details(&req) {
        match client.entity_details(&details.entity).await {
            Ok(entity) => {
                return Ok(HttpResponse::Found()
                    .insert_header((LOCATION, format!("/{}", entity.slug)))
                    .finish())
            }
            Err(AybError::InvalidToken { .. }) => has_invalid_token = true,
            Err(_) => {}
        }
    }

    // The homepage is still useful without the list, so don't fail if we
    // can't retrieve it.
    let databases = match client.list_public_databases().await {
        Ok(response) => response.databases,
        Err(err) => {
            eprintln!("Unable to list public databases: {err}");
            Vec::new()
        }
    };

    let mut context = tera::Context::new();
    context.insert("databases", &databases);
    let mut response = ok_response("home.html", &context)?;
    if has_invalid_token {
        // Pages reject expired and revoked tokens rather than treating
        // them as anonymous, so the links on this page would 404 if we
        // didn't clear the cookie.
        response
            .headers_mut()
            .insert(SET_COOKIE, HeaderValue::from_static(COOKIE_FOR_LOGOUT));
    }
    Ok(response)
}
