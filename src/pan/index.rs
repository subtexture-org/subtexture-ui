//! A store's index: every image, its date, its sets, its rating and flag.
//!
//! pand answers a whole-store listing in about two seconds per query on a
//! store of 200,000 images. That is fine once and far too slow per click, so
//! the Pan section asks once, keeps the answer in memory, and keeps a copy on disk so
//! the next start shows something at once. The copy is disposable: delete it
//! and the next start asks pand again. Ratings and flags are never decided
//! here; they live on the image in Pan.

use super::pand::{PAN, Pand, iri, local as local_id};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Flag values, Lightroom's three: picked (white flag), none, rejected
/// (black flag).
pub const PICK: i8 = 1;
pub const REJECT: i8 = -1;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Index {
    pub store: String,
    /// When pand was asked, RFC3339.
    pub built: String,
    /// Images in time order, oldest first.
    pub ids: Vec<String>,
    /// Unix seconds of when the image was made: `pan:mediaCreatedDate` (a
    /// capture or render time) where the file carried one, else
    /// `pan:createdDate` (when the Pan record was made, which every image has
    /// from ingest). The media date is preferred, never required: an image
    /// without one must still be listed (per goodlux).
    pub t: Vec<i64>,
    pub rating: Vec<u8>,
    pub flag: Vec<i8>,
    pub sets: Vec<SetInfo>,
    /// Image positions per set, in time order. Same order as `sets`.
    pub members: Vec<Vec<u32>>,
    /// Images with no readable date, left out of the listing.
    pub undated: usize,
    #[serde(skip)]
    pub pos: HashMap<String, u32>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SetInfo {
    pub id: String,
    pub count: usize,
    pub first: i64,
    pub last: i64,
}

impl Index {
    /// Ask pand for the three things the listing needs, all at once.
    pub async fn build(pand: &Pand, store: &str) -> Result<Index, String> {
        // Two plain queries joined here, not one OPTIONAL in SPARQL: on a large soul
        // the OPTIONAL took 15 s, each of these about 2 s.
        let dates = format!("PREFIX pan: <{PAN}> SELECT ?m ?d WHERE {{ ?m pan:createdDate ?d }}");
        let media = format!("PREFIX pan: <{PAN}> SELECT ?m ?d WHERE {{ ?m pan:mediaCreatedDate ?d }}");
        let sets = format!(
            "PREFIX pan: <{PAN}> SELECT ?m ?s WHERE {{ ?m pan:relatedToId ?s . \
             FILTER(STRSTARTS(STR(?s), \"{}\")) }}",
            iri(store, "ImageSet", "")
        );
        let marks = format!(
            "PREFIX pan: <{PAN}> SELECT ?m ?r ?p ?x WHERE {{ \
             {{ ?m pan:rating ?r }} UNION {{ ?m pan:isPicked ?p }} UNION {{ ?m pan:isRejected ?x }} }}"
        );
        let (dates, media, sets, marks) = tokio::join!(
            pand.select(store, &["m", "d"], &dates),
            pand.select(store, &["m", "d"], &media),
            pand.select(store, &["m", "s"], &sets),
            pand.select(store, &["m", "r", "p", "x"], &marks),
        );
        let built = chrono::Utc::now().to_rfc3339();
        Ok(Index::assemble(store, built, dates?, media?, sets?, marks?))
    }

    /// Ask pand for the listing of just these images: the same queries as
    /// `build`, held to the given ids, so a few new images cost a few rows
    /// and not the whole store. Their marks are not asked for here; the
    /// caller has them already from pand's changes list. Also returns the
    /// ids pand has no record date for yet (an image still being written),
    /// to ask about again later.
    pub async fn build_for(pand: &Pand, store: &str, ids: &[String]) -> Result<(Index, Vec<String>), String> {
        let mut dates = Vec::new();
        let mut media = Vec::new();
        let mut sets = Vec::new();
        for chunk in ids.chunks(500) {
            let values: String = chunk.iter().map(|id| format!("<{}> ", iri(store, "Image", id))).collect();
            let q_dates =
                format!("PREFIX pan: <{PAN}> SELECT ?m ?d WHERE {{ VALUES ?m {{ {values}}} ?m pan:createdDate ?d }}");
            let q_media =
                format!("PREFIX pan: <{PAN}> SELECT ?m ?d WHERE {{ VALUES ?m {{ {values}}} ?m pan:mediaCreatedDate ?d }}");
            let q_sets = format!(
                "PREFIX pan: <{PAN}> SELECT ?m ?s WHERE {{ VALUES ?m {{ {values}}} ?m pan:relatedToId ?s . \
                 FILTER(STRSTARTS(STR(?s), \"{}\")) }}",
                iri(store, "ImageSet", "")
            );
            let (d, m, s) = tokio::join!(
                pand.select(store, &["m", "d"], &q_dates),
                pand.select(store, &["m", "d"], &q_media),
                pand.select(store, &["m", "s"], &q_sets),
            );
            dates.extend(d?);
            media.extend(m?);
            sets.extend(s?);
        }
        let dated: std::collections::HashSet<&str> =
            dates.iter().filter_map(|r| r[0].as_deref().and_then(|m| local_id(m, "Image"))).collect();
        let missing = ids.iter().filter(|id| !dated.contains(id.as_str())).cloned().collect();
        Ok((Index::assemble(store, chrono::Utc::now().to_rfc3339(), dates, media, sets, Vec::new()), missing))
    }

    /// Lay the images of `fresh` (an index of images this one has not seen)
    /// into this one, keeping time order, every set's members, and the marks
    /// both carry. An image already here is left as it is.
    pub fn add(&mut self, fresh: Index) {
        enum From {
            Old(usize),
            New(usize),
        }
        let mut rows: Vec<(i64, String, From)> = Vec::with_capacity(self.ids.len() + fresh.ids.len());
        for (p, id) in fresh.ids.iter().enumerate() {
            if !self.pos.contains_key(id) {
                rows.push((fresh.t[p], id.clone(), From::New(p)));
            }
        }
        if rows.is_empty() {
            self.undated += fresh.undated;
            return;
        }
        for (p, id) in self.ids.drain(..).enumerate() {
            rows.push((self.t[p], id, From::Old(p)));
        }
        // The same order `assemble` gives, so a later full build lists the
        // store exactly as this does.
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut old_at = vec![0u32; self.t.len()];
        let mut new_at = vec![u32::MAX; fresh.ids.len()];
        let n = rows.len();
        let (mut t, mut rating, mut flag) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for (i, (time, id, from)) in rows.into_iter().enumerate() {
            match from {
                From::Old(p) => {
                    old_at[p] = i as u32;
                    rating.push(self.rating[p]);
                    flag.push(self.flag[p]);
                }
                From::New(p) => {
                    new_at[p] = i as u32;
                    rating.push(fresh.rating[p]);
                    flag.push(fresh.flag[p]);
                }
            }
            t.push(time);
            self.ids.push(id);
        }
        self.t = t;
        self.rating = rating;
        self.flag = flag;
        self.undated += fresh.undated;
        self.reindex();

        // Old positions map to new ones in the same order, so every remapped
        // member list stays in time order; set_members sorts anyway.
        let mut by_set: HashMap<String, Vec<u32>> = HashMap::new();
        for (info, m) in self.sets.drain(..).zip(self.members.drain(..)) {
            by_set.insert(info.id, m.into_iter().map(|p| old_at[p as usize]).collect());
        }
        for (info, m) in fresh.sets.into_iter().zip(fresh.members) {
            let add = m.into_iter().map(|p| new_at[p as usize]).filter(|&p| p != u32::MAX);
            by_set.entry(info.id).or_default().extend(add);
        }
        self.set_members(by_set);
    }

    /// Fill `sets` and `members` from each set's member positions, newest
    /// set first.
    fn set_members(&mut self, by_set: HashMap<String, Vec<u32>>) {
        let mut sets: Vec<(SetInfo, Vec<u32>)> = by_set
            .into_iter()
            .filter(|(_, m)| !m.is_empty())
            .map(|(id, mut m)| {
                m.sort_unstable();
                m.dedup();
                let info = SetInfo {
                    id,
                    count: m.len(),
                    first: self.t[m[0] as usize],
                    last: self.t[*m.last().unwrap() as usize],
                };
                (info, m)
            })
            .collect();
        // Newest set first: the one you just made is the one you want.
        sets.sort_by(|a, b| b.0.first.cmp(&a.0.first).then_with(|| a.0.id.cmp(&b.0.id)));
        for (info, m) in sets {
            self.sets.push(info);
            self.members.push(m);
        }
    }

    pub fn assemble(
        store: &str,
        built: String,
        dates: Vec<super::pand::Row>,
        media: Vec<super::pand::Row>,
        sets: Vec<super::pand::Row>,
        marks: Vec<super::pand::Row>,
    ) -> Index {
        let local = |iri: &str, class: &str| local_id(iri, class).map(String::from);
        let parse = |d: &str| chrono::DateTime::parse_from_rfc3339(d).ok().map(|t| t.timestamp());
        let mut made: HashMap<String, i64> = HashMap::with_capacity(media.len());
        for r in media {
            let (Some(m), Some(d)) = (&r[0], &r[1]) else { continue };
            if let (Some(id), Some(t)) = (local(m, "Image"), parse(d)) {
                made.insert(id, t);
            }
        }
        let mut rows: Vec<(i64, String)> = Vec::with_capacity(dates.len());
        let mut undated = 0;
        for r in dates {
            let (Some(m), Some(d)) = (&r[0], &r[1]) else { continue };
            let Some(id) = local(m, "Image") else { continue };
            match made.get(&id).copied().or_else(|| parse(d)) {
                Some(t) => rows.push((t, id)),
                None => undated += 1,
            }
        }
        // Time order; the id breaks ties so two builds of the same store
        // always list it the same way.
        rows.sort();
        rows.dedup_by(|a, b| a.1 == b.1);
        let n = rows.len();
        let mut ix = Index {
            store: store.to_string(),
            built,
            ids: Vec::with_capacity(n),
            t: Vec::with_capacity(n),
            rating: vec![0; n],
            flag: vec![0; n],
            undated,
            ..Default::default()
        };
        for (t, id) in rows {
            ix.t.push(t);
            ix.ids.push(id);
        }
        ix.reindex();

        for r in marks {
            let Some(id) = r[0].as_deref().and_then(|m| local(m, "Image")) else { continue };
            let Some(&p) = ix.pos.get(&id) else { continue };
            let p = p as usize;
            if let Some(v) = r[1].as_deref().and_then(|v| v.parse::<u8>().ok()) {
                ix.rating[p] = v.min(5);
            }
            if r[2].as_deref() == Some("true") {
                ix.flag[p] = PICK;
            }
            // A reject wins over a pick if an image somehow carries both: the
            // safer reading of a contradiction is "someone did not want it".
            if r[3].as_deref() == Some("true") {
                ix.flag[p] = REJECT;
            }
        }

        let mut by_set: HashMap<String, Vec<u32>> = HashMap::new();
        for r in sets {
            let (Some(m), Some(s)) = (&r[0], &r[1]) else { continue };
            let (Some(id), Some(set)) = (local(m, "Image"), local(s, "ImageSet")) else { continue };
            if let Some(&p) = ix.pos.get(&id) {
                by_set.entry(set).or_default().push(p);
            }
        }
        ix.set_members(by_set);
        ix
    }

    pub fn reindex(&mut self) {
        self.pos = self.ids.iter().enumerate().map(|(i, id)| (id.clone(), i as u32)).collect();
    }

    pub fn set_position(&self, set: &str) -> Option<usize> {
        self.sets.iter().position(|s| s.id == set)
    }

    /// The sets an image belongs to, newest set first. Members are kept in
    /// time order, which is position order, so each set is a binary search.
    pub fn sets_of(&self, id: &str) -> Vec<&SetInfo> {
        let Some(&p) = self.pos.get(id) else { return Vec::new() };
        self.sets.iter().zip(&self.members).filter(|(_, m)| m.binary_search(&p).is_ok()).map(|(s, _)| s).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(v: &[Option<&str>]) -> super::super::pand::Row {
        v.iter().map(|x| x.map(String::from)).collect()
    }
    fn img(id: &str) -> String {
        iri("o/s", "Image", id)
    }

    #[test]
    fn assembles_time_order_sets_and_marks() {
        let (a, b, c) = (img("a"), img("b"), img("c"));
        let dates = vec![
            row(&[Some(&c), Some("2026-09-03T10:00:00-07:00")]),
            row(&[Some(&a), Some("2026-09-01T10:00:00-07:00")]),
            row(&[Some(&b), Some("2026-09-02T10:00:00-07:00")]),
            row(&[Some(&img("d")), Some("not a date")]),
        ];
        let s1 = iri("o/s", "ImageSet", "one");
        let s2 = iri("o/s", "ImageSet", "two");
        let sets = vec![
            row(&[Some(&c), Some(&s1)]),
            row(&[Some(&a), Some(&s1)]),
            row(&[Some(&b), Some(&s2)]),
            row(&[Some(&img("ghost")), Some(&s2)]),
        ];
        let marks = vec![
            row(&[Some(&a), Some("4"), None, None]),
            row(&[Some(&b), None, Some("true"), None]),
            row(&[Some(&c), None, Some("true"), None]),
            row(&[Some(&c), None, None, Some("true")]),
        ];
        let ix = Index::assemble("s", "now".into(), dates, vec![], sets, marks);
        assert_eq!(ix.ids, ["a", "b", "c"]);
        assert_eq!(ix.undated, 1);
        assert_eq!(ix.rating, [4, 0, 0]);
        assert_eq!(ix.flag, [0, PICK, REJECT]);
        // Newest set first; members in time order; the ghost is not a member.
        assert_eq!(ix.sets.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["two", "one"]);
        assert_eq!(ix.members[1], [0, 2]);
        assert_eq!(ix.members[0], [1]);
        assert_eq!(ix.sets[0].count, 1);
        let ids = |v: Vec<&SetInfo>| v.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(ix.sets_of("c")), ["one"]);
        assert_eq!(ids(ix.sets_of("b")), ["two"]);
        assert!(ix.sets_of("ghost").is_empty());
    }

    #[test]
    fn media_date_orders_but_is_never_required() {
        // a and b were made long before Pan saw them; c has no media date
        // at all and must still be listed, at its record date.
        let (a, b, c) = (img("a"), img("b"), img("c"));
        let dates = vec![
            row(&[Some(&a), Some("2026-09-24T18:00:00-07:00")]),
            row(&[Some(&b), Some("2026-09-24T18:00:00-07:00")]),
            row(&[Some(&c), Some("2026-06-01T10:00:00-07:00")]),
        ];
        let media = vec![
            row(&[Some(&b), Some("2026-05-01T10:00:00-07:00")]),
            row(&[Some(&a), Some("2026-07-01T10:00:00-07:00")]),
            row(&[Some(&img("ghost")), Some("2026-01-01T10:00:00-07:00")]),
        ];
        let ix = Index::assemble("s", "now".into(), dates, media, vec![], vec![]);
        assert_eq!(ix.ids, ["b", "c", "a"]);
        assert_eq!(ix.undated, 0);
    }
    #[test]
    fn adding_new_images_matches_a_full_build() {
        let (a, b, c, d) = (img("a"), img("b"), img("c"), img("d"));
        let s1 = iri("o/s", "ImageSet", "one");
        let s2 = iri("o/s", "ImageSet", "two");
        let day = |n: u8| format!("2026-09-{n:02}T10:00:00-07:00");
        let date = |m: &str, n: u8| row(&[Some(m), Some(&day(n))]);
        // The whole store as one build would see it: d's media date puts it
        // between a and b, though it arrived last.
        let all_dates = vec![date(&a, 1), date(&b, 3), date(&c, 5), date(&d, 9)];
        let all_media = vec![date(&d, 2)];
        let all_sets = vec![
            row(&[Some(&a), Some(&s1)]),
            row(&[Some(&b), Some(&s1)]),
            row(&[Some(&d), Some(&s1)]),
            row(&[Some(&c), Some(&s2)]),
        ];
        let whole = Index::assemble("s", "now".into(), all_dates, all_media, all_sets, vec![]);

        // The same store, built before c and d arrived, then given them.
        let mut ix = Index::assemble(
            "s",
            "now".into(),
            vec![date(&a, 1), date(&b, 3)],
            vec![],
            vec![row(&[Some(&a), Some(&s1)]), row(&[Some(&b), Some(&s1)])],
            vec![row(&[Some(&b), Some("3"), None, None])],
        );
        let mut fresh = Index::assemble(
            "s",
            "now".into(),
            vec![date(&c, 5), date(&d, 9), date(&a, 1)],
            vec![date(&d, 2)],
            vec![row(&[Some(&d), Some(&s1)]), row(&[Some(&c), Some(&s2)])],
            vec![],
        );
        fresh.rating[fresh.pos["c"] as usize] = 5;
        ix.add(fresh);

        assert_eq!(ix.ids, whole.ids);
        assert_eq!(ix.t, whole.t);
        assert_eq!(ix.sets.iter().map(|s| (&s.id, s.count)).collect::<Vec<_>>(),
                   whole.sets.iter().map(|s| (&s.id, s.count)).collect::<Vec<_>>());
        assert_eq!(ix.members, whole.members);
        // Marks travel with their image, old and new; a is not doubled.
        assert_eq!(ix.ids, ["a", "d", "b", "c"]);
        assert_eq!(ix.rating, [0, 0, 3, 5]);
        assert_eq!(ix.pos["c"], 3);
    }
}
