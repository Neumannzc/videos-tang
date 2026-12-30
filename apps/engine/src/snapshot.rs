//! Bounded library snapshots. Cursors are tied to one workspace revision.
//! The UI can display the first page immediately, but only publishes a
//! delta base after every page of that revision has been assembled.
use crate::common::*;
use crate::storage::{records, strings};
use rusqlite::Connection;
use std::collections::HashSet;

const PAGE_BYTES: usize = 4 * 1024 * 1024;
const PAGE_ROWS: usize = 1024;
const LINKS: i64 = 4096;

fn generation(db: &Connection, key: &str) -> Result<String> {
    let max: i64 = db.query_row("SELECT coalesce(max(seq),0) FROM asset_changes", [], |r| {
        r.get(0)
    })?;
    Ok(format!("{key}-{max}"))
}

fn projection(summary: bool) -> &'static str {
    if summary {
        "json_remove(data,'$.description','$.comments')"
    } else {
        "data"
    }
}

fn delta(db: &Connection, last: i64, from: &str, summary: bool) -> Result<Option<V>> {
    let mut changed = strings(
        db,
        "SELECT DISTINCT asset FROM asset_changes WHERE seq>?",
        [last],
    )?
    .into_iter()
    .collect::<HashSet<_>>();
    let mut edits = Vec::new();
    if !changed.is_empty() {
        let mut bytes = 0;
        let mut lookup = db.prepare(&format!(
            "SELECT {} FROM assets WHERE id=?",
            projection(summary)
        ))?;
        let keys = strings(
            db,
            "SELECT id FROM assets ORDER BY created DESC,rowid DESC",
            [],
        )?;
        for (index, key) in keys.into_iter().enumerate() {
            if !changed.remove(&key) {
                continue;
            }
            let data: String = lookup.query_row([key], |r| r.get(0))?;
            bytes += data.len() + 48;
            // A large delta becomes an ordinary paged snapshot, never a
            // partial set of edits indexed against the wrong asset array.
            if bytes > PAGE_BYTES || edits.len() >= PAGE_ROWS {
                return Ok(None);
            }
            edits.push(json!({"index":index,"asset":parse(data)?}));
            if changed.is_empty() {
                break;
            }
        }
    }
    Ok(Some(json!({"from":from,"removed":changed,"changed":edits})))
}

fn asset_page(db: &Connection, cursor: &V, limit: usize) -> Result<(Vec<V>, V)> {
    let summary = cursor.b("summary");
    let before = |k| cursor.s(k).parse::<i64>().unwrap_or(i64::MAX);
    let mut stmt = db.prepare(&format!(
        "SELECT created,rowid,{} FROM assets
       WHERE (created,rowid)<(?,?) ORDER BY created DESC,rowid DESC LIMIT ?",
        projection(summary)
    ))?;
    let mut rows = stmt.query(params![before("created"), before("row"), limit as i64 + 1])?;
    let mut out = Vec::with_capacity(limit);
    let mut next = V::Null;
    let mut bytes = 0;
    let mut previous = (0_i64, 0_i64);
    while let Some(row) = rows.next()? {
        let raw: String = row.get(2)?;
        if out.len() == limit || (!out.is_empty() && bytes + raw.len() + 1 > PAGE_BYTES) {
            next = json!({"token":cursor["token"],"links":cursor.b("links"),"summary":summary,
                       "created":previous.0.to_string(),"row":previous.1.to_string()});
            break;
        }
        ensure!(
            raw.len() <= PAGE_BYTES,
            "单条素材元数据超过 4 MiB，请使用摘要模式或精简素材详情"
        );
        bytes += raw.len() + 1;
        out.push(parse(raw)?);
        previous = (row.get(0)?, row.get(1)?);
    }
    if next.is_null() && cursor.b("links") {
        next = json!({"token":cursor["token"],"members":true});
    }
    Ok((out, next))
}

impl Engine {
    pub fn catalog_page(&self, cursor: &V) -> Result<V> {
        let db = lock(&self.db);
        let token = generation(&db, &self.key)?;
        if token != cursor.s("token") {
            return Ok(json!({"reset":true}));
        }
        if cursor.b("members") {
            let mut links = records(
                &db,
                "SELECT json_array(project,asset) FROM uses
                WHERE (project,asset)>(?,?) ORDER BY project,asset LIMIT ?",
                params![cursor.s("project"), cursor.s("asset"), LINKS + 1],
            )?;
            let mut next = V::Null;
            if links.len() > LINKS as usize {
                links.pop();
                let end = &links[links.len() - 1];
                next = json!({"token":token,"members":true,"project":end[0],"asset":end[1]});
            }
            return Ok(json!({"links":links,"next":next}));
        }
        let (assets, next) = asset_page(&db, cursor, PAGE_ROWS)?;
        Ok(json!({"assets":assets,"next":next}))
    }

    pub fn snapshot(&self, a: &V) -> Result<V> {
        self.verify()?;
        let cache = {
            let mut v = lock(&self.disk_stats);
            if now().saturating_sub(v.0) > 5000 {
                *v = (now(), dir_size(&self.cache));
            }
            v.1
        };
        let db = lock(&self.db);
        let token = generation(&db, &self.key)?;
        let summary = a.b("summary");
        let from = a.s("token");
        let (min,max):(i64,i64)=db.query_row(
            "SELECT coalesce((SELECT min(seq) FROM asset_changes),0),coalesce((SELECT max(seq) FROM asset_changes),0)",[],
            |r|Ok((r.get(0)?,r.get(1)?)))?;
        let last = from
            .strip_prefix(&format!("{}-", self.key))
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|s| *s >= min - 1 && *s <= max && max - s <= 5000);
        let links = db.query_row("SELECT count(*) FROM uses", [], |r| r.get::<_, i64>(0))? > LINKS;
        let projects = records(
            &db,
            if links {
                "SELECT json_object('id',id,'name',name,'assets',json('[]'),'count',(SELECT count(*) FROM uses WHERE project=p.id)) FROM projects p ORDER BY rowid DESC"
            } else {
                "SELECT json_object('id',id,'name',name,'assets',json((SELECT json_group_array(asset) FROM uses WHERE project=p.id))) FROM projects p ORDER BY rowid DESC"
            },
            [],
        )?;
        // Progress updates can arrive many times a second without changing
        // a single asset. Avoid re-parsing every description in that case.
        let totals = {
            let mut cache = lock(&self.catalog_totals);
            if cache.0 != token {
                let totals=records(&db,"SELECT json_object('all',count(*),'raw',total(trashed=0 AND json_extract(data,'$.kind')='raw'),'clip',total(trashed=0 AND json_extract(data,'$.kind')='clip'),'size',total(CASE WHEN trashed=0 AND coalesce(json_extract(data,'$.missing'),0)=0 THEN json_extract(data,'$.size') ELSE 0 END),'trash',total(CASE WHEN trashed>0 THEN json_extract(data,'$.size') ELSE 0 END)) FROM assets",[])?.remove(0);
                *cache = (token.clone(), totals);
            }
            cache.1.clone()
        };
        let edits = match last {
            Some(seq) => delta(&db, seq, from, summary)?,
            None => None,
        };
        let (assets, next) = if edits.is_some() {
            (
                vec![],
                if links {
                    json!({"token":token,"members":true})
                } else {
                    V::Null
                },
            )
        } else {
            asset_page(
                &db,
                &json!({"token":token,"summary":summary,"links":links}),
                if summary { 256 } else { PAGE_ROWS },
            )?
        };
        drop(db);
        let legacy = lock(&self.legacy).arr("rows").len();
        let mut jobs = self.jobs_list()?;
        let mut bytes = 0;
        let mut truncated = false;
        jobs.retain(|j| {
            let size = j.to_string().len();
            if bytes + size > PAGE_BYTES && !crate::task::underway(j.s("state")) {
                truncated = true;
                return false;
            }
            bytes += size;
            true
        });
        Ok(
            json!({"workspace":self.root,"id":self.key,"assets":assets,"token":token,"delta":edits,"next":next,"projects":projects,"jobs":jobs,"jobsTruncated":truncated,
            "legacy":legacy,"version":VERSION,"free":free(&self.root),"cache":cache,"issues":[],"totals":totals}),
        )
    }
}
