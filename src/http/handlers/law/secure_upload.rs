use std::collections::HashMap;

use axum::body::Body;
use axum::extract::FromRequest;
use http_body_util::{BodyExt, Limited};

use crate::services::crm_funnel::field_error;

const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_FIELDS: usize = 20;
const MULTIPART_OVERHEAD_BYTES: usize = 1024 * 1024;

pub struct SecureMultipartRequest(http::Request<Body>);

impl<S: Send + Sync> FromRequest<S> for SecureMultipartRequest {
    type Rejection = laravel::Error;

    async fn from_request(request: http::Request<Body>, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(request))
    }
}

pub struct SecureUpload {
    pub fields: HashMap<String, String>,
    pub bytes: Vec<u8>,
}

/// Parses the two legal-document upload forms in memory so Laravel never stages their plaintext
/// in its general-purpose named temporary files.
pub async fn parse(
    request: SecureMultipartRequest,
    file_name: &str,
    max_file_bytes: usize,
) -> laravel::Result<SecureUpload> {
    let (parts, body) = request.0.into_parts();
    let content_type = parts
        .headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| laravel::abort(400))?
        .to_owned();
    if content_type.starts_with("application/x-www-form-urlencoded") {
        // Forms without an attachment use Laravel's normal text encoding. Bound and discard it, then report the
        // missing file through the same pt-BR field-validation path as a multipart form with no file part.
        let body = Limited::new(body, MAX_TEXT_BYTES)
            .collect()
            .await
            .map_err(|_| laravel::abort(413))?;
        let _bounded_text = body.to_bytes();
        return Err(field_error(file_name, missing_file_message(file_name)));
    }
    if !content_type.starts_with("multipart/form-data") {
        return Err(laravel::abort(400));
    }
    let boundary = multer::parse_boundary(&content_type).map_err(|_| laravel::abort(400))?;
    let limit = max_file_bytes.saturating_add(MULTIPART_OVERHEAD_BYTES);
    let mut multipart = multer::Multipart::new(Limited::new(body, limit).into_data_stream(), boundary);
    let mut fields = HashMap::new();
    let mut text_bytes = 0_usize;
    let mut file_bytes = None;
    let mut field_count = 0;

    while let Some(mut field) = multipart.next_field().await.map_err(|_| laravel::abort(400))? {
        field_count += 1;
        if field_count > MAX_FIELDS {
            return Err(laravel::abort(413));
        }
        let Some(name) = field.name().map(str::to_owned) else {
            return Err(laravel::abort(400));
        };
        if field.file_name().is_some() {
            if name != file_name || file_bytes.is_some() {
                return Err(field_error(file_name, "Envie apenas um arquivo por vez."));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| laravel::abort(400))? {
                if bytes.len().saturating_add(chunk.len()) > max_file_bytes {
                    return Err(field_error(file_name, oversized_file_message(file_name)));
                }
                bytes.extend_from_slice(&chunk);
            }
            file_bytes = Some(bytes);
        } else {
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| laravel::abort(400))? {
                text_bytes = text_bytes.saturating_add(chunk.len());
                if text_bytes > MAX_TEXT_BYTES {
                    return Err(laravel::abort(413));
                }
                bytes.extend_from_slice(&chunk);
            }
            let value = String::from_utf8(bytes).map_err(|_| laravel::abort(400))?;
            if name != "_token" && name != "_method" && fields.insert(name.clone(), value).is_some() {
                return Err(field_error(&name, "Informe apenas um valor para este campo."));
            }
        }
    }

    let bytes = file_bytes.ok_or_else(|| field_error(file_name, missing_file_message(file_name)))?;
    Ok(SecureUpload { fields, bytes })
}

fn missing_file_message(file_name: &str) -> &'static str {
    if file_name == "proof" {
        "Anexe o comprovante."
    } else {
        "Anexe o arquivo do documento."
    }
}

fn oversized_file_message(file_name: &str) -> &'static str {
    if file_name == "proof" {
        "O comprovante deve ter no máximo 5 MB."
    } else {
        "O documento deve ter até 10 MB."
    }
}
