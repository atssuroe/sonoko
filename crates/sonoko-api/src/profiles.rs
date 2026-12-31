//! Quality definitions, quality profiles, custom formats, release profiles and delay profiles, in Sonarr's API shapes
//! (`/qualitydefinition`, `/qualityprofile`, `/customformat`, `/releaseprofile`, `/delayprofile`), so its settings
//! pages work unchanged and its exports import.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::{
    CustomFormat, DEFAULT_DELAY_ORDER, DelayProfile, FieldDef, FieldKind, LADDER, QualityProfile, ReleaseProfile, SIZE_LIMITS, SPEC_KINDS,
    SpecKind, select_options, spec_kind,
};
use sonoko_store::{JsonTable, QualityDefinitionRow, Store};

use crate::{ApiError, AppState};

fn translate(key: &str) -> String {
    crate::app::strings()[key].as_str().map_or_else(|| key.to_string(), str::to_string)
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, ApiError> {
    serde_json::from_str(text).map_err(|error| ApiError::internal(format!("a stored profile does not read: {error}")))
}

fn body_of<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, ApiError> {
    serde_json::from_value(body).map_err(|error| ApiError::validation(vec![error.to_string()]))
}

fn created(value: Value) -> Response {
    (StatusCode::CREATED, Json(value)).into_response()
}

fn accepted(value: Value) -> Response {
    (StatusCode::ACCEPTED, Json(value)).into_response()
}

// ── Defaults ────────────────────────────────────────────────────────────────

/// A new database's profiles and custom formats: the bible's default custom formats, an "Any" profile (ID 1, which
/// every franchise starts with) and an "HD-1080p" one, and Sonarr's default delay profile.
pub async fn seed_defaults(store: &Store) -> Result<(), sonoko_store::StoreError> {
    // The first releases' "Raw/Hardsub" pattern also caught the group `Erai-raws`; a stored copy still holding it
    // exactly (never edited) gets the corrected one.
    for (id, body) in store.json_rows(JsonTable::CustomFormat).await? {
        let old = serde_json::to_string(sonoko_decision::RAW_HARDSUB_BEFORE).expect("a string serializes");
        if body.contains(&old) {
            let new = serde_json::to_string(sonoko_decision::RAW_HARDSUB).expect("a string serializes");
            store.update_json_row(JsonTable::CustomFormat, id, None, &body.replace(&old, &new)).await?;
        }
    }
    if store.json_rows(JsonTable::QualityProfile).await?.is_empty() {
        let mut scores = Vec::new();
        if store.json_rows(JsonTable::CustomFormat).await?.is_empty() {
            for (format, score) in default_formats() {
                let id = store
                    .insert_json_row(JsonTable::CustomFormat, None, Some(&format.name), |id| {
                        serde_json::to_string(&CustomFormat { id, ..format.clone() }).expect("a custom format serializes")
                    })
                    .await?;
                scores.push((id, score));
            }
        }
        let formats = format_names(store).await?;
        use sonoko_decision::*;
        let any = [
            SDTV,
            WEBRIP_480P,
            WEBDL_480P,
            DVD,
            HDTV_720P,
            WEBRIP_720P,
            WEBDL_720P,
            BLURAY_720P,
            HDTV_1080P,
            WEBRIP_1080P,
            WEBDL_1080P,
            BLURAY_1080P,
        ];
        let hd = [WEBRIP_1080P, WEBDL_1080P, BLURAY_1080P, BLURAY_1080P_REMUX];
        for (id, name, cutoff, allowed, upgrade) in
            [(1, "Any", SDTV.id, any.as_slice(), false), (2, "HD-1080p", BLURAY_1080P.id, hd.as_slice(), true)]
        {
            let ids: Vec<i64> = allowed.iter().map(|quality| quality.id).collect();
            let mut profile = QualityProfile::new_default(name, cutoff, &ids);
            profile.upgrade_allowed = upgrade;
            profile.format_items =
                scores.iter().map(|(format, score)| FormatItem { format: *format, name: String::new(), score: *score }).collect();
            profile.normalize(&formats);
            store
                .insert_json_row(JsonTable::QualityProfile, Some(id), Some(name), |id| {
                    serde_json::to_string(&QualityProfile { id, ..profile.clone() }).expect("a profile serializes")
                })
                .await?;
        }
    }
    if store.json_rows(JsonTable::DelayProfile).await?.is_empty() {
        let profile = DelayProfile::default_profile();
        store
            .insert_json_row(JsonTable::DelayProfile, Some(1), None, |_| serde_json::to_string(&profile).expect("a profile serializes"))
            .await?;
    }
    Ok(())
}

// ── Quality definitions ─────────────────────────────────────────────────────

async fn definitions(state: &AppState) -> Result<Vec<Value>, ApiError> {
    let stored = state.store.quality_definitions().await?;
    Ok(LADDER
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let changed = stored.iter().find(|row| row.quality_id == step.quality.id);
            json!({
                "id": index + 1,
                "quality": step.quality,
                "title": changed.map_or(step.quality.name, |row| row.title.as_str()),
                "weight": step.weight,
                "minSize": changed.map_or(Some(step.min_size), |row| row.min_size),
                "maxSize": changed.map_or(step.max_size, |row| row.max_size),
                "preferredSize": changed.map_or(Some(step.preferred_size), |row| row.preferred_size),
            })
        })
        .collect())
}

pub async fn list_definitions(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(definitions(&state).await?))
}

pub async fn get_definition(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    definitions(&state).await?.into_iter().find(|definition| definition["id"] == id).map(Json).ok_or_else(ApiError::not_found)
}

pub async fn definition_limits() -> Json<Value> {
    Json(json!({ "min": SIZE_LIMITS.0, "max": SIZE_LIMITS.1 }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionBody {
    pub(crate) id: i64,
    pub(crate) title: Option<String>,
    pub(crate) min_size: Option<f64>,
    pub(crate) max_size: Option<f64>,
    pub(crate) preferred_size: Option<f64>,
}

pub(crate) async fn save_definition(state: &AppState, body: &DefinitionBody) -> Result<(), ApiError> {
    let index = usize::try_from(body.id - 1).ok().filter(|index| *index < LADDER.len()).ok_or_else(ApiError::not_found)?;
    let step = &LADDER[index];
    let (min, max) = SIZE_LIMITS;
    let in_range = |size: Option<f64>| size.is_none_or(|size| (min..=max).contains(&size));
    if !in_range(body.min_size) || !in_range(body.max_size) || !in_range(body.preferred_size) {
        return Err(ApiError::validation(vec![format!("Sizes must be between {min} and {max} MB per minute")]));
    }
    let low = body.min_size.unwrap_or(min);
    let high = body.max_size.unwrap_or(max);
    if low > high || body.preferred_size.is_some_and(|preferred| preferred < low || preferred > high) {
        return Err(ApiError::validation(vec!["The minimum must not exceed the preferred size, nor that the maximum".into()]));
    }
    let title = body.title.as_deref().map(str::trim).filter(|title| !title.is_empty()).unwrap_or(step.quality.name);
    state
        .store
        .set_quality_definition(&QualityDefinitionRow {
            quality_id: step.quality.id,
            title: title.to_string(),
            min_size: body.min_size,
            max_size: body.max_size,
            preferred_size: body.preferred_size,
        })
        .await?;
    Ok(())
}

pub async fn edit_definition(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(mut body): Json<DefinitionBody>,
) -> Result<Response, ApiError> {
    body.id = id;
    save_definition(&state, &body).await?;
    Ok(accepted(get_definition(State(state), Path(id)).await?.0))
}

/// `PUT /qualitydefinition/update`: the Quality page saves every row at once.
pub async fn edit_definitions(State(state): State<AppState>, Json(bodies): Json<Vec<DefinitionBody>>) -> Result<Response, ApiError> {
    for body in &bodies {
        save_definition(&state, body).await?;
    }
    Ok(accepted(json!(definitions(&state).await?)))
}

// ── Quality profiles ────────────────────────────────────────────────────────

pub(crate) async fn format_names(store: &Store) -> Result<Vec<(i64, String)>, sonoko_store::StoreError> {
    let mut names = Vec::new();
    for (id, body) in store.json_rows(JsonTable::CustomFormat).await? {
        let name =
            serde_json::from_str::<Value>(&body).ok().and_then(|value| value["name"].as_str().map(str::to_string)).unwrap_or_default();
        names.push((id, name));
    }
    Ok(names)
}

pub(crate) fn read_profile(id: i64, body: &str, formats: &[(i64, String)]) -> Result<QualityProfile, ApiError> {
    let mut profile: QualityProfile = parse(body)?;
    profile.id = id;
    profile.normalize(formats);
    Ok(profile)
}

pub async fn list_profiles(State(state): State<AppState>) -> Result<Json<Vec<QualityProfile>>, ApiError> {
    let formats = format_names(&state.store).await?;
    let mut profiles = Vec::new();
    for (id, body) in state.store.json_rows(JsonTable::QualityProfile).await? {
        profiles.push(read_profile(id, &body, &formats)?);
    }
    Ok(Json(profiles))
}

pub async fn get_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<QualityProfile>, ApiError> {
    let body = state.store.json_row(JsonTable::QualityProfile, id).await?.ok_or_else(ApiError::not_found)?;
    let formats = format_names(&state.store).await?;
    Ok(Json(read_profile(id, &body, &formats)?))
}

/// `GET /qualityprofile/schema`: a new profile, every quality listed and none allowed.
pub async fn profile_schema(State(state): State<AppState>) -> Result<Json<QualityProfile>, ApiError> {
    let mut profile = QualityProfile::new_default("", sonoko_decision::UNKNOWN.id, &[]);
    profile.normalize(&format_names(&state.store).await?);
    Ok(Json(profile))
}

async fn checked_profile(state: &AppState, id: Option<i64>, body: Value) -> Result<QualityProfile, ApiError> {
    let mut profile: QualityProfile = body_of(body)?;
    profile.name = profile.name.trim().to_string();
    profile.normalize(&format_names(&state.store).await?);
    profile.validate().map_err(ApiError::validation)?;
    if let Some(other) = state.store.json_row_named(JsonTable::QualityProfile, &profile.name).await?
        && Some(other) != id
    {
        return Err(ApiError::validation(vec![format!("A profile called {} exists", profile.name)]));
    }
    Ok(profile)
}

pub async fn add_profile(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let profile = checked_profile(&state, None, body).await?;
    let id = state
        .store
        .insert_json_row(JsonTable::QualityProfile, None, Some(&profile.name), |id| {
            serde_json::to_string(&QualityProfile { id, ..profile.clone() }).expect("a profile serializes")
        })
        .await?;
    Ok(created(json!(get_profile(State(state), Path(id)).await?.0)))
}

pub async fn edit_profile(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let mut profile = checked_profile(&state, Some(id), body).await?;
    profile.id = id;
    let text = serde_json::to_string(&profile).expect("a profile serializes");
    if !state.store.update_json_row(JsonTable::QualityProfile, id, Some(&profile.name), &text).await? {
        return Err(ApiError::not_found());
    }
    Ok(accepted(json!(profile)))
}

pub async fn delete_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let used = state.store.franchises_with_profile(id).await?;
    if used > 0 {
        return Err(ApiError::bad_request(format!("The profile is used by {used} franchises")));
    }
    if state.store.json_rows(JsonTable::QualityProfile).await?.len() <= 1 {
        return Err(ApiError::bad_request("The last profile cannot be deleted"));
    }
    if state.store.delete_json_row(JsonTable::QualityProfile, id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

// ── Custom formats ──────────────────────────────────────────────────────────

fn field_json(order: usize, def: &FieldDef, value: Option<&Value>) -> Value {
    let (kind, unit, options, is_float) = match def.kind {
        FieldKind::Textbox => ("textbox", None, None, false),
        FieldKind::Checkbox => ("checkbox", None, None, false),
        FieldKind::Number(unit) => ("number", Some(unit), None, true),
        FieldKind::TextTag => ("textTag", None, None, false),
        FieldKind::Select(source) => {
            let options: Vec<Value> = select_options(source)
                .into_iter()
                .enumerate()
                .map(|(order, (value, name))| json!({ "value": value, "name": name, "order": order }))
                .collect();
            ("select", None, Some(options), false)
        }
    };
    let mut field = json!({
        "order": order,
        "name": def.name,
        "label": translate(def.label),
        "value": value.cloned().unwrap_or_else(|| def.default_value()),
        "type": kind,
        "advanced": false,
        "privacy": "normal",
        "isFloat": is_float,
    });
    if let Some(help) = def.help {
        field["helpText"] = json!(translate(help));
    }
    if let Some(unit) = unit {
        field["unit"] = json!(unit);
    }
    if let Some(options) = options {
        field["selectOptions"] = json!(options);
    }
    field
}

/// A condition as Sonarr's UI shows it: its kind's description and the fields with their values.
fn spec_json(
    kind: &SpecKind,
    name: Option<&str>,
    negate: bool,
    required: bool,
    values: Option<&std::collections::BTreeMap<String, Value>>,
) -> Value {
    let fields: Vec<Value> =
        kind.fields.iter().enumerate().map(|(order, def)| field_json(order, def, values.and_then(|values| values.get(def.name)))).collect();
    json!({
        "name": name,
        "implementation": kind.implementation,
        "implementationName": kind.implementation_name,
        "infoLink": kind.info_link,
        "negate": negate,
        "required": required,
        "fields": fields,
    })
}

fn format_json(format: &CustomFormat) -> Value {
    let specifications: Vec<Value> = format
        .specifications
        .iter()
        .filter_map(|spec| {
            spec_kind(&spec.implementation).map(|kind| spec_json(kind, Some(&spec.name), spec.negate, spec.required, Some(&spec.fields)))
        })
        .collect();
    json!({
        "id": format.id,
        "name": format.name,
        "includeCustomFormatWhenRenaming": format.include_custom_format_when_renaming,
        "specifications": specifications,
    })
}

pub(crate) async fn formats(state: &AppState) -> Result<Vec<CustomFormat>, ApiError> {
    let mut all = Vec::new();
    for (id, body) in state.store.json_rows(JsonTable::CustomFormat).await? {
        let mut format: CustomFormat = parse(&body)?;
        format.id = id;
        all.push(format);
    }
    Ok(all)
}

pub async fn list_formats(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(formats(&state).await?.iter().map(format_json).collect()))
}

pub async fn get_format(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    formats(&state).await?.iter().find(|format| format.id == id).map(|format| Json(format_json(format))).ok_or_else(ApiError::not_found)
}

/// `GET /customformat/schema`: every kind of condition, each with presets (Sonarr's, and the conditions of the
/// custom formats that exist).
pub async fn format_schema(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let existing = formats(&state).await?;
    let sonarr_presets = [
        ("x264", r"(x|h)\.?264"),
        ("x265", r"(((x|h)\.?265)|(HEVC))"),
        ("Simple Hardcoded Subs", r"subs?"),
        ("Hardcoded Subs", r"\b(?<hcsub>(\w+SUBS?)\b)|(?<hc>(HC|SUBBED))\b"),
        ("Surround Sound", r"DTS.?(HD|ES|X(?!\D))|TRUEHD|ATMOS|DD(\+|P).?([5-9])|EAC3.?([5-9])"),
    ];
    let mut kinds: Vec<&SpecKind> = SPEC_KINDS.iter().collect();
    kinds.sort_by_key(|kind| kind.order);
    let schema = kinds
        .into_iter()
        .map(|kind| {
            let mut presets: Vec<Value> = Vec::new();
            if kind.implementation == "ReleaseTitleSpecification" {
                for (name, regex) in sonarr_presets {
                    let values = std::collections::BTreeMap::from([("value".to_string(), json!(regex))]);
                    presets.push(spec_json(kind, Some(name), false, false, Some(&values)));
                }
            }
            for format in &existing {
                for spec in format.specifications.iter().filter(|spec| spec.implementation == kind.implementation) {
                    let name = format!("{}: {}", format.name, spec.name);
                    presets.push(spec_json(kind, Some(&name), spec.negate, spec.required, Some(&spec.fields)));
                }
            }
            let mut item = spec_json(kind, None, false, false, None);
            item["presets"] = json!(presets);
            item
        })
        .collect();
    Ok(Json(schema))
}

async fn checked_format(state: &AppState, id: Option<i64>, body: &Value) -> Result<CustomFormat, ApiError> {
    let mut format = CustomFormat::from_sonarr(body).map_err(|problem| ApiError::validation(vec![problem]))?;
    format.validate().map_err(ApiError::validation)?;
    if let Some(other) = state.store.json_row_named(JsonTable::CustomFormat, &format.name).await?
        && Some(other) != id
    {
        return Err(ApiError::validation(vec![format!("A custom format called {} exists: the name must be unique", format.name)]));
    }
    Ok(format)
}

pub async fn add_format(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let format = checked_format(&state, None, &body).await?;
    let id = state
        .store
        .insert_json_row(JsonTable::CustomFormat, None, Some(&format.name), |id| {
            serde_json::to_string(&CustomFormat { id, ..format.clone() }).expect("a custom format serializes")
        })
        .await?;
    Ok(created(format_json(&CustomFormat { id, ..format })))
}

pub async fn edit_format(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let mut format = checked_format(&state, Some(id), &body).await?;
    format.id = id;
    let text = serde_json::to_string(&format).expect("a custom format serializes");
    if !state.store.update_json_row(JsonTable::CustomFormat, id, Some(&format.name), &text).await? {
        return Err(ApiError::not_found());
    }
    Ok(accepted(format_json(&format)))
}

/// Deleting a custom format drops it from every profile (profiles list only formats that exist).
pub async fn delete_format(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_json_row(JsonTable::CustomFormat, id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatBulk {
    ids: Vec<i64>,
    include_custom_format_when_renaming: Option<bool>,
}

pub async fn edit_formats(State(state): State<AppState>, Json(body): Json<FormatBulk>) -> Result<Response, ApiError> {
    if body.ids.is_empty() {
        return Err(ApiError::bad_request("ids must be provided"));
    }
    let mut changed = Vec::new();
    for mut format in formats(&state).await?.into_iter().filter(|format| body.ids.contains(&format.id)) {
        if let Some(include) = body.include_custom_format_when_renaming {
            format.include_custom_format_when_renaming = include;
        }
        let text = serde_json::to_string(&format).expect("a custom format serializes");
        state.store.update_json_row(JsonTable::CustomFormat, format.id, Some(&format.name), &text).await?;
        changed.push(format_json(&format));
    }
    Ok(accepted(json!(changed)))
}

pub async fn delete_formats(State(state): State<AppState>, Json(body): Json<FormatBulk>) -> Result<Json<Value>, ApiError> {
    for id in body.ids {
        state.store.delete_json_row(JsonTable::CustomFormat, id).await?;
    }
    Ok(Json(json!({})))
}

// ── Release profiles ────────────────────────────────────────────────────────

pub(crate) async fn release_profiles(state: &AppState) -> Result<Vec<ReleaseProfile>, ApiError> {
    let mut all = Vec::new();
    for (id, body) in state.store.json_rows(JsonTable::ReleaseProfile).await? {
        let mut profile: ReleaseProfile = parse(&body)?;
        profile.id = id;
        all.push(profile);
    }
    Ok(all)
}

pub async fn list_release_profiles(State(state): State<AppState>) -> Result<Json<Vec<ReleaseProfile>>, ApiError> {
    Ok(Json(release_profiles(&state).await?))
}

pub async fn get_release_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<ReleaseProfile>, ApiError> {
    release_profiles(&state).await?.into_iter().find(|profile| profile.id == id).map(Json).ok_or_else(ApiError::not_found)
}

pub async fn add_release_profile(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let profile: ReleaseProfile = body_of(body)?;
    profile.validate().map_err(ApiError::validation)?;
    let id = state
        .store
        .insert_json_row(JsonTable::ReleaseProfile, None, None, |id| {
            serde_json::to_string(&ReleaseProfile { id, ..profile.clone() }).expect("a profile serializes")
        })
        .await?;
    Ok(created(json!(ReleaseProfile { id, ..profile })))
}

pub async fn edit_release_profile(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let mut profile: ReleaseProfile = body_of(body)?;
    profile.validate().map_err(ApiError::validation)?;
    profile.id = id;
    if !state.store.update_json_row(JsonTable::ReleaseProfile, id, None, &serde_json::to_string(&profile).expect("serializes")).await? {
        return Err(ApiError::not_found());
    }
    Ok(accepted(json!(profile)))
}

pub async fn delete_release_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    if state.store.delete_json_row(JsonTable::ReleaseProfile, id).await? { Ok(Json(json!({}))) } else { Err(ApiError::not_found()) }
}

// ── Delay profiles ──────────────────────────────────────────────────────────

pub(crate) async fn delay_profiles(state: &AppState) -> Result<Vec<DelayProfile>, ApiError> {
    let mut all = Vec::new();
    for (id, body) in state.store.json_rows(JsonTable::DelayProfile).await? {
        let mut profile: DelayProfile = parse(&body)?;
        profile.id = id;
        all.push(profile);
    }
    all.sort_by_key(|profile| (profile.order, profile.id));
    Ok(all)
}

/// The longest wait, in minutes, any delay profile puts on a protocol it uses.
pub(crate) async fn longest_delay(state: &AppState) -> Result<i64, ApiError> {
    let delays = delay_profiles(state).await?.into_iter().map(|profile| {
        let usenet = if profile.enable_usenet { profile.usenet_delay } else { 0 };
        let torrent = if profile.enable_torrent { profile.torrent_delay } else { 0 };
        usenet.max(torrent)
    });
    Ok(delays.max().unwrap_or(0))
}

async fn save_delay_profiles(state: &AppState, profiles: &[DelayProfile]) -> Result<(), ApiError> {
    for profile in profiles {
        state
            .store
            .update_json_row(JsonTable::DelayProfile, profile.id, None, &serde_json::to_string(profile).expect("serializes"))
            .await?;
    }
    Ok(())
}

pub async fn list_delay_profiles(State(state): State<AppState>) -> Result<Json<Vec<DelayProfile>>, ApiError> {
    Ok(Json(delay_profiles(&state).await?))
}

pub async fn get_delay_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<DelayProfile>, ApiError> {
    delay_profiles(&state).await?.into_iter().find(|profile| profile.id == id).map(Json).ok_or_else(ApiError::not_found)
}

/// A new delay profile goes just before the default one.
pub async fn add_delay_profile(State(state): State<AppState>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let mut profile: DelayProfile = body_of(body)?;
    profile.validate(false).map_err(ApiError::validation)?;
    let others = delay_profiles(&state).await?;
    profile.order = others.iter().filter(|other| other.order != DEFAULT_DELAY_ORDER).map(|other| other.order).max().unwrap_or(0) + 1;
    let id = state
        .store
        .insert_json_row(JsonTable::DelayProfile, None, None, |id| {
            serde_json::to_string(&DelayProfile { id, ..profile.clone() }).expect("serializes")
        })
        .await?;
    Ok(created(json!(DelayProfile { id, ..profile })))
}

pub async fn edit_delay_profile(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Response, ApiError> {
    let current = get_delay_profile(State(state.clone()), Path(id)).await?.0;
    let mut profile: DelayProfile = body_of(body)?;
    let is_default = current.order == DEFAULT_DELAY_ORDER;
    profile.validate(is_default).map_err(ApiError::validation)?;
    profile.id = id;
    profile.order = current.order;
    save_delay_profiles(&state, std::slice::from_ref(&profile)).await?;
    Ok(accepted(json!(profile)))
}

pub async fn delete_delay_profile(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let current = get_delay_profile(State(state.clone()), Path(id)).await?.0;
    if current.order == DEFAULT_DELAY_ORDER {
        return Err(ApiError::bad_request("The default delay profile cannot be deleted"));
    }
    state.store.delete_json_row(JsonTable::DelayProfile, id).await?;
    Ok(Json(json!({})))
}

#[derive(Debug, Deserialize)]
pub struct ReorderQuery {
    after: Option<i64>,
}

/// `PUT /delayprofile/reorder/{id}?after=`: moves a profile after another (or first). The default stays last.
pub async fn reorder_delay_profiles(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<ReorderQuery>,
) -> Result<Json<Vec<DelayProfile>>, ApiError> {
    let all = delay_profiles(&state).await?;
    let (mut ordered, default): (Vec<DelayProfile>, Vec<DelayProfile>) =
        all.into_iter().partition(|profile| profile.order != DEFAULT_DELAY_ORDER);
    let index =
        ordered.iter().position(|profile| profile.id == id).ok_or_else(|| ApiError::bad_request("The default profile cannot be moved"))?;
    let moving = ordered.remove(index);
    let at = match query.after {
        Some(after) => ordered.iter().position(|profile| profile.id == after).map_or(ordered.len(), |position| position + 1),
        None => 0,
    };
    ordered.insert(at, moving);
    for (position, profile) in ordered.iter_mut().enumerate() {
        profile.order = position as i64 + 1;
    }
    save_delay_profiles(&state, &ordered).await?;
    ordered.extend(default);
    Ok(Json(ordered))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonoko_decision::{ladder_step, quality};

    #[test]
    fn every_quality_step_and_kind_is_known() {
        assert!(ladder_step(7).is_some() && quality(0).is_some());
        assert!(SPEC_KINDS.iter().all(|kind| spec_kind(kind.implementation).is_some()));
    }
}
