//! The initial mirror and re-syncs: page through Shoko and replace the mirror tables.
//!
//! Each page is written in one transaction together with the cursor that says
//! which page comes next, so an interrupted run picks up where it stopped. A
//! run keeps its start time in `sync_cursor['mirror.run']`; once a step has
//! read every page, rows that step did not refresh since that time are what
//! Shoko no longer has, and are removed. If Shoko's total changes while a step
//! pages (an anime added or removed shifts the pages), the step starts over,
//! so nothing is removed by mistake.

use sonoko_shoko::{ShokoClient, ShokoError};
use sonoko_store::{MirrorTable, Store, StoreError};
use thiserror::Error;
use tracing::{info, warn};

use crate::map;
use crate::status::StatusBoard;

#[derive(Debug, Error)]
pub enum MirrorError {
    #[error(transparent)]
    Shoko(#[from] ShokoError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<sonoko_store::SqlError> for MirrorError {
    fn from(error: sonoko_store::SqlError) -> Self {
        MirrorError::Store(StoreError::Sql(error))
    }
}

/// Page sizes (Shoko's maximums by default).
#[derive(Debug, Clone, Copy)]
pub struct MirrorOptions {
    pub anime_page_size: u32,
    pub relation_page_size: u32,
    pub episode_page_size: u32,
    pub file_page_size: u32,
}

impl Default for MirrorOptions {
    fn default() -> Self {
        Self { anime_page_size: 250, relation_page_size: 100, episode_page_size: 1000, file_page_size: 1000 }
    }
}

/// What to sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorKind {
    /// Everything: anime, relations, episodes, files, managed folders. Resumable.
    Full,
    /// Files and managed folders only, after the event feed was down. Shoko cannot list files changed
    /// since a time, so this stands in for the bible's delta sweep.
    Files,
}

impl MirrorKind {
    fn name(self) -> &'static str {
        match self {
            MirrorKind::Full => "full",
            MirrorKind::Files => "files",
        }
    }

    fn steps(self) -> &'static [Step] {
        match self {
            MirrorKind::Full => &[Step::Anime, Step::Relations, Step::Episodes, Step::Files, Step::Folders],
            MirrorKind::Files => &[Step::Files, Step::Folders],
        }
    }

    fn run_key(self) -> &'static str {
        match self {
            MirrorKind::Full => "mirror.run",
            MirrorKind::Files => "resync.run",
        }
    }

    fn step_key(self) -> &'static str {
        match self {
            MirrorKind::Full => "mirror.step",
            MirrorKind::Files => "resync.step",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Anime,
    Relations,
    Episodes,
    Files,
    Folders,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Anime => "anime",
            Step::Relations => "relations",
            Step::Episodes => "episodes",
            Step::Files => "files",
            Step::Folders => "folders",
        }
    }

    fn parse(name: &str) -> Option<Step> {
        [Step::Anime, Step::Relations, Step::Episodes, Step::Files, Step::Folders].into_iter().find(|step| step.name() == name)
    }

    fn table(self) -> Option<MirrorTable> {
        match self {
            Step::Anime => Some(MirrorTable::Anime),
            Step::Relations => Some(MirrorTable::Relations),
            Step::Episodes => Some(MirrorTable::Episodes),
            Step::Files => Some(MirrorTable::Files),
            Step::Folders => None,
        }
    }
}

/// Where a run is: `<step>:<next page>:<total seen, or -1>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Position {
    step: Step,
    page: u32,
    total: Option<i64>,
}

impl Position {
    fn encode(self) -> String {
        format!("{}:{}:{}", self.step.name(), self.page, self.total.unwrap_or(-1))
    }

    fn decode(text: &str) -> Option<Position> {
        let mut parts = text.split(':');
        let step = Step::parse(parts.next()?)?;
        let page = parts.next()?.parse().ok().filter(|page| *page >= 1)?;
        let total = parts.next()?.parse::<i64>().ok().filter(|total| *total >= 0);
        Some(Position { step, page, total })
    }
}

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MirrorReport {
    /// Whether the run picked up an interrupted one.
    pub resumed: bool,
    /// Pages read from Shoko.
    pub pages: u32,
    /// Rows removed because Shoko no longer has them.
    pub removed: u64,
    /// Steps that started over because Shoko's total changed mid-step.
    pub restarts: u32,
}

const MAX_RESTARTS: u32 = 3;

/// Runs a full mirror or a files re-sync to the end, resuming an interrupted full mirror.
pub async fn run_mirror(
    client: &ShokoClient,
    store: &Store,
    status: &StatusBoard,
    kind: MirrorKind,
    options: MirrorOptions,
) -> Result<MirrorReport, MirrorError> {
    status.update(|status| {
        status.mirror.running = true;
        status.mirror.kind = Some(kind.name().into());
        status.mirror.last_error = None;
    });
    let result = Runner { client, store, status, kind, options, report: MirrorReport::default() }.run().await;
    status.update(|status| {
        status.mirror.running = false;
        status.mirror.step = None;
        status.mirror.page = None;
        status.mirror.total = None;
        match &result {
            Ok(_) => status.mirror.last_completed_at = Some(sonoko_store::now()),
            Err(error) => status.mirror.last_error = Some(error.to_string()),
        }
    });
    result
}

struct Runner<'a> {
    client: &'a ShokoClient,
    store: &'a Store,
    status: &'a StatusBoard,
    kind: MirrorKind,
    options: MirrorOptions,
    report: MirrorReport,
}

impl Runner<'_> {
    async fn run(mut self) -> Result<MirrorReport, MirrorError> {
        let steps = self.kind.steps();
        let saved_run = self.store.cursor(self.kind.run_key()).await?;
        let saved_position = self.store.cursor(self.kind.step_key()).await?.as_deref().and_then(Position::decode);
        let (started_at, mut position) = match (self.kind, saved_run, saved_position) {
            (MirrorKind::Full, Some(started_at), Some(position)) if steps.contains(&position.step) => {
                info!(step = position.step.name(), page = position.page, "resuming the interrupted Shoko mirror");
                self.report.resumed = true;
                (started_at, position)
            }
            _ => {
                let started_at = sonoko_store::now();
                let position = Position { step: steps[0], page: 1, total: None };
                let mut tx = self.store.begin().await?;
                sonoko_store::set_cursor(&mut tx, self.kind.run_key(), &started_at).await?;
                sonoko_store::set_cursor(&mut tx, self.kind.step_key(), &position.encode()).await?;
                tx.commit().await?;
                info!(kind = self.kind.name(), "starting a Shoko sync");
                (started_at, position)
            }
        };

        let first = steps.iter().position(|step| *step == position.step).unwrap_or(0);
        for (index, step) in steps.iter().enumerate().skip(first) {
            if index > first {
                position = Position { step: *step, page: 1, total: None };
            }
            self.run_step(position, &started_at).await?;
        }

        let mut tx = self.store.begin().await?;
        sonoko_store::delete_cursor(&mut tx, self.kind.run_key()).await?;
        sonoko_store::delete_cursor(&mut tx, self.kind.step_key()).await?;
        let completed_key = match self.kind {
            MirrorKind::Full => "mirror.completed_at",
            MirrorKind::Files => "resync.completed_at",
        };
        sonoko_store::set_cursor(&mut tx, completed_key, &sonoko_store::now()).await?;
        tx.commit().await?;
        info!(kind = self.kind.name(), pages = self.report.pages, removed = self.report.removed, "Shoko sync finished");
        Ok(self.report)
    }

    async fn run_step(&mut self, start: Position, started_at: &str) -> Result<(), MirrorError> {
        let step = start.step;
        if step == Step::Folders {
            let folders: Vec<_> = self.client.managed_folders().await?.iter().map(map::folder_row).collect();
            let mut tx = self.store.begin().await?;
            sonoko_store::replace_folders(&mut tx, &folders).await?;
            sonoko_store::set_cursor(
                &mut tx,
                self.kind.step_key(),
                &Position { step, page: 1, total: Some(folders.len() as i64) }.encode(),
            )
            .await?;
            tx.commit().await?;
            self.report.pages += 1;
            return Ok(());
        }

        let page_size = self.page_size(step);
        let mut page = start.page;
        let mut expected_total = start.total;
        let mut restarts = 0;
        let mut stable = true;
        loop {
            self.status.update(|status| {
                status.mirror.step = Some(step.name().into());
                status.mirror.page = Some(page);
                status.mirror.total = expected_total;
            });
            let (total, count) = self.read_page(step, page, page_size).await?;
            self.report.pages += 1;
            if let Some(expected) = expected_total
                && expected != total
            {
                if restarts < MAX_RESTARTS {
                    restarts += 1;
                    self.report.restarts += 1;
                    warn!(step = step.name(), expected, total, "Shoko's total changed while paging; starting the step over");
                    page = 1;
                    expected_total = Some(total);
                    self.store.set_cursor(self.kind.step_key(), &Position { step, page, total: expected_total }.encode()).await?;
                    continue;
                }
                // Shoko keeps changing: finish the step, but remove nothing on the strength of it.
                warn!(step = step.name(), "Shoko's total keeps changing; not removing stale rows this time");
                stable = false;
            }
            expected_total = Some(total);
            if count == 0 || i64::from(page) * i64::from(page_size) >= total {
                break;
            }
            page += 1;
        }

        let mut tx = self.store.begin().await?;
        if stable && let Some(table) = step.table() {
            self.report.removed += sonoko_store::sweep_stale(&mut tx, table, started_at).await?;
        }
        if step == Step::Episodes {
            sonoko_store::count_specials(&mut tx, None).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    fn page_size(&self, step: Step) -> u32 {
        match step {
            Step::Anime => self.options.anime_page_size,
            Step::Relations => self.options.relation_page_size,
            Step::Episodes => self.options.episode_page_size,
            Step::Files | Step::Folders => self.options.file_page_size,
        }
    }

    /// Reads one page and writes it with the cursor naming the next page. Answers Shoko's total and the page's length.
    async fn read_page(&self, step: Step, page: u32, page_size: u32) -> Result<(i64, usize), MirrorError> {
        let next = |total: i64| Position { step, page: page + 1, total: Some(total) }.encode();
        match step {
            Step::Anime => {
                let result = self.client.anidb_anime_page(page, page_size).await?;
                let mut tx = self.store.begin().await?;
                for anime in &result.list {
                    sonoko_store::upsert_anime(&mut tx, &map::anime_row(anime)).await?;
                }
                sonoko_store::set_cursor(&mut tx, self.kind.step_key(), &next(result.total)).await?;
                tx.commit().await?;
                Ok((result.total, result.list.len()))
            }
            Step::Relations => {
                let result = self.client.relations_page(page, page_size).await?;
                let mut tx = self.store.begin().await?;
                for relation in result.list.iter().filter_map(map::relation_row) {
                    sonoko_store::upsert_relation(&mut tx, &relation).await?;
                }
                sonoko_store::set_cursor(&mut tx, self.kind.step_key(), &next(result.total)).await?;
                tx.commit().await?;
                Ok((result.total, result.list.len()))
            }
            Step::Episodes => {
                let result = self.client.episodes_page(page, page_size).await?;
                let mut tx = self.store.begin().await?;
                for episode in &result.list {
                    sonoko_store::upsert_episode(&mut tx, &map::episode_row(episode)).await?;
                }
                sonoko_store::set_cursor(&mut tx, self.kind.step_key(), &next(result.total)).await?;
                tx.commit().await?;
                Ok((result.total, result.list.len()))
            }
            Step::Files => {
                let result = self.client.files_page(page, page_size).await?;
                let mut tx = self.store.begin().await?;
                for file in &result.list {
                    sonoko_store::upsert_file(&mut tx, &map::file_row(file)).await?;
                }
                sonoko_store::set_cursor(&mut tx, self.kind.step_key(), &next(result.total)).await?;
                tx.commit().await?;
                Ok((result.total, result.list.len()))
            }
            Step::Folders => unreachable!("folders are not paged"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip() {
        let position = Position { step: Step::Episodes, page: 3, total: Some(2400) };
        assert_eq!(Position::decode(&position.encode()), Some(position));
        assert_eq!(Position::decode("files:1:-1"), Some(Position { step: Step::Files, page: 1, total: None }));
        assert_eq!(Position::decode("nonsense:1:1"), None);
        assert_eq!(Position::decode("anime:0:1"), None);
    }
}
