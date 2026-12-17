//! Custom formats in Sonarr's JSON shape (bible, "Custom formats"): a name and conditions ("specifications"), each a
//! kind of check with its own fields. Sonarr's eight kinds are here, plus Sonoko's two AniDB-aware ones.
//!
//! Imports take Sonarr's API shape (`fields` as a list of `{name, value}`) and its export shape (`fields` as an
//! object), so a TRaSH Guides JSON file pastes in as it is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How a field is edited in Sonarr's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Textbox,
    Checkbox,
    /// A number, with its unit.
    Number(&'static str),
    Select(SelectSource),
    /// Free text tags.
    TextTag,
}

/// Where a select field's options come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectSource {
    Source,
    Resolution,
    Language,
    IndexerFlag,
    ReleaseType,
}

/// A select option: value and name.
pub fn select_options(source: SelectSource) -> Vec<(i64, &'static str)> {
    match source {
        SelectSource::Source => crate::Source::ALL.iter().enumerate().map(|(index, source)| (index as i64, source.name())).collect(),
        SelectSource::Resolution => {
            vec![
                (0, "Unknown"),
                (360, "R360p"),
                (480, "R480p"),
                (540, "R540p"),
                (576, "R576p"),
                (720, "R720p"),
                (1080, "R1080p"),
                (2160, "R2160p"),
            ]
        }
        // Release languages arrive with the parser (M3); these are the ones the UI offers until then.
        SelectSource::Language => vec![(-2, "Original"), (0, "Unknown"), (1, "English"), (8, "Japanese")],
        SelectSource::IndexerFlag => vec![
            (1, "G_Freeleech"),
            (2, "G_Halfleech"),
            (4, "G_DoubleUpload"),
            (8, "PTP_Golden"),
            (16, "PTP_Approved"),
            (32, "G_Internal"),
            (128, "G_Scene"),
            (256, "G_Freeleech75"),
            (512, "G_Freeleech25"),
            (2048, "Nuked"),
        ],
        SelectSource::ReleaseType => vec![(0, "Unknown"), (1, "SingleEpisode"), (2, "MultiEpisode"), (3, "SeasonPack")],
    }
}

/// One field of a condition. Labels and help are keys into the UI's strings.
#[derive(Debug, Clone, Copy)]
pub struct FieldDef {
    pub name: &'static str,
    pub label: &'static str,
    pub help: Option<&'static str>,
    pub kind: FieldKind,
}

impl FieldDef {
    /// The value a new condition starts with.
    pub fn default_value(&self) -> Value {
        match self.kind {
            FieldKind::Textbox => json!(""),
            FieldKind::Checkbox => json!(false),
            FieldKind::Number(_) => json!(0),
            FieldKind::Select(source) => json!(select_options(source)[0].0),
            FieldKind::TextTag => json!([]),
        }
    }
}

/// A kind of condition.
#[derive(Debug, Clone, Copy)]
pub struct SpecKind {
    /// Sonarr's class name, as exports name it.
    pub implementation: &'static str,
    pub implementation_name: &'static str,
    pub order: i64,
    pub info_link: &'static str,
    pub fields: &'static [FieldDef],
}

const REGEX: FieldDef = FieldDef {
    name: "value",
    label: "CustomFormatsSpecificationRegularExpression",
    help: Some("CustomFormatsSpecificationRegularExpressionHelpText"),
    kind: FieldKind::Textbox,
};
const SONARR_LINK: &str = "https://wiki.servarr.com/sonarr/settings#custom-formats-2";
const SONOKO_LINK: &str = "https://github.com/atssuroe/sonoko/blob/main/docs/design-bible.md#custom-formats";

/// Every kind of condition, in the order the UI lists them.
pub const SPEC_KINDS: [SpecKind; 10] = [
    SpecKind {
        implementation: "ReleaseTitleSpecification",
        implementation_name: "Release Title",
        order: 1,
        info_link: SONARR_LINK,
        fields: &[REGEX],
    },
    SpecKind {
        implementation: "LanguageSpecification",
        implementation_name: "Language",
        order: 3,
        info_link: SONARR_LINK,
        fields: &[
            FieldDef {
                name: "value",
                label: "CustomFormatsSpecificationLanguage",
                help: None,
                kind: FieldKind::Select(SelectSource::Language),
            },
            FieldDef {
                name: "exceptLanguage",
                label: "CustomFormatsSpecificationExceptLanguage",
                help: Some("CustomFormatsSpecificationExceptLanguageHelpText"),
                kind: FieldKind::Checkbox,
            },
        ],
    },
    SpecKind {
        implementation: "IndexerFlagSpecification",
        implementation_name: "Indexer Flag",
        order: 4,
        info_link: SONARR_LINK,
        fields: &[FieldDef {
            name: "value",
            label: "CustomFormatsSpecificationFlag",
            help: None,
            kind: FieldKind::Select(SelectSource::IndexerFlag),
        }],
    },
    SpecKind {
        implementation: "SourceSpecification",
        implementation_name: "Source",
        order: 5,
        info_link: SONARR_LINK,
        fields: &[FieldDef {
            name: "value",
            label: "CustomFormatsSpecificationSource",
            help: None,
            kind: FieldKind::Select(SelectSource::Source),
        }],
    },
    SpecKind {
        implementation: "ResolutionSpecification",
        implementation_name: "Resolution",
        order: 6,
        info_link: SONARR_LINK,
        fields: &[FieldDef {
            name: "value",
            label: "CustomFormatsSpecificationResolution",
            help: None,
            kind: FieldKind::Select(SelectSource::Resolution),
        }],
    },
    SpecKind {
        implementation: "SizeSpecification",
        implementation_name: "Size",
        order: 8,
        info_link: SONARR_LINK,
        fields: &[
            FieldDef {
                name: "min",
                label: "CustomFormatsSpecificationMinimumSize",
                help: Some("CustomFormatsSpecificationMinimumSizeHelpText"),
                kind: FieldKind::Number("GB"),
            },
            FieldDef {
                name: "max",
                label: "CustomFormatsSpecificationMaximumSize",
                help: Some("CustomFormatsSpecificationMaximumSizeHelpText"),
                kind: FieldKind::Number("GB"),
            },
        ],
    },
    SpecKind {
        implementation: "ReleaseGroupSpecification",
        implementation_name: "Release Group",
        order: 9,
        info_link: SONARR_LINK,
        fields: &[REGEX],
    },
    SpecKind {
        implementation: "ReleaseTypeSpecification",
        implementation_name: "Release Type",
        order: 10,
        info_link: SONARR_LINK,
        fields: &[FieldDef { name: "value", label: "ReleaseType", help: None, kind: FieldKind::Select(SelectSource::ReleaseType) }],
    },
    // Sonoko: the parsed group resolves to one of these AniDB group IDs, so name variants still match.
    SpecKind {
        implementation: "AnidbGroupSpecification",
        implementation_name: "AniDB Group",
        order: 11,
        info_link: SONOKO_LINK,
        fields: &[FieldDef {
            name: "value",
            label: "CustomFormatsSpecificationAnidbGroups",
            help: Some("CustomFormatsSpecificationAnidbGroupsHelpText"),
            kind: FieldKind::TextTag,
        }],
    },
    // Sonoko: the release's group and CRC match a file Shoko has already identified.
    SpecKind {
        implementation: "GroupCrcKnownSpecification",
        implementation_name: "Known to Shoko",
        order: 12,
        info_link: SONOKO_LINK,
        fields: &[],
    },
];

pub fn spec_kind(implementation: &str) -> Option<&'static SpecKind> {
    SPEC_KINDS.iter().find(|kind| kind.implementation == implementation)
}

/// A condition as stored: its kind, and the value of each of the kind's fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Specification {
    pub name: String,
    pub implementation: String,
    #[serde(default)]
    pub negate: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFormat {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub include_custom_format_when_renaming: bool,
    pub specifications: Vec<Specification>,
}

impl CustomFormat {
    /// Reads Sonarr's API or export JSON: `fields` may be a list of `{name, value}` or an object.
    pub fn from_sonarr(value: &Value) -> Result<Self, String> {
        let name = value["name"].as_str().unwrap_or_default().trim().to_string();
        let specifications = value["specifications"].as_array().ok_or("A custom format needs a list of specifications")?;
        let mut parsed = Vec::new();
        for spec in specifications {
            let mut fields = BTreeMap::new();
            match &spec["fields"] {
                Value::Array(list) => {
                    for field in list {
                        if let Some(name) = field["name"].as_str() {
                            fields.insert(name.to_string(), field["value"].clone());
                        }
                    }
                }
                Value::Object(map) => fields.extend(map.iter().map(|(name, value)| (name.clone(), value.clone()))),
                _ => {}
            }
            parsed.push(Specification {
                name: spec["name"].as_str().unwrap_or_default().trim().to_string(),
                implementation: spec["implementation"].as_str().unwrap_or_default().to_string(),
                negate: spec["negate"].as_bool().unwrap_or(false),
                required: spec["required"].as_bool().unwrap_or(false),
                fields,
            });
        }
        Ok(Self {
            id: value["id"].as_i64().unwrap_or(0),
            name,
            include_custom_format_when_renaming: value["includeCustomFormatWhenRenaming"].as_bool().unwrap_or(false),
            specifications: parsed,
        })
    }

    /// Sonarr's rules, plus: known kinds only, fields of the right type, regexes that compile. Drops fields the
    /// kind does not have and fills in missing ones.
    pub fn validate(&mut self) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        if self.name.is_empty() {
            problems.push("A custom format needs a name".to_string());
        }
        if self.specifications.is_empty() {
            problems.push("Must contain at least one Condition".into());
        }
        for spec in &mut self.specifications {
            if spec.name.is_empty() {
                problems.push("Condition name(s) cannot be empty or consist of only spaces".into());
            }
            let Some(kind) = spec_kind(&spec.implementation) else {
                problems.push(format!("{} is not a valid specification implementation", spec.implementation));
                continue;
            };
            let mut fields = BTreeMap::new();
            for def in kind.fields {
                let value = spec.fields.get(def.name).cloned().unwrap_or_else(|| def.default_value());
                if let Err(problem) = check_field(def, &value) {
                    problems.push(format!("{}: {problem}", spec.name));
                }
                fields.insert(def.name.to_string(), value);
            }
            spec.fields = fields;
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }
}

fn check_field(def: &FieldDef, value: &Value) -> Result<(), String> {
    match def.kind {
        FieldKind::Textbox => {
            let text = value.as_str().ok_or("expected text")?;
            if text.trim().is_empty() {
                return Err("the regular expression is empty".into());
            }
            // Sonarr matches these ignoring case, with .NET's syntax; fancy-regex reads look-around like .NET does.
            fancy_regex::Regex::new(&format!("(?i){text}")).map_err(|error| format!("the regular expression does not compile: {error}"))?;
            Ok(())
        }
        FieldKind::Checkbox => value.as_bool().map(|_| ()).ok_or_else(|| "expected true or false".into()),
        FieldKind::Number(_) => match value.as_f64() {
            Some(number) if number >= 0.0 => Ok(()),
            _ => Err("expected a number of 0 or more".into()),
        },
        FieldKind::Select(source) => match value.as_i64() {
            Some(number) if select_options(source).iter().any(|(option, _)| *option == number) => Ok(()),
            _ => Err("not one of the choices".into()),
        },
        FieldKind::TextTag => {
            let items = value.as_array().ok_or("expected a list")?;
            if items
                .iter()
                .all(|item| item.as_i64().is_some_and(|gid| gid > 0) || item.as_str().is_some_and(|gid| gid.trim().parse::<u32>().is_ok()))
            {
                Ok(())
            } else {
                Err("expected AniDB group IDs (numbers)".into())
            }
        }
    }
}

fn title_regex(name: &str, regex: &str, negate: bool) -> Specification {
    Specification {
        name: name.into(),
        implementation: "ReleaseTitleSpecification".into(),
        negate,
        required: false,
        fields: BTreeMap::from([("value".to_string(), json!(regex))]),
    }
}

fn format(name: &str, specifications: Vec<Specification>) -> CustomFormat {
    CustomFormat { id: 0, name: name.into(), include_custom_format_when_renaming: false, specifications }
}

/// The custom formats a new database starts with (bible: "Defaults shipped"), and their score in the default
/// profiles. Negative ones are scored low enough to keep such releases out; the rest start at 0 for the user to
/// weigh.
/// The "Raw/Hardsub" condition.
pub const RAW_HARDSUB: &str = r"(?<![\w-])(raws?|hardsubs?|HC)\b";
/// The pattern the first releases shipped, which also caught the group `Erai-raws`.
pub const RAW_HARDSUB_BEFORE: &str = r"\b(raws?|hardsubs?|HC)\b";

pub fn default_formats() -> Vec<(CustomFormat, i64)> {
    vec![
        (format("Dual Audio", vec![title_regex("Dual Audio", r"\b(dual[ ._-]?audio|multi[ ._-]?audio|jpn?[ ._+&-]eng?)\b", false)]), 0),
        (format("10bit", vec![title_regex("10bit", r"\b(10[ ._-]?bits?|hi10p?)\b", false)]), 0),
        (format("AV1", vec![title_regex("AV1", r"\bAV1\b", false)]), 0),
        (format("HEVC", vec![title_regex("HEVC", r"\b(HEVC|[xh][ ._-]?265)\b", false)]), 0),
        (format("BD Remux", vec![title_regex("Remux", r"\b(BD|Blu-?Ray)?[ ._-]?Remux\b", false)]), 0),
        (
            format(
                "WEB Streaming Source",
                vec![title_regex(
                    "Streaming tags",
                    r"\b(CR|Crunchyroll|FUNi|Funimation|AMZN|NF|Netflix|HIDI(VE)?|ADN|B-Global|Baha|DSNP|ABEMA|U-NEXT)\b",
                    false,
                )],
            ),
            0,
        ),
        (format("Uncensored", vec![title_regex("Uncensored", r"\b(uncensored|uncut)\b", false)]), 0),
        (format("v2+", vec![title_regex("v2 or later", r"(?<=\d|\b)v[2-9]\b", false)]), 0),
        // Not a word joined by a hyphen: `Erai-raws` and `Ohys-Raws` are group names.
        (format("Raw/Hardsub", vec![title_regex("Raw or hardsub", RAW_HARDSUB, false)]), -10000),
        (
            format(
                "Bad Release Groups",
                vec![Specification {
                    name: "Groups to avoid".into(),
                    implementation: "ReleaseGroupSpecification".into(),
                    negate: false,
                    required: false,
                    // A placeholder: edit it to list the groups to keep out.
                    fields: BTreeMap::from([("value".to_string(), json!(r"^(ExampleBadGroup)$"))]),
                }],
            ),
            -10000,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_sonarrs_api_and_export_shapes_alike() {
        let api = json!({
            "name": "x265",
            "specifications": [{ "name": "x265", "implementation": "ReleaseTitleSpecification", "negate": false, "required": true,
                                 "fields": [{ "name": "value", "value": "(((x|h)\\.?265)|(HEVC))" }] }],
        });
        let export = json!({
            "name": "x265",
            "includeCustomFormatWhenRenaming": false,
            "specifications": [{ "name": "x265", "implementation": "ReleaseTitleSpecification", "negate": false, "required": true,
                                 "fields": { "value": "(((x|h)\\.?265)|(HEVC))" } }],
        });
        let mut one = CustomFormat::from_sonarr(&api).unwrap();
        let mut two = CustomFormat::from_sonarr(&export).unwrap();
        one.validate().unwrap();
        two.validate().unwrap();
        assert_eq!(one, two);
        assert!(one.specifications[0].required);
    }

    #[test]
    fn validation_checks_kinds_fields_and_regexes() {
        let mut bad = CustomFormat::from_sonarr(&json!({
            "name": "Bad",
            "specifications": [
                { "name": "broken", "implementation": "ReleaseTitleSpecification", "fields": { "value": "(" } },
                { "name": "nope", "implementation": "MadeUpSpecification" },
                { "name": "res", "implementation": "ResolutionSpecification", "fields": { "value": 1234 } },
                { "name": "", "implementation": "SizeSpecification", "fields": { "min": -1, "extra": 3 } },
                { "name": "gids", "implementation": "AnidbGroupSpecification", "fields": { "value": ["abc"] } },
            ],
        }))
        .unwrap();
        let problems = bad.validate().unwrap_err();
        assert_eq!(problems.len(), 6, "{problems:?}");
        // The size condition lost its unknown field and gained the missing one.
        assert_eq!(bad.specifications[3].fields.keys().collect::<Vec<_>>(), ["max", "min"]);

        let mut sonoko = CustomFormat::from_sonarr(&json!({
            "name": "Preferred AniDB groups",
            "specifications": [
                { "name": "groups", "implementation": "AnidbGroupSpecification", "fields": { "value": [1234, "5678"] } },
                { "name": "known", "implementation": "GroupCrcKnownSpecification" },
            ],
        }))
        .unwrap();
        sonoko.validate().unwrap();
    }

    #[test]
    fn the_shipped_formats_are_valid() {
        let formats = default_formats();
        assert_eq!(formats.len(), 10);
        for (mut format, _) in formats {
            format.validate().unwrap_or_else(|problems| panic!("{}: {problems:?}", format.name));
        }
        // .NET-style look-behind compiles.
        assert!(fancy_regex::Regex::new(r"(?i)(?<=\d|\b)v[2-9]\b").unwrap().is_match("Show - 05v2 [1080p]").unwrap());
    }
}
