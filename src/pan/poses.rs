//! The people the pose stage found in one image, as their keypoints, so the
//! loupe can draw each skeleton over the person it was read from (goodlux,
//! 2026-11-17).
//!
//! pand keeps one pose enrichment per image (`pan:poseData`), holding a
//! `pan:Pose` per person (`pan:item`): `pan:keypoints` is "x,y,score;…" in
//! the image's own pixels, in the model's fixed order (RTMW's 133: body,
//! feet, face, hands).

use super::pand::{PAN, Pand, Row};
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    /// x, y, score per keypoint, in the model's order.
    pub points: Vec<[f64; 3]>,
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Poses {
    pub id: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// False when pand holds no pose answer for this image yet.
    pub posed: bool,
    pub model: Option<String>,
    pub people: Vec<Person>,
}

const POSE_PREFIX: &str = "https://repolex.ai/pan/Pose/";

pub async fn of(pand: &Pand, store: &str, id: &str) -> Result<Poses, String> {
    let img = format!("<https://repolex.ai/pan/Image/{id}>");
    let head = format!(
        "PREFIX pan: <{PAN}> SELECT ?w ?h ?model WHERE {{ \
         OPTIONAL {{ {img} pan:width ?w }} OPTIONAL {{ {img} pan:height ?h }} \
         OPTIONAL {{ {img} pan:poseData ?e . OPTIONAL {{ ?e pan:model ?model }} }} }}"
    );
    let items = format!(
        "PREFIX pan: <{PAN}> SELECT ?p ?k WHERE {{ {img} pan:poseData ?e . ?e pan:item ?p . ?p pan:keypoints ?k }}"
    );
    let (head, items) = tokio::join!(pand.select(store, &["w", "h", "model"], &head), pand.select(store, &["p", "k"], &items),);
    Ok(assemble(id, head?, items?))
}

pub fn assemble(id: &str, head: Vec<Row>, items: Vec<Row>) -> Poses {
    let mut out = Poses { id: id.to_string(), ..Default::default() };
    if let Some(h) = head.first() {
        let g = |k: usize| h.get(k).cloned().flatten();
        out.width = g(0).and_then(|x| x.parse().ok());
        out.height = g(1).and_then(|x| x.parse().ok());
        out.model = g(2);
        out.posed = out.model.is_some();
    }
    for r in items {
        let (Some(pid), Some(k)) = (r[0].as_deref(), r[1].as_deref()) else { continue };
        out.posed = true;
        // A point that does not read as three numbers keeps its place as a
        // zero-score point: the order is what says which joint it is.
        let points: Vec<[f64; 3]> = k
            .split(';')
            .filter(|p| !p.trim().is_empty())
            .map(|p| {
                let v: Vec<f64> = p.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                <[f64; 3]>::try_from(v).unwrap_or([0.0, 0.0, 0.0])
            })
            .collect();
        out.people.push(Person { id: pid.strip_prefix(POSE_PREFIX).unwrap_or(pid).to_string(), points });
    }
    out.people.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(v: &[Option<&str>]) -> Row {
        v.iter().map(|x| x.map(String::from)).collect()
    }

    #[test]
    fn reads_people_and_keeps_joint_order() {
        let head = vec![row(&[Some("1536"), Some("1024"), Some("rtmw-x-l")])];
        let items = vec![row(&[Some("https://repolex.ai/pan/Pose/a"), Some("1,2,3;bad;4.5,5,6;")])];
        let r = assemble("x", head, items);
        assert!(r.posed);
        assert_eq!((r.width, r.height), (Some(1536), Some(1024)));
        assert_eq!(r.people[0].id, "a");
        assert_eq!(r.people[0].points, [[1.0, 2.0, 3.0], [0.0, 0.0, 0.0], [4.5, 5.0, 6.0]]);
    }

    #[test]
    fn no_pose_answer_is_not_an_empty_one() {
        let r = assemble("x", vec![row(&[Some("10"), Some("10"), None])], vec![]);
        assert!(!r.posed);
        assert!(r.people.is_empty());
    }
}
