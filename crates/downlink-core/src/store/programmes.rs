use sqlx::{FromRow, QueryBuilder, Sqlite, SqliteConnection};

use super::Store;
use crate::error::Result;

#[derive(Debug, Clone, Default, PartialEq, Eq, FromRow)]
pub struct ProgrammeRow {
    pub channel_id: i64,
    pub start_utc: i64,
    pub end_utc: i64,
    pub ext_id: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub flags: i64,
    /// Artwork URL from the guide (XMLTV `<icon>`), if any.
    pub icon: Option<String>,
    /// From `programme_meta` (see [`PROGRAMME_COLS`]): raw categories joined by
    /// [`CATEGORY_SEP`]. On write, rows with any meta also upsert their `programme_meta` row.
    #[sqlx(default)]
    pub categories: Option<String>,
    #[sqlx(default)]
    pub rating: Option<String>,
    /// `programme_meta.flags` (REPEAT / LAST_CHANCE); `None` when the row has no meta.
    #[sqlx(default)]
    pub meta_flags: Option<i64>,
}

/// Separator between stored category strings.
pub const CATEGORY_SEP: char = '\u{1F}';
/// Most categories kept per programme.
pub const MAX_CATEGORIES: usize = 8;

/// Columns for a [`ProgrammeRow`] read from `programme` joined with [`PROGRAMME_META_JOIN`].
pub(crate) const PROGRAMME_COLS: &str = "programme.channel_id, programme.start_utc, \
    programme.end_utc, programme.ext_id, programme.title, programme.subtitle, \
    programme.description, programme.season, programme.episode, programme.flags, programme.icon, \
    pm.categories AS categories, pm.rating AS rating, pm.flags AS meta_flags";
/// Join `programme_meta` (alias `pm`) onto `programme`. The end time must match too, so meta
/// from a programme that has since been replaced at the same start is ignored.
pub(crate) const PROGRAMME_META_JOIN: &str = "LEFT JOIN programme_meta pm \
    ON pm.channel_id = programme.channel_id AND pm.start_utc = programme.start_utc \
    AND pm.end_utc = programme.end_utc";

/// Join categories for storage: trimmed, empty and duplicate (case-insensitive) dropped, at most
/// [`MAX_CATEGORIES`]. `None` when nothing is left.
pub fn join_categories<S: AsRef<str>>(cats: &[S]) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<&str> = Vec::new();
    for c in cats {
        let c = c.as_ref().trim();
        let key = c.to_lowercase();
        if c.is_empty() || c.contains(CATEGORY_SEP) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(c);
        if out.len() >= MAX_CATEGORIES {
            break;
        }
    }
    (!out.is_empty()).then(|| out.join(&CATEGORY_SEP.to_string()))
}

/// The stored categories of a row, split.
pub fn split_categories(joined: Option<&str>) -> Vec<String> {
    joined
        .map(|s| s.split(CATEGORY_SEP).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Metadata for one programme in `programme_meta`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgrammeMetaRow {
    pub channel_id: i64,
    pub start_utc: i64,
    pub end_utc: i64,
    pub categories: Option<String>,
    pub rating: Option<String>,
    pub flags: i64,
}

impl ProgrammeMetaRow {
    pub fn is_empty(&self) -> bool {
        self.categories.is_none() && self.rating.is_none() && self.flags == 0
    }
}

/// Rows per write transaction when a guide window is stored (see `replace_programme_window`).
const WINDOW_WRITE_ROWS: usize = 5_000;

impl Store {
    pub async fn programme_row(
        &self,
        channel_id: i64,
        start_utc: i64,
    ) -> Result<Option<ProgrammeRow>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {PROGRAMME_COLS} FROM programme {PROGRAMME_META_JOIN}
             WHERE programme.channel_id = ? AND programme.start_utc = ?"
        )))
        .bind(channel_id)
        .bind(start_utc)
        .fetch_optional(self.pool())
        .await?)
    }

    /// Upsert programmes in one transaction. Returns rows written.
    pub async fn upsert_programmes(&self, rows: &[ProgrammeRow]) -> Result<usize> {
        if rows.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool().begin().await?;
        Self::write_programmes(&mut tx, rows).await?;
        tx.commit().await?;
        Ok(rows.len())
    }

    async fn write_programmes(db: &mut SqliteConnection, rows: &[ProgrammeRow]) -> Result<()> {
        let mut changed = 0;
        for chunk in rows.chunks(90) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "INSERT INTO programme (channel_id, start_utc, end_utc, ext_id, title, subtitle,
                                        description, season, episode, flags, icon) ",
            );
            query.push_values(chunk, |mut b, p| {
                b.push_bind(p.channel_id)
                    .push_bind(p.start_utc)
                    .push_bind(p.end_utc)
                    .push_bind(&p.ext_id)
                    .push_bind(&p.title)
                    .push_bind(&p.subtitle)
                    .push_bind(&p.description)
                    .push_bind(p.season)
                    .push_bind(p.episode)
                    .push_bind(p.flags)
                    .push_bind(&p.icon);
            });
            query.push(
                " ON CONFLICT(channel_id, start_utc) DO UPDATE SET
                   end_utc = excluded.end_utc, ext_id = excluded.ext_id, title = excluded.title,
                   subtitle = excluded.subtitle, description = excluded.description,
                   season = excluded.season, episode = excluded.episode, flags = excluded.flags,
                   icon = excluded.icon
                 WHERE (programme.end_utc, programme.ext_id, programme.title, programme.subtitle,
                        programme.description, programme.season, programme.episode, programme.flags,
                        programme.icon)
                    IS NOT (excluded.end_utc, excluded.ext_id, excluded.title, excluded.subtitle,
                            excluded.description, excluded.season, excluded.episode, excluded.flags,
                            excluded.icon)",
            );
            changed += query
                .build()
                .persistent(chunk.len() == 90)
                .execute(&mut *db)
                .await?
                .rows_affected();
        }
        let meta: Vec<ProgrammeMetaRow> = rows
            .iter()
            .filter_map(|p| {
                let m = ProgrammeMetaRow {
                    channel_id: p.channel_id,
                    start_utc: p.start_utc,
                    end_utc: p.end_utc,
                    categories: p.categories.clone(),
                    rating: p.rating.clone(),
                    flags: p.meta_flags.unwrap_or(0),
                };
                (!m.is_empty()).then_some(m)
            })
            .collect();
        Self::write_programme_meta(&mut *db, &meta).await?;
        if changed >= 1_000 {
            // Bulk inserts leave more FTS segments behind. A bounded merge keeps prefix
            // searches fast without rebuilding the index or delaying small refreshes.
            sqlx::query("INSERT INTO programme_fts(programme_fts, rank) VALUES ('merge', 64)")
                .execute(db)
                .await?;
        }
        Ok(())
    }

    async fn write_programme_meta(
        db: &mut SqliteConnection,
        rows: &[ProgrammeMetaRow],
    ) -> Result<u64> {
        let mut changed = 0;
        for chunk in rows.chunks(150) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "INSERT INTO programme_meta (channel_id, start_utc, end_utc, categories, rating, flags) ",
            );
            query.push_values(chunk, |mut b, m| {
                b.push_bind(m.channel_id)
                    .push_bind(m.start_utc)
                    .push_bind(m.end_utc)
                    .push_bind(&m.categories)
                    .push_bind(&m.rating)
                    .push_bind(m.flags);
            });
            query.push(
                " ON CONFLICT(channel_id, start_utc) DO UPDATE SET
                   end_utc = excluded.end_utc, categories = excluded.categories,
                   rating = excluded.rating, flags = excluded.flags
                 WHERE (programme_meta.end_utc, programme_meta.categories, programme_meta.rating,
                        programme_meta.flags)
                    IS NOT (excluded.end_utc, excluded.categories, excluded.rating, excluded.flags)",
            );
            changed += query
                .build()
                .persistent(chunk.len() == 150)
                .execute(&mut *db)
                .await?
                .rows_affected();
        }
        Ok(changed)
    }

    /// Upsert guide metadata on its own (a source's secondary feed, or a details lookup). Rows
    /// with nothing in them are skipped. Returns rows changed.
    pub async fn upsert_programme_meta(&self, rows: &[ProgrammeMetaRow]) -> Result<u64> {
        let rows: Vec<ProgrammeMetaRow> = rows.iter().filter(|m| !m.is_empty()).cloned().collect();
        if rows.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let mut changed = 0;
        for chunk in rows.chunks(WINDOW_WRITE_ROWS) {
            changed += Self::write_programme_meta(&mut tx, chunk).await?;
        }
        tx.commit().await?;
        Ok(changed)
    }

    /// Reconcile one authoritative source window: drop stored programmes the window no longer
    /// has, then upsert the rest in [`WINDOW_WRITE_ROWS`]-row transactions. A window for tens of
    /// thousands of channels is hundreds of thousands of rows; one transaction held the write
    /// lock long enough for unrelated writes (favourites, resume positions) to time out.
    pub async fn replace_programme_window(
        &self,
        source_id: i64,
        window: crate::source::TimeWindow,
        rows: &[ProgrammeRow],
    ) -> Result<usize> {
        let keys: std::collections::HashSet<_> =
            rows.iter().map(|p| (p.channel_id, p.start_utc)).collect();
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let previous: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT rowid, channel_id, start_utc FROM programme WHERE start_utc < ? AND end_utc > ?
              AND channel_id IN (SELECT id FROM channel WHERE source_id = ?)",
        )
        .bind(window.end_utc)
        .bind(window.start_utc)
        .bind(source_id)
        .fetch_all(&mut *tx)
        .await?;
        let obsolete: Vec<_> = previous
            .into_iter()
            .filter_map(|(rowid, channel, start)| {
                (!keys.contains(&(channel, start))).then_some(rowid)
            })
            .collect();
        Self::delete_programme_rows(&mut tx, &obsolete).await?;
        tx.commit().await?;
        for chunk in rows.chunks(WINDOW_WRITE_ROWS) {
            let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
            Self::write_programmes(&mut tx, chunk).await?;
            tx.commit().await?;
        }
        Ok(rows.len())
    }

    pub(crate) async fn delete_programme_rows(
        db: &mut SqliteConnection,
        rowids: &[i64],
    ) -> Result<u64> {
        if rowids.is_empty() {
            return Ok(0);
        }
        let result =
            sqlx::query("DELETE FROM programme WHERE rowid IN (SELECT value FROM json_each(?))")
                .bind(serde_json::to_string(rowids)?)
                .execute(db)
                .await?;
        Ok(result.rows_affected())
    }

    /// Delete a source's programmes that overlap `[start, end)`; used before re-filling a window
    /// so programmes the server dropped do not linger.
    pub async fn delete_programmes_overlapping(
        &self,
        source_id: i64,
        start: i64,
        end: i64,
    ) -> Result<u64> {
        let r = sqlx::query(
            "DELETE FROM programme WHERE start_utc < ? AND end_utc > ?
               AND channel_id IN (SELECT id FROM channel WHERE source_id = ?)",
        )
        .bind(end)
        .bind(start)
        .bind(source_id)
        .execute(self.pool())
        .await?;
        Ok(r.rows_affected())
    }

    /// Drop one source's programmes that ended before `before_utc`.
    pub async fn prune_source_programmes(&self, source_id: i64, before_utc: i64) -> Result<u64> {
        sqlx::query(
            "DELETE FROM programme_meta WHERE end_utc < ?
               AND channel_id IN (SELECT id FROM channel WHERE source_id = ?)",
        )
        .bind(before_utc)
        .bind(source_id)
        .execute(self.pool())
        .await?;
        let r = sqlx::query(
            "DELETE FROM programme WHERE end_utc < ?
               AND channel_id IN (SELECT id FROM channel WHERE source_id = ?)",
        )
        .bind(before_utc)
        .bind(source_id)
        .execute(self.pool())
        .await?;
        Ok(r.rows_affected())
    }

    /// Drop programmes that ended before `before_utc` (PLAN §7.4).
    pub async fn prune_programmes(&self, before_utc: i64) -> Result<u64> {
        sqlx::query("DELETE FROM programme_meta WHERE end_utc < ?")
            .bind(before_utc)
            .execute(self.pool())
            .await?;
        let r = sqlx::query("DELETE FROM programme WHERE end_utc < ?")
            .bind(before_utc)
            .execute(self.pool())
            .await?;
        Ok(r.rows_affected())
    }
}
