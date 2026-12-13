use axum::http::HeaderMap;
use tonpay_crypto::{ApiScope, HashedApiKey};

use crate::ApiError;

/// Authorizes an incoming HTTP request using `Authorization: Bearer <token>` against configured
/// hashed API keys and verifies the required permission scope (`invoices:*`, `payouts:*`, `admin`).
pub fn authorize_request<'a>(
    headers: &HeaderMap,
    keys: &'a [HashedApiKey],
    required_scope: &ApiScope,
) -> Result<&'a HashedApiKey, ApiError> {
    let auth_header = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::unauthorized("missing Authorization: Bearer <api_key> header"))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("malformed Bearer token"))?;

    let matched = keys
        .iter()
        .find(|k| k.matches_token(token))
        .ok_or_else(|| ApiError::unauthorized("invalid API key"))?;

    if !matched.has_scope(required_scope) {
        return Err(ApiError::forbidden(format!(
            "API key '{}' lacks required scope {:?}",
            matched.name, required_scope
        )));
    }

    Ok(matched)
}

/// Authorizes if the key satisfies ANY of the listed scopes (e.g. read-only `/api/v1/status`).
pub fn authorize_any_scope<'a>(
    headers: &HeaderMap,
    keys: &'a [HashedApiKey],
    accepted: &[ApiScope],
) -> Result<&'a HashedApiKey, ApiError> {
    let auth_header = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::unauthorized("missing Authorization header"))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("malformed Bearer token"))?;

    let matched = keys
        .iter()
        .find(|k| k.matches_token(token))
        .ok_or_else(|| ApiError::unauthorized("invalid API key"))?;

    if accepted.iter().any(|s| matched.has_scope(s)) {
        Ok(matched)
    } else {
        Err(ApiError::forbidden(format!(
            "API key '{}' does not hold any permitted scope",
            matched.name
        )))
    }
}
