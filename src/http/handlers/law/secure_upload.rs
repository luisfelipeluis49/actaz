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

pub struct SecureFile {
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

pub struct SecureMultiUpload {
    pub fields: HashMap<String, String>,
    pub files: Vec<SecureFile>,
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

    while let Some(mut field) = multipart.next_field().await.map_err(map_multer_error)? {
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
            while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
                if bytes.len().saturating_add(chunk.len()) > max_file_bytes {
                    return Err(field_error(file_name, oversized_file_message(file_name)));
                }
                bytes.extend_from_slice(&chunk);
            }
            file_bytes = Some(bytes);
        } else {
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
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

/// Parses an Agent/Assistente prompt submission in memory, supporting JSON, URL-encoded forms
/// (no attachments), and bounded multipart uploads (0..`max_files` attachments) without temp files.
pub async fn parse_multi(
    request: SecureMultipartRequest,
    file_field: &str,
    max_file_bytes: usize,
    max_files: usize,
    max_total_bytes: usize,
) -> laravel::Result<SecureMultiUpload> {
    let (parts, body) = request.0.into_parts();
    let content_type = parts
        .headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| laravel::abort(400))?
        .to_owned();

    if content_type.starts_with("application/json") {
        let body = Limited::new(body, MAX_TEXT_BYTES)
            .collect()
            .await
            .map_err(|_| laravel::abort(413))?
            .to_bytes();
        let map: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&body).map_err(|_| laravel::abort(400))?;
        let mut fields = HashMap::new();
        for (key, value) in map {
            if key == "_token" || key == "_method" {
                continue;
            }
            match value {
                serde_json::Value::String(s) => {
                    fields.insert(key, s);
                }
                serde_json::Value::Number(n) => {
                    fields.insert(key, n.to_string());
                }
                serde_json::Value::Bool(b) => {
                    fields.insert(key, b.to_string());
                }
                serde_json::Value::Null => {}
                serde_json::Value::Array(items) if key == file_field && items.is_empty() => {}
                _ => return Err(laravel::abort(400)),
            }
        }
        return Ok(SecureMultiUpload {
            fields,
            files: Vec::new(),
        });
    }

    if content_type.starts_with("application/x-www-form-urlencoded") {
        let body = Limited::new(body, MAX_TEXT_BYTES)
            .collect()
            .await
            .map_err(|_| laravel::abort(413))?
            .to_bytes();
        let fields = parse_urlencoded(&body)?;
        return Ok(SecureMultiUpload {
            fields,
            files: Vec::new(),
        });
    }

    if !content_type.starts_with("multipart/form-data") {
        return Err(laravel::abort(400));
    }

    let boundary = multer::parse_boundary(&content_type).map_err(|_| laravel::abort(400))?;
    let limit = max_total_bytes.saturating_add(2 * MULTIPART_OVERHEAD_BYTES);
    let mut multipart = multer::Multipart::new(Limited::new(body, limit).into_data_stream(), boundary);
    let mut fields = HashMap::new();
    let mut files = Vec::new();
    let mut text_bytes = 0_usize;
    let mut total_file_bytes = 0_usize;
    let mut field_count = 0_usize;
    let bracket_field = format!("{file_field}[]");

    while let Some(mut field) = multipart.next_field().await.map_err(map_multer_error)? {
        field_count += 1;
        if field_count > MAX_FIELDS {
            return Err(laravel::abort(413));
        }
        let Some(name) = field.name().map(str::to_owned) else {
            return Err(laravel::abort(400));
        };
        if field.file_name().is_some() {
            if name != file_field && name != bracket_field {
                return Err(field_error(file_field, "Campo de anexo inválido."));
            }
            if files.len() >= max_files {
                return Err(field_error(file_field, "Envie no máximo 5 anexos por solicitação."));
            }
            let declared_type = field.content_type().map(|m| m.to_string());
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
                if bytes.len().saturating_add(chunk.len()) > max_file_bytes {
                    return Err(field_error(file_field, "Cada anexo deve ter até 10 MB."));
                }
                total_file_bytes = total_file_bytes.saturating_add(chunk.len());
                if total_file_bytes > max_total_bytes {
                    return Err(field_error(
                        file_field,
                        "O tamanho total dos anexos não pode ultrapassar 15 MB por solicitação.",
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }
            if bytes.is_empty() {
                continue;
            }
            files.push(SecureFile {
                content_type: declared_type,
                bytes,
            });
        } else {
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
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

    Ok(SecureMultiUpload { fields, files })
}

fn map_multer_error(err: multer::Error) -> laravel::Error {
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(&err);
    while let Some(source) = current {
        if source.is::<http_body_util::LengthLimitError>() {
            return laravel::abort(413);
        }
        current = source.source();
    }
    laravel::abort(400)
}

fn parse_urlencoded(body: &[u8]) -> laravel::Result<HashMap<String, String>> {
    let raw = std::str::from_utf8(body).map_err(|_| laravel::abort(400))?;
    let mut fields = HashMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(k)?;
        let val = percent_decode(v)?;
        if key != "_token" && key != "_method" {
            fields.insert(key, val);
        }
    }
    Ok(fields)
}

fn percent_decode(input: &str) -> laravel::Result<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| laravel::abort(400))?;
                let byte = u8::from_str_radix(hex, 16).map_err(|_| laravel::abort(400))?;
                out.push(byte);
                i += 3;
            }
            b'%' => return Err(laravel::abort(400)),
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| laravel::abort(400))
}

fn missing_file_message(file_name: &str) -> &'static str {
    match file_name {
        "proof" => "Anexe o comprovante.",
        "logo" | "favicon" => "Selecione uma imagem válida.",
        _ => "Anexe o arquivo do documento.",
    }
}

fn oversized_file_message(file_name: &str) -> &'static str {
    match file_name {
        "proof" => "O comprovante deve ter no máximo 5 MB.",
        "logo" => "O logotipo deve ter no máximo 2 MB.",
        "favicon" => "O favicon deve ter no máximo 512 KB.",
        _ => "O documento deve ter até 10 MB.",
    }
}
