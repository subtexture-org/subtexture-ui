//! A store's videos and video sets, asked of pand on every call.
//!
//! Unlike images there is no index to keep: a store holds tens of videos,
//! and pand answers for all of them in milliseconds. The Pan section only
//! shows them, so a viewer can see a clip is in Pan, where it sits and what
//! it was made from (goodlux, 2026-11-12). Watching, ordering and remixing
//! belong to a video app of their own.

use super::pand::{PAN, Pand};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

pub const VIDEO_PREFIX: &str = "https://repolex.ai/pan/Video/";
pub const VIDEOSET_PREFIX: &str = "https://repolex.ai/pan/VideoSet/";
const STILL_PREFIX: &str = "https://repolex.ai/pan/Image/";

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Video {
    pub id: String,
    /// Unix seconds of when it was made: the media date where the file
    /// carried one, else when Pan's record was made. As for images.
    pub t: i64,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The video sets holding it.
    pub sets: Vec<String>,
    /// The images it is linked to; for an image-to-video clip, its start still.
    pub stills: Vec<String>,
    /// Stars 0 to 5 and flag (1 picked, 0 none, -1 rejected), as for images.
    pub rating: u8,
    pub flag: i8,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct VideoSet {
    pub id: String,
    pub description: Option<String>,
    pub count: usize,
    /// Unix seconds of its oldest and newest clip; for an empty set, when
    /// the set was made. The rail files a set under the day of `first`, as
    /// it does an image set.
    pub first: i64,
    pub last: i64,
}

#[derive(Serialize)]
pub struct Videos {
    pub store: String,
    /// Newest first.
    pub videos: Vec<Video>,
    /// Newest first.
    pub sets: Vec<VideoSet>,
}

pub async fn list(pand: &Pand, store: &str) -> Result<Videos, String> {
    let q = format!(
        "PREFIX pan: <{PAN}> SELECT ?v ?c ?m ?dur ?w ?h ?r WHERE {{ ?v a pan:Video ; pan:createdDate ?c . \
         OPTIONAL {{ ?v pan:mediaCreatedDate ?m }} OPTIONAL {{ ?v pan:duration ?dur }} \
         OPTIONAL {{ ?v pan:width ?w }} OPTIONAL {{ ?v pan:height ?h }} OPTIONAL {{ ?v pan:relatedToId ?r }} }}"
    );
    // Marks in a query of their own, as for images: in the one above they
    // would multiply its rows by every set and still a clip is linked to.
    let marks = format!(
        "PREFIX pan: <{PAN}> SELECT ?v ?r ?p ?x WHERE {{ ?v a pan:Video . \
         {{ ?v pan:rating ?r }} UNION {{ ?v pan:isPicked ?p }} UNION {{ ?v pan:isRejected ?x }} }}"
    );
    let sets_path = format!("/stores/{store}/videosets");
    let (rows, marks, sets) = tokio::join!(
        pand.select(store, &["v", "c", "m", "dur", "w", "h", "r"], &q),
        pand.select(store, &["v", "r", "p", "x"], &marks),
        pand.get(&sets_path),
    );
    Ok(assemble(store, rows?, marks?, &sets?))
}

pub fn assemble(store: &str, rows: Vec<super::pand::Row>, marks: Vec<super::pand::Row>, sets: &Value) -> Videos {
    let parse = |d: &str| chrono::DateTime::parse_from_rfc3339(d).ok().map(|t| t.timestamp());
    let mut by_id: HashMap<String, Video> = HashMap::new();
    for r in rows {
        let Some(id) = r[0].as_deref().and_then(|v| v.strip_prefix(VIDEO_PREFIX)) else { continue };
        let v = by_id.entry(id.to_string()).or_insert_with(|| Video { id: id.to_string(), ..Default::default() });
        let made = r[2].as_deref().and_then(parse).or_else(|| r[1].as_deref().and_then(parse));
        if let Some(t) = made {
            v.t = t;
        }
        v.duration = v.duration.or_else(|| r[3].as_deref().and_then(|x| x.parse().ok()));
        v.width = v.width.or_else(|| r[4].as_deref().and_then(|x| x.parse().ok()));
        v.height = v.height.or_else(|| r[5].as_deref().and_then(|x| x.parse().ok()));
        if let Some(rel) = r[6].as_deref() {
            let (list, local) = if let Some(s) = rel.strip_prefix(VIDEOSET_PREFIX) {
                (&mut v.sets, s)
            } else if let Some(s) = rel.strip_prefix(STILL_PREFIX) {
                (&mut v.stills, s)
            } else {
                continue;
            };
            if !list.iter().any(|x| x == local) {
                list.push(local.to_string());
            }
        }
    }
    for r in marks {
        let Some(v) = r[0].as_deref().and_then(|v| v.strip_prefix(VIDEO_PREFIX)).and_then(|id| by_id.get_mut(id)) else { continue };
        if let Some(n) = r[1].as_deref().and_then(|x| x.parse::<u8>().ok()) {
            v.rating = n.min(5);
        }
        if r[2].as_deref() == Some("true") && v.flag == 0 {
            v.flag = 1;
        }
        // A reject wins over a pick, as for images.
        if r[3].as_deref() == Some("true") {
            v.flag = -1;
        }
    }
    let mut videos: Vec<Video> = by_id.into_values().collect();
    videos.sort_by(|a, b| b.t.cmp(&a.t).then_with(|| a.id.cmp(&b.id)));

    // Every set pand lists, even an empty one: an empty set is still a fact
    // about the store, and hiding it would look like a lost set.
    let mut out: Vec<VideoSet> = sets
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let id = s.get("iri")?.as_str()?.strip_prefix(VIDEOSET_PREFIX)?.to_string();
                    let description = s.get("description").and_then(Value::as_str).map(String::from);
                    let created = s.get("created_date").and_then(Value::as_str).and_then(parse).unwrap_or(0);
                    Some(VideoSet { id, description, count: 0, first: created, last: created })
                })
                .collect()
        })
        .unwrap_or_default();
    for s in &mut out {
        let ts: Vec<i64> = videos.iter().filter(|v| v.sets.contains(&s.id)).map(|v| v.t).collect();
        s.count = ts.len();
        if let (Some(&lo), Some(&hi)) = (ts.iter().min(), ts.iter().max()) {
            s.first = lo;
            s.last = hi;
        }
    }
    out.sort_by(|a, b| b.first.cmp(&a.first).then_with(|| a.id.cmp(&b.id)));
    Videos { store: store.to_string(), videos, sets: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(v: &[Option<&str>]) -> super::super::pand::Row {
        v.iter().map(|x| x.map(String::from)).collect()
    }

    #[test]
    fn groups_rows_into_videos_with_their_sets_and_stills() {
        let a = format!("{VIDEO_PREFIX}a");
        let b = format!("{VIDEO_PREFIX}b");
        let set = format!("{VIDEOSET_PREFIX}film");
        let still = format!("{STILL_PREFIX}s1");
        let rows = vec![
            row(&[Some(&a), Some("2026-11-12T06:00:00-08:00"), Some("2026-11-11T23:00:00-08:00"), Some("12.042"), Some("1280"), Some("1728"), Some(&set)]),
            row(&[Some(&a), Some("2026-11-12T06:00:00-08:00"), Some("2026-11-11T23:00:00-08:00"), Some("12.042"), Some("1280"), Some("1728"), Some(&still)]),
            // No media date: listed at its record date, not dropped.
            row(&[Some(&b), Some("2026-11-12T07:00:00-08:00"), None, None, None, None, None]),
        ];
        let sets = json!([
            {"iri": set, "description": "a film", "created_date": "2026-11-12T04:00:00-08:00"},
            {"iri": format!("{VIDEOSET_PREFIX}empty"), "created_date": "2026-11-01T04:00:00-08:00"}
        ]);
        let marks = vec![row(&[Some(&format!("{VIDEO_PREFIX}a")), Some("4"), None, None]), row(&[Some(&format!("{VIDEO_PREFIX}a")), None, Some("true"), None])];
        let v = assemble("s", rows, marks, &sets);
        assert_eq!(v.videos.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        let a = &v.videos[1];
        assert_eq!(a.sets, ["film"]);
        assert_eq!(a.stills, ["s1"]);
        assert_eq!(a.duration, Some(12.042));
        assert_eq!(a.width, Some(1280));
        assert_eq!((a.rating, a.flag), (4, 1));
        assert_eq!((v.videos[0].rating, v.videos[0].flag), (0, 0));
        assert_eq!(v.sets.len(), 2);
        assert_eq!(v.sets[0].id, "film");
        assert_eq!(v.sets[0].count, 1);
        assert_eq!(v.sets[1].count, 0);
    }
}
