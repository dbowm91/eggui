//! The pet sheets the owner brought.
//!
//! A pet that ships with the app is drawn from the web bundle. A pet the
//! owner brought is a sheet the server keeps, so the same pet shows up in
//! every browser on the machine rather than in one tab.
//!
//! The sheet is checked before it is kept: it has to be a PNG of the atlas
//! format, because a sheet of the wrong size would be drawn from the wrong
//! cells and the pet would be a picture of something else. The bytes never
//! leave the machine.

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Path as AxumPath, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{AppState, api_error};

/// The atlas format: the size of the sheet, and of one cell of it.
///
/// These are the same numbers the web app reads. They are written out here
/// rather than shared, because the two sides are separate programs and the
/// contract between them is the format itself.
pub(crate) const SPRITE_VERSION: u32 = 2;
pub(crate) const COLUMNS: u32 = 8;
pub(crate) const ROWS: u32 = 11;
pub(crate) const CELL_WIDTH: u32 = 192;
pub(crate) const CELL_HEIGHT: u32 = 208;
pub(crate) const WIDTH: u32 = COLUMNS * CELL_WIDTH;
pub(crate) const HEIGHT: u32 = ROWS * CELL_HEIGHT;

/// The largest sheet the server keeps.
pub(crate) const MAX_SHEET_BYTES: usize = 16 * 1024 * 1024;

/// The longest name a pet may have.
const MAX_NAME_CHARS: usize = 80;

/// The description of a pet, when it has one.
const MAX_DESCRIPTION_CHARS: usize = 400;

/// The atlas of a pet: how its sheet is laid out.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Atlas {
    pub columns: u32,
    pub rows: u32,
    pub cell_width: u32,
    pub cell_height: u32,
    pub width: u32,
    pub height: u32,
}

impl Atlas {
    fn new() -> Self {
        Self {
            columns: COLUMNS,
            rows: ROWS,
            cell_width: CELL_WIDTH,
            cell_height: CELL_HEIGHT,
            width: WIDTH,
            height: HEIGHT,
        }
    }
}

/// A pet the owner brought.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PetRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub sprite_version_number: u32,
    pub atlas: Atlas,
    /// The fingerprint of the sheet, so a browser knows when it changed.
    #[serde(default)]
    pub sha256: String,
}

/// The name and the description of a pet, as the owner typed them.
#[derive(Deserialize)]
pub(crate) struct UploadPetQuery {
    name: Option<String>,
    description: Option<String>,
}

/// The folder the pets live in.
fn pets_dir(state: &AppState) -> PathBuf {
    state
        .store
        .path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("pets")
}

/// The size of a PNG, read from its header.
///
/// Only the header is read: the server has to know how big the sheet is, not
/// what is in it, and decoding two million pixels to answer that would be
/// work for nothing.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[0..8] != SIGNATURE {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

/// The fingerprint of a sheet.
fn fingerprint(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A name that is safe to use as a folder and as an id.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for character in name.chars() {
        if character.is_alphanumeric() {
            out.extend(character.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        return "pet".to_owned();
    }
    trimmed.chars().take(48).collect()
}

/// True when an id is one the server made.
///
/// The id is a folder name, so it is checked before it is used: anything that
/// is not letters, digits and dashes cannot name a folder of a pet.
fn is_pet_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 48
        && id
            .chars()
            .all(|character| character.is_alphanumeric() || character == '-')
}

/**
 * The prefix that keeps a pet the owner brought apart from a pet that ships.
 *
 * Both live in the same list, and the owner may well bring a pet with the
 * same name as one that ships. The ids are apart so the owner can pick
 * either of them.
 */
const UPLOADED_PREFIX: &str = "uploaded-";

/// The bytes a same-id pet already holds, which a replacement frees.
async fn existing_pet_bytes(folder: &Path) -> u64 {
    let mut total = 0_u64;
    for name in ["spritesheet.png", "pet.json"] {
        if let Ok(metadata) = tokio::fs::metadata(folder.join(name)).await
            && metadata.is_file()
        {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

fn storage_error() -> Response {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "pet_storage_error",
        "The pets could not be saved.",
    )
}

fn not_found() -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        "pet_not_found",
        "That pet was not found.",
    )
}

/// The pets the owner brought.
pub(crate) async fn list_pets(state: AppState) -> Response {
    match read_pets(&pets_dir(&state)).await {
        Ok(pets) => Json(pets).into_response(),
        Err(_) => storage_error(),
    }
}

/// The pets that are on the machine.
async fn read_pets(root: &Path) -> std::io::Result<Vec<PetRecord>> {
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(entries) => entries,
        // A folder that is not there yet simply holds no pets.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut pets = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest = path.join("pet.json");
        let Ok(text) = tokio::fs::read_to_string(&manifest).await else {
            continue;
        };
        let Ok(pet) = serde_json::from_str::<PetRecord>(&text) else {
            continue;
        };
        if !is_pet_id(&pet.id) {
            continue;
        }
        pets.push(pet);
    }
    pets.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    Ok(pets)
}

/// Bring a pet sheet to the machine.
///
/// The sheet is the body of the request and the name rides in the query, so
/// one request installs one pet and the server never has to read a multipart
/// body it does not need.
pub(crate) async fn upload_pet(
    state: AppState,
    Query(query): Query<UploadPetQuery>,
    body: bytes::Bytes,
) -> Response {
    if body.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "pet_empty",
            "The pet sheet is empty.",
        );
    }
    if body.len() > MAX_SHEET_BYTES {
        return api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "pet_too_large",
            "That sheet is too large to keep.",
        );
    }
    let Some((width, height)) = png_size(&body) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "pet_not_a_png",
            "A pet is a PNG sprite sheet.",
        );
    };
    if width != WIDTH || height != HEIGHT {
        return api_error(
            StatusCode::BAD_REQUEST,
            "pet_wrong_size",
            &format!("A pet sheet is {WIDTH} by {HEIGHT} pixels."),
        );
    }

    let name = query
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .collect::<String>();
    let name = if name.is_empty() {
        "Pet".to_owned()
    } else {
        name
    };
    let description = query
        .description
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_DESCRIPTION_CHARS)
        .collect::<String>();

    let id = format!("{UPLOADED_PREFIX}{}", slug(&name));
    let record = PetRecord {
        id: id.clone(),
        name,
        description,
        sprite_version_number: SPRITE_VERSION,
        atlas: Atlas::new(),
        sha256: fingerprint(&body),
    };

    let folder = pets_dir(&state).join(&id);
    let manifest = serde_json::to_string_pretty(&record).unwrap_or_default();
    // The reservation is held across folder creation and both writes, so
    // concurrent account writes serialize on the storage quota lock.
    let existing_bytes = existing_pet_bytes(&folder).await;
    let _storage_guard = match crate::quotas::reserve_storage_replacing(
        &state,
        body.len() as u64 + manifest.len() as u64,
        existing_bytes,
    )
    .await
    {
        Ok(guard) => guard,
        Err(refusal) => return refusal.response(),
    };
    if tokio::fs::create_dir_all(&folder).await.is_err() {
        return storage_error();
    }
    if tokio::fs::write(folder.join("spritesheet.png"), &body)
        .await
        .is_err()
    {
        return storage_error();
    }
    if tokio::fs::write(folder.join("pet.json"), manifest)
        .await
        .is_err()
    {
        return storage_error();
    }
    (StatusCode::CREATED, Json(record)).into_response()
}

/// The sheet of a pet, as the browser draws it.
pub(crate) async fn read_pet_sheet(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    if !is_pet_id(&id) {
        return not_found();
    }
    let path = pets_dir(&state).join(&id).join("spritesheet.png");
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return not_found();
    };
    (
        [
            (axum::http::header::CONTENT_TYPE, "image/png"),
            (axum::http::header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        bytes,
    )
        .into_response()
}

/// Take a pet away again.
pub(crate) async fn delete_pet(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    if !is_pet_id(&id) {
        return not_found();
    }
    let folder = pets_dir(&state).join(&id);
    if tokio::fs::remove_dir_all(&folder).await.is_err() {
        return not_found();
    }
    StatusCode::NO_CONTENT.into_response()
}
