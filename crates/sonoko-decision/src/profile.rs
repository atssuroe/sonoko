//! Quality, release and delay profiles in Sonarr's API shapes, with Sonarr's validation rules.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::quality::{LADDER, Quality, quality};

/// A quality as it appears inside a profile: Sonarr sends the whole object, only the ID matters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityRef {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<i64>,
}

impl From<Quality> for QualityRef {
    fn from(quality: Quality) -> Self {
        Self {
            id: quality.id,
            name: Some(quality.name.to_string()),
            source: serde_json::to_value(quality.source).ok(),
            resolution: Some(quality.resolution),
        }
    }
}

/// One quality, or a named group of them (a group has an ID of 1000 or more and no quality).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityItem {
    #[serde(default)]
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<QualityRef>,
    #[serde(default)]
    pub items: Vec<QualityItem>,
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_size: Option<f64>,
}

impl QualityItem {
    fn is_group(&self) -> bool {
        self.quality.is_none()
    }

    /// The quality IDs it holds.
    fn quality_ids(&self) -> Vec<i64> {
        match &self.quality {
            Some(quality) => vec![quality.id],
            None => self.items.iter().filter_map(|item| item.quality.as_ref().map(|quality| quality.id)).collect(),
        }
    }
}

/// A custom format's score in a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatItem {
    pub format: i64,
    #[serde(default)]
    pub name: String,
    pub score: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityProfile {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub upgrade_allowed: bool,
    /// A quality ID, or a group's ID.
    pub cutoff: i64,
    pub items: Vec<QualityItem>,
    #[serde(default)]
    pub min_format_score: i64,
    #[serde(default)]
    pub cutoff_format_score: i64,
    #[serde(default = "one")]
    pub min_upgrade_format_score: i64,
    #[serde(default)]
    pub format_items: Vec<FormatItem>,
}

fn one() -> i64 {
    1
}

impl QualityProfile {
    /// Sonarr's default profile: every quality on the ladder, groups by name, the listed ones allowed.
    pub fn new_default(name: &str, cutoff: i64, allowed: &[i64]) -> Self {
        let mut items: Vec<QualityItem> = Vec::new();
        let mut group_id = 1000;
        let mut profile_cutoff = cutoff;
        let mut index = 0;
        while index < LADDER.len() {
            let weight = LADDER[index].weight;
            let group: Vec<_> = LADDER[index..].iter().take_while(|step| step.weight == weight).collect();
            index += group.len();
            let single = |step: &crate::LadderStep, allowed: bool| QualityItem {
                id: 0,
                name: None,
                quality: Some(step.quality.into()),
                items: Vec::new(),
                allowed,
                min_size: Some(step.min_size),
                max_size: step.max_size,
                preferred_size: Some(step.preferred_size),
            };
            if group.len() == 1 {
                items.push(single(group[0], allowed.contains(&group[0].quality.id)));
                continue;
            }
            let group_allowed = group.iter().any(|step| allowed.contains(&step.quality.id));
            if group.iter().any(|step| step.quality.id == cutoff) {
                profile_cutoff = group_id;
            }
            items.push(QualityItem {
                id: group_id,
                name: group[0].group.map(str::to_string),
                quality: None,
                items: group.iter().map(|step| single(step, group_allowed)).collect(),
                allowed: group_allowed,
                min_size: None,
                max_size: None,
                preferred_size: None,
            });
            group_id += 1;
        }
        Self {
            id: 0,
            name: name.to_string(),
            upgrade_allowed: false,
            cutoff: profile_cutoff,
            items,
            min_format_score: 0,
            cutoff_format_score: 0,
            min_upgrade_format_score: 1,
            format_items: Vec::new(),
        }
    }

    /// Fills in each quality's name, source and resolution, and lists every custom format once (unknown ones
    /// dropped, missing ones at score 0), named as they are now.
    pub fn normalize(&mut self, formats: &[(i64, String)]) {
        fn fill(items: &mut [QualityItem]) {
            for item in items {
                if let Some(found) = item.quality.as_ref().and_then(|given| quality(given.id)) {
                    item.quality = Some(found.into());
                }
                fill(&mut item.items);
            }
        }
        fill(&mut self.items);
        let mut format_items = Vec::new();
        for (id, name) in formats {
            let score = self.format_items.iter().find(|item| item.format == *id).map_or(0, |item| item.score);
            format_items.push(FormatItem { format: *id, name: name.clone(), score });
        }
        self.format_items = format_items;
    }

    /// Sonarr's rules for a profile. Answers every problem found.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        if self.name.trim().is_empty() {
            problems.push("A profile needs a name".to_string());
        }
        if self.min_upgrade_format_score < 1 {
            problems.push("Minimum Custom Format Score Increment must be at least 1".into());
        }
        let items = &self.items;
        if !items.iter().any(|item| item.allowed) {
            problems.push("Must contain at least one allowed quality".into());
        }
        if items.iter().any(|item| item.name.as_deref().is_some_and(|name| !name.trim().is_empty()) && item.quality.is_some()) {
            problems.push("Individual qualities should not be named".into());
        }
        if items.iter().any(|item| item.is_group() && item.items.len() <= 1) {
            problems.push("Groups must contain multiple qualities".into());
        }
        if items.iter().any(|item| item.is_group() && item.name.as_deref().is_none_or(|name| name.trim().is_empty())) {
            problems.push("Groups must have a name".into());
        }
        if items.iter().any(|item| item.is_group() && item.id == 0) {
            problems.push("Groups must have an ID".into());
        }
        let group_ids: Vec<i64> = items.iter().filter(|item| item.is_group()).map(|item| item.id).collect();
        if group_ids.iter().collect::<BTreeSet<_>>().len() != group_ids.len() {
            problems.push("Groups must have a unique ID".into());
        }
        let mut seen = BTreeSet::new();
        let mut repeated = false;
        for id in items.iter().flat_map(QualityItem::quality_ids) {
            repeated |= !seen.insert(id);
        }
        if repeated {
            problems.push("Qualities can only be used once".into());
        }
        if LADDER.iter().any(|step| !seen.contains(&step.quality.id)) || seen.iter().any(|id| quality(*id).is_none()) {
            problems.push("Must contain all qualities".into());
        }
        let cutoff_ok = items
            .iter()
            .any(|item| item.allowed && (if item.is_group() { item.id == self.cutoff } else { item.quality_ids() == [self.cutoff] }));
        if !cutoff_ok {
            problems.push("Cutoff must be an allowed quality or group".into());
        }
        let positive: i64 = self.format_items.iter().map(|item| item.score.max(0)).sum();
        let best = self.format_items.iter().map(|item| item.score).max().unwrap_or(0);
        if positive < self.min_format_score && best < self.min_format_score {
            problems.push("Minimum Custom Format Score can never be satisfied".into());
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }
}

/// Sonarr's release profile: words a release must or must not contain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseProfile {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, deserialize_with = "words")]
    pub required: Vec<String>,
    #[serde(default, deserialize_with = "words")]
    pub ignored: Vec<String>,
    /// 0 for every indexer.
    #[serde(default)]
    pub indexer_id: i64,
    #[serde(default)]
    pub tags: BTreeSet<i64>,
    #[serde(default)]
    pub excluded_tags: BTreeSet<i64>,
}

fn yes() -> bool {
    true
}

/// A list of words, or (as Sonarr also accepts) one comma-separated string.
fn words<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let words: Vec<String> = match value {
        Value::Null => Vec::new(),
        Value::String(text) => text.split(',').map(str::to_string).collect(),
        Value::Array(items) => items.into_iter().filter_map(|item| item.as_str().map(str::to_string)).collect(),
        _ => return Err(serde::de::Error::custom("expected a list of words")),
    };
    Ok(words.into_iter().map(|word| word.trim().to_string()).filter(|word| !word.is_empty()).collect())
}

impl ReleaseProfile {
    pub fn validate(&self) -> Result<(), Vec<String>> {
        if self.required.is_empty() && self.ignored.is_empty() {
            return Err(vec!["'Must contain' or 'Must not contain' is required".into()]);
        }
        Ok(())
    }
}

/// Sonarr's delay profile: how long to wait for a preferred protocol before grabbing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelayProfile {
    #[serde(default)]
    pub id: i64,
    #[serde(default = "yes")]
    pub enable_usenet: bool,
    #[serde(default = "yes")]
    pub enable_torrent: bool,
    /// usenet | torrent
    #[serde(default = "usenet")]
    pub preferred_protocol: String,
    /// Minutes.
    #[serde(default)]
    pub usenet_delay: i64,
    #[serde(default)]
    pub torrent_delay: i64,
    #[serde(default)]
    pub bypass_if_highest_quality: bool,
    #[serde(default)]
    pub bypass_if_above_custom_format_score: bool,
    #[serde(default)]
    pub minimum_custom_format_score: i64,
    /// Lower first; the default profile is last.
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub tags: BTreeSet<i64>,
}

fn usenet() -> String {
    "usenet".into()
}

/// The default delay profile's order: always last.
pub const DEFAULT_DELAY_ORDER: i64 = i32::MAX as i64;

impl DelayProfile {
    /// The profile every franchise without a tagged one uses: no delay, usenet preferred.
    pub fn default_profile() -> Self {
        Self {
            id: 1,
            enable_usenet: true,
            enable_torrent: true,
            preferred_protocol: "usenet".into(),
            usenet_delay: 0,
            torrent_delay: 0,
            bypass_if_highest_quality: true,
            bypass_if_above_custom_format_score: false,
            minimum_custom_format_score: 0,
            order: DEFAULT_DELAY_ORDER,
            tags: BTreeSet::new(),
        }
    }

    pub fn validate(&self, is_default: bool) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        if !self.enable_usenet && !self.enable_torrent {
            problems.push("Either Usenet or Torrent should be enabled".to_string());
        }
        if !matches!(self.preferred_protocol.as_str(), "usenet" | "torrent") {
            problems.push("The preferred protocol is usenet or torrent".into());
        }
        if self.usenet_delay < 0 || self.torrent_delay < 0 {
            problems.push("Delays cannot be negative".into());
        }
        if is_default && !self.tags.is_empty() {
            problems.push("The default profile cannot have tags".into());
        }
        if !is_default && self.tags.is_empty() {
            problems.push("A delay profile other than the default needs a tag".into());
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::*;

    #[test]
    fn the_default_profile_groups_by_weight_and_is_valid() {
        let profile = QualityProfile::new_default("HD", WEBDL_1080P.id, &[WEBDL_1080P.id, BLURAY_1080P.id]);
        assert_eq!(profile.items.len(), 18);
        let web = profile.items.iter().find(|item| item.name.as_deref() == Some("WEB 1080p")).unwrap();
        assert!(web.id >= 1000 && web.allowed && web.items.len() == 2 && web.items.iter().all(|item| item.allowed));
        assert_eq!(profile.cutoff, web.id);
        profile.validate().unwrap();
    }

    #[test]
    fn sonarrs_rules_catch_broken_profiles() {
        let mut profile = QualityProfile::new_default("x", SDTV.id, &[SDTV.id]);
        profile.items.remove(0);
        profile.cutoff = DVD.id;
        let problems = profile.validate().unwrap_err();
        assert!(problems.contains(&"Must contain all qualities".to_string()), "{problems:?}");
        assert!(problems.contains(&"Cutoff must be an allowed quality or group".to_string()), "{problems:?}");

        let mut none = QualityProfile::new_default("", SDTV.id, &[]);
        none.min_format_score = 10;
        none.format_items = vec![FormatItem { format: 1, name: "a".into(), score: 5 }];
        let problems = none.validate().unwrap_err();
        assert!(problems.iter().any(|problem| problem.contains("allowed quality")));
        assert!(problems.iter().any(|problem| problem.contains("name")));
        assert!(problems.iter().any(|problem| problem.contains("never be satisfied")));
    }

    #[test]
    fn normalizing_fills_qualities_and_lists_every_format() {
        let mut profile: QualityProfile = serde_json::from_value(serde_json::json!({
            "name": "Imported",
            "cutoff": 7,
            "items": [{ "quality": { "id": 7 }, "allowed": true }],
            "formatItems": [{ "format": 9, "score": 50 }, { "format": 2, "score": -10 }],
        }))
        .unwrap();
        profile.normalize(&[(2, "Raw".into()), (3, "10bit".into())]);
        assert_eq!(profile.items[0].quality.as_ref().unwrap().name.as_deref(), Some("Bluray-1080p"));
        assert_eq!(
            profile.format_items,
            [FormatItem { format: 2, name: "Raw".into(), score: -10 }, FormatItem { format: 3, name: "10bit".into(), score: 0 }]
        );
        assert_eq!(profile.min_upgrade_format_score, 1);
    }

    #[test]
    fn release_and_delay_profiles() {
        let release: ReleaseProfile = serde_json::from_value(serde_json::json!({ "required": "a, b ,", "ignored": ["c"] })).unwrap();
        assert_eq!((release.required.as_slice(), release.enabled), (["a".to_string(), "b".to_string()].as_slice(), true));
        let empty: ReleaseProfile = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(empty.validate().is_err());

        let default = DelayProfile::default_profile();
        default.validate(true).unwrap();
        let mut tagged = default.clone();
        assert!(tagged.validate(false).is_err());
        tagged.tags.insert(1);
        tagged.enable_usenet = false;
        tagged.enable_torrent = false;
        assert_eq!(tagged.validate(false).unwrap_err().len(), 1);
    }
}
