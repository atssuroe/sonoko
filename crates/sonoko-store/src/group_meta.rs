//! Franchises' Shoko group details (see migration 0023): what Shoko group sync records from Shoko and writes back.

use sqlx::Row;

use crate::{Result, Store};

/// A group's default image of one type.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupImage {
    /// Primary, Backdrop, Banner, Logo or Disc.
    pub image_type: String,
    pub uid: String,
    pub source: String,
    pub resource_id: String,
    pub content_type: String,
    /// A kept copy of an image a user uploaded.
    #[serde(skip)]
    pub data: Option<Vec<u8>>,
}

/// A franchise's Shoko group (or one of its subgroups), with its subgroups.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMeta {
    pub id: i64,
    pub name: Option<String>,
    pub description: Option<String>,
    pub preferred_aid: Option<i64>,
    pub user_tags: Vec<String>,
    pub images: Vec<GroupImage>,
    /// The anime directly in a subgroup (empty for the top-level group: it holds the rest of the franchise).
    pub members: Vec<i64>,
    pub children: Vec<GroupMeta>,
}

impl GroupMeta {
    /// Every anime in its subgroups, at any depth.
    pub fn nested_members(&self) -> Vec<i64> {
        let mut out = Vec::new();
        for child in &self.children {
            out.extend(child.members.iter().copied());
            out.extend(child.nested_members());
        }
        out
    }
}

impl Store {
    /// A franchise's recorded group details, or `None` when none were recorded.
    pub async fn group_meta(&self, franchise_id: i64) -> Result<Option<GroupMeta>> {
        let rows = sqlx::query(
            "SELECT id, parent_id, name, description, preferred_aid, user_tags_json
             FROM shoko_group_meta WHERE franchise_id = ? ORDER BY position, id",
        )
        .bind(franchise_id)
        .fetch_all(self.pool())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut metas: Vec<(Option<i64>, GroupMeta)> = Vec::new();
        for row in &rows {
            let id: i64 = row.get(0);
            let members: Vec<i64> = sqlx::query_scalar("SELECT aid FROM shoko_group_member WHERE meta_id = ? ORDER BY aid")
                .bind(id)
                .fetch_all(self.pool())
                .await?;
            let images = sqlx::query(
                "SELECT image_type, uid, source, resource_id, content_type, data FROM shoko_group_image WHERE meta_id = ? ORDER BY image_type",
            )
            .bind(id)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(|image| GroupImage {
                image_type: image.get(0),
                uid: image.get(1),
                source: image.get(2),
                resource_id: image.get(3),
                content_type: image.get(4),
                data: image.get(5),
            })
            .collect();
            let tags: String = row.get(5);
            metas.push((
                row.get(1),
                GroupMeta {
                    id,
                    name: row.get(2),
                    description: row.get(3),
                    preferred_aid: row.get(4),
                    user_tags: serde_json::from_str(&tags).unwrap_or_default(),
                    images,
                    members,
                    children: Vec::new(),
                },
            ));
        }
        fn build(parent: Option<i64>, metas: &[(Option<i64>, GroupMeta)]) -> Vec<GroupMeta> {
            metas
                .iter()
                .filter(|(of, _)| *of == parent)
                .map(|(_, meta)| GroupMeta { children: build(Some(meta.id), metas), ..meta.clone() })
                .collect()
        }
        Ok(build(None, &metas).into_iter().next())
    }

    /// Every franchise's recorded group details.
    pub async fn all_group_meta(&self) -> Result<std::collections::HashMap<i64, GroupMeta>> {
        let ids: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT franchise_id FROM shoko_group_meta").fetch_all(self.pool()).await?;
        let mut out = std::collections::HashMap::new();
        for id in ids {
            if let Some(meta) = self.group_meta(id).await? {
                out.insert(id, meta);
            }
        }
        Ok(out)
    }

    /// Replaces a franchise's recorded group details (ids in `meta` are ignored; new ones are given).
    pub async fn set_group_meta(&self, franchise_id: i64, meta: &GroupMeta) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("DELETE FROM shoko_group_meta WHERE franchise_id = ?").bind(franchise_id).execute(&mut *tx).await?;
        let mut stack: Vec<(Option<i64>, usize, &GroupMeta)> = vec![(None, 0, meta)];
        while let Some((parent, position, meta)) = stack.pop() {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO shoko_group_meta (franchise_id, parent_id, position, name, description, preferred_aid, user_tags_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(franchise_id)
            .bind(parent)
            .bind(position as i64)
            .bind(&meta.name)
            .bind(&meta.description)
            .bind(meta.preferred_aid)
            .bind(serde_json::to_string(&meta.user_tags).expect("tags serialize"))
            .fetch_one(&mut *tx)
            .await?;
            for aid in &meta.members {
                sqlx::query("INSERT OR IGNORE INTO shoko_group_member (meta_id, aid) VALUES (?, ?)")
                    .bind(id)
                    .bind(aid)
                    .execute(&mut *tx)
                    .await?;
            }
            for image in &meta.images {
                sqlx::query(
                    "INSERT OR REPLACE INTO shoko_group_image (meta_id, image_type, uid, source, resource_id, content_type, data)
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(&image.image_type)
                .bind(&image.uid)
                .bind(&image.source)
                .bind(&image.resource_id)
                .bind(&image.content_type)
                .bind(&image.data)
                .execute(&mut *tx)
                .await?;
            }
            for (index, child) in meta.children.iter().enumerate().rev() {
                stack.push((Some(id), index, child));
            }
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_group_tree_is_kept_whole() {
        let store = Store::open_in_memory().await.unwrap();
        sqlx::query("INSERT INTO franchise (id, anchor_aid, title, monitored, monitor_new_entries, quality_profile_id, added_at) VALUES (1, 1, 'A', 1, 'all', 1, '2026-01-01')")
            .execute(store.pool())
            .await
            .unwrap();
        let meta = GroupMeta {
            name: Some("My Name".into()),
            description: Some("Mine".into()),
            preferred_aid: Some(1),
            user_tags: vec!["fav".into()],
            images: vec![GroupImage {
                image_type: "Primary".into(),
                uid: "u".into(),
                source: "User".into(),
                resource_id: "r".into(),
                content_type: "image/png".into(),
                data: Some(vec![1, 2, 3]),
            }],
            children: vec![
                GroupMeta { name: Some("Movies".into()), members: vec![3, 4], ..Default::default() },
                GroupMeta { members: vec![5], children: vec![GroupMeta { members: vec![6], ..Default::default() }], ..Default::default() },
            ],
            ..Default::default()
        };
        store.set_group_meta(1, &meta).await.unwrap();
        let read = store.group_meta(1).await.unwrap().unwrap();
        assert_eq!((read.name.as_deref(), read.user_tags.clone(), read.images.len()), (Some("My Name"), vec!["fav".to_string()], 1));
        assert_eq!(read.children.len(), 2);
        assert_eq!((read.children[0].name.as_deref(), read.children[0].members.clone()), (Some("Movies"), vec![3, 4]));
        assert_eq!(read.children[1].children[0].members, vec![6]);
        assert_eq!(read.nested_members(), vec![3, 4, 5, 6]);
        assert_eq!(read.images[0].data.as_deref(), Some(&[1u8, 2, 3][..]), "an uploaded image's bytes are kept");
        assert_eq!(store.all_group_meta().await.unwrap().len(), 1);
        assert!(store.group_meta(2).await.unwrap().is_none());
    }
}
