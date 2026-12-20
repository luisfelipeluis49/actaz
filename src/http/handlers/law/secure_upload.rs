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

fn content_type_of(parts: &http::request::Parts) -> laravel::Result<String> {
    parts
        .headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .ok_or_else(|| laravel::abort(400))
}

/// Reads a text body of at most `MAX_TEXT_BYTES`.
async fn read_text_body(body: Body) -> laravel::Result<multer::bytes::Bytes> {
    let collected = Limited::new(body, MAX_TEXT_BYTES)
        .collect()
        .await
        .map_err(|_| laravel::abort(413))?;
    Ok(collected.to_bytes())
}

fn multipart_of(content_type: &str, body: Body, limit: usize) -> laravel::Result<multer::Multipart<'static>> {
    if !content_type.starts_with("multipart/form-data") {
        return Err(laravel::abort(400));
    }
    let boundary = multer::parse_boundary(content_type).map_err(|_| laravel::abort(400))?;
    Ok(multer::Multipart::new(
        Limited::new(body, limit).into_data_stream(),
        boundary,
    ))
}

/// Reads a text field within the shared `MAX_TEXT_BYTES` budget.
async fn read_text_field(field: &mut multer::Field<'_>, text_bytes: &mut usize) -> laravel::Result<String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
        *text_bytes = text_bytes.saturating_add(chunk.len());
        if *text_bytes > MAX_TEXT_BYTES {
            return Err(laravel::abort(413));
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| laravel::abort(400))
}

fn store_text_field(fields: &mut HashMap<String, String>, name: String, value: String) -> laravel::Result<()> {
    if name != "_token" && name != "_method" && fields.insert(name.clone(), value).is_some() {
        return Err(field_error(&name, "Informe apenas um valor para este campo."));
    }
    Ok(())
}

fn next_field_name(field: &multer::Field<'_>, field_count: &mut usize) -> laravel::Result<String> {
    *field_count += 1;
    if *field_count > MAX_FIELDS {
        return Err(laravel::abort(413));
    }
    field.name().map(str::to_owned).ok_or_else(|| laravel::abort(400))
}

/// Parses the two legal-document upload forms in memory so Laravel never stages their plaintext
/// in its general-purpose named temporary files.
pub async fn parse(
    request: SecureMultipartRequest,
    file_name: &str,
    max_file_bytes: usize,
) -> laravel::Result<SecureUpload> {
    let (parts, body) = request.0.into_parts();
    let content_type = content_type_of(&parts)?;
    if content_type.starts_with("application/x-www-form-urlencoded") {
        // Forms without an attachment use Laravel's normal text encoding. Bound and discard it, then report the
        // missing file through the same pt-BR field-validation path as a multipart form with no file part.
        let _bounded_text = read_text_body(body).await?;
        return Err(field_error(file_name, missing_file_message(file_name)));
    }
    let limit = max_file_bytes.saturating_add(MULTIPART_OVERHEAD_BYTES);
    let mut multipart = multipart_of(&content_type, body, limit)?;
    let mut fields = HashMap::new();
    let mut text_bytes = 0_usize;
    let mut file_bytes = None;
    let mut field_count = 0;

    while let Some(mut field) = multipart.next_field().await.map_err(map_multer_error)? {
        let name = next_field_name(&field, &mut field_count)?;
        if field.file_name().is_none() {
            let value = read_text_field(&mut field, &mut text_bytes).await?;
            store_text_field(&mut fields, name, value)?;
            continue;
        }
        if name != file_name || file_bytes.is_some() {
            return Err(field_error(file_name, "Envie apenas um arquivo por vez."));
        }
        file_bytes = Some(read_file_field(&mut field, file_name, max_file_bytes).await?);
    }

    let bytes = file_bytes.ok_or_else(|| field_error(file_name, missing_file_message(file_name)))?;
    Ok(SecureUpload { fields, bytes })
}

async fn read_file_field(
    field: &mut multer::Field<'_>,
    file_name: &str,
    max_file_bytes: usize,
) -> laravel::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
        if bytes.len().saturating_add(chunk.len()) > max_file_bytes {
            return Err(field_error(file_name, oversized_file_message(file_name)));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Limits for an assistant submission with attachments.
struct AttachmentLimits<'a> {
    file_field: &'a str,
    max_file_bytes: usize,
    max_files: usize,
    max_total_bytes: usize,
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
    let content_type = content_type_of(&parts)?;
    if content_type.starts_with("application/json") {
        let fields = parse_json_fields(&read_text_body(body).await?, file_field)?;
        return Ok(SecureMultiUpload {
            fields,
            files: Vec::new(),
        });
    }
    if content_type.starts_with("application/x-www-form-urlencoded") {
        let fields = parse_urlencoded(&read_text_body(body).await?)?;
        return Ok(SecureMultiUpload {
            fields,
            files: Vec::new(),
        });
    }
    let limits = AttachmentLimits {
        file_field,
        max_file_bytes,
        max_files,
        max_total_bytes,
    };
    let limit = max_total_bytes.saturating_add(2 * MULTIPART_OVERHEAD_BYTES);
    parse_multipart_attachments(multipart_of(&content_type, body, limit)?, &limits).await
}

fn parse_json_fields(body: &[u8], file_field: &str) -> laravel::Result<HashMap<String, String>> {
    let map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(body).map_err(|_| laravel::abort(400))?;
    let mut fields = HashMap::new();
    for (key, value) in map {
        if key == "_token" || key == "_method" {
            continue;
        }
        let text = match value {
            serde_json::Value::String(s) => s,
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Null => continue,
            serde_json::Value::Array(items) if key == file_field && items.is_empty() => continue,
            _ => return Err(laravel::abort(400)),
        };
        fields.insert(key, text);
    }
    Ok(fields)
}

async fn parse_multipart_attachments(
    mut multipart: multer::Multipart<'static>,
    limits: &AttachmentLimits<'_>,
) -> laravel::Result<SecureMultiUpload> {
    let file_field = limits.file_field;
    let mut fields = HashMap::new();
    let mut files = Vec::new();
    let mut text_bytes = 0_usize;
    let mut total_file_bytes = 0_usize;
    let mut field_count = 0_usize;
    let bracket_field = format!("{file_field}[]");

    while let Some(mut field) = multipart.next_field().await.map_err(map_multer_error)? {
        let name = next_field_name(&field, &mut field_count)?;
        if field.file_name().is_none() {
            let value = read_text_field(&mut field, &mut text_bytes).await?;
            store_text_field(&mut fields, name, value)?;
            continue;
        }
        if name != file_field && name != bracket_field {
            return Err(field_error(file_field, "Campo de anexo inválido."));
        }
        if files.len() >= limits.max_files {
            return Err(field_error(file_field, "Envie no máximo 5 anexos por solicitação."));
        }
        let content_type = field.content_type().map(|m| m.to_string());
        let bytes = read_attachment(&mut field, limits, &mut total_file_bytes).await?;
        if !bytes.is_empty() {
            files.push(SecureFile { content_type, bytes });
        }
    }

    Ok(SecureMultiUpload { fields, files })
}

async fn read_attachment(
    field: &mut multer::Field<'_>,
    limits: &AttachmentLimits<'_>,
    total_file_bytes: &mut usize,
) -> laravel::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(map_multer_error)? {
        if bytes.len().saturating_add(chunk.len()) > limits.max_file_bytes {
            return Err(field_error(limits.file_field, "Cada anexo deve ter até 10 MB."));
        }
        *total_file_bytes = total_file_bytes.saturating_add(chunk.len());
        if *total_file_bytes > limits.max_total_bytes {
            return Err(field_error(
                limits.file_field,
                "O tamanho total dos anexos não pode ultrapassar 15 MB por solicitação.",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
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
        "proof" | "receipt" => "Anexe o comprovante.",
        "logo" | "favicon" => "Selecione uma imagem válida.",
        "pfx" => "Anexe o arquivo .pfx ou .p12 do certificado A1.",
        _ => "Anexe o arquivo do documento.",
    }
}

fn oversized_file_message(file_name: &str) -> &'static str {
    match file_name {
        "proof" | "receipt" => "O comprovante deve ter no máximo 5 MB.",
        "logo" => "O logotipo deve ter no máximo 2 MB.",
        "favicon" => "O favicon deve ter no máximo 512 KB.",
        "pfx" => "O arquivo do certificado A1 deve ter no máximo 256 KB.",
        _ => "O documento deve ter até 10 MB.",
    }
}
