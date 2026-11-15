//! What SAM 3 found in one image: the regions pand recorded from the
//! segment stage, with what SAM 3 was asked to look for, so the loupe can
//! draw them over the picture and a person can check them by eye
//! (goodlux, 2026-11-15).
//!
//! pand keeps one `pan:RegionData` enrichment per image (`pan:regionData`),
//! holding a `pan:Region` per thing found (`pan:item`): a descriptor (the
//! noun that found it), a score, a box and an outline, all in the image's
//! own pixels.

use super::pand::{PAN, Pand, Row};
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
pub struct Region {
    pub id: String,
    /// The noun SAM 3 was given that found this region.
    pub label: String,
    pub score: Option<f64>,
    /// x0, y0, x1, y1 in image pixels.
    pub bbox: Option<[f64; 4]>,
    /// The outline, as points in image pixels.
    pub polygon: Vec<[f64; 2]>,
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Regions {
    pub id: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// False when pand holds no segment answer for this image yet.
    pub segmented: bool,
    pub model: Option<String>,
    pub produced: Option<String>,
    /// The nouns SAM 3 was asked to find, in the order they were asked.
    pub asked: Vec<String>,
    pub min_confidence: Option<f64>,
    /// Highest score first.
    pub regions: Vec<Region>,
}

const REGION_PREFIX: &str = "https://repolex.ai/pan/Region/";

pub async fn of(pand: &Pand, store: &str, id: &str) -> Result<Regions, String> {
    let img = format!("<https://repolex.ai/pan/Image/{id}>");
    let head = format!(
        "PREFIX pan: <{PAN}> SELECT ?w ?h ?model ?pd ?nouns ?minc WHERE {{ \
         OPTIONAL {{ {img} pan:width ?w }} OPTIONAL {{ {img} pan:height ?h }} \
         OPTIONAL {{ {img} pan:regionData ?e . OPTIONAL {{ ?e pan:model ?model }} OPTIONAL {{ ?e pan:producedDate ?pd }} \
         OPTIONAL {{ ?e pan:requestNouns ?nouns }} OPTIONAL {{ ?e pan:requestMinConfidence ?minc }} }} }}"
    );
    let items = format!(
        "PREFIX pan: <{PAN}> SELECT ?r ?d ?s ?b ?p WHERE {{ {img} pan:regionData ?e . ?e pan:item ?r . \
         OPTIONAL {{ ?r pan:descriptor ?d }} OPTIONAL {{ ?r pan:score ?s }} \
         OPTIONAL {{ ?r pan:bbox ?b }} OPTIONAL {{ ?r pan:polygon ?p }} }}"
    );
    let (head, items) = tokio::join!(
        pand.select(store, &["w", "h", "model", "pd", "nouns", "minc"], &head),
        pand.select(store, &["r", "d", "s", "b", "p"], &items),
    );
    Ok(assemble(id, head?, items?))
}

fn nums(s: &str) -> Vec<f64> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

pub fn assemble(id: &str, head: Vec<Row>, items: Vec<Row>) -> Regions {
    let mut out = Regions { id: id.to_string(), ..Default::default() };
    if let Some(h) = head.first() {
        let g = |k: usize| h.get(k).cloned().flatten();
        out.width = g(0).and_then(|x| x.parse().ok());
        out.height = g(1).and_then(|x| x.parse().ok());
        out.model = g(2);
        out.produced = g(3);
        out.asked = g(4).map(|n| n.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
        out.min_confidence = g(5).and_then(|x| x.parse().ok());
        out.segmented = out.model.is_some() || out.produced.is_some();
    }
    for r in items {
        let Some(rid) = r[0].as_deref() else { continue };
        out.segmented = true;
        let bbox = r[3].as_deref().map(nums).and_then(|v| <[f64; 4]>::try_from(v).ok());
        let polygon = r[4]
            .as_deref()
            .map(|p| p.split(';').filter_map(|pt| <[f64; 2]>::try_from(nums(pt)).ok()).collect())
            .unwrap_or_default();
        out.regions.push(Region {
            id: rid.strip_prefix(REGION_PREFIX).unwrap_or(rid).to_string(),
            label: r[1].clone().unwrap_or_default(),
            score: r[2].as_deref().and_then(|x| x.parse().ok()),
            bbox,
            polygon,
        });
    }
    out.regions.sort_by(|a, b| b.score.unwrap_or(0.0).total_cmp(&a.score.unwrap_or(0.0)).then_with(|| a.id.cmp(&b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(v: &[Option<&str>]) -> Row {
        v.iter().map(|x| x.map(String::from)).collect()
    }

    #[test]
    fn reads_regions_and_what_was_asked() {
        let head = vec![row(&[Some("1536"), Some("1536"), Some("sam3"), Some("2026-11-05T12:30:32-08:00"), Some("eye, hair,hand"), Some("0.4")])];
        let items = vec![
            row(&[Some("https://repolex.ai/pan/Region/a"), Some("hair"), Some("0.5"), Some("1,2,3,4"), Some("1,2;3,4;5,6")]),
            row(&[Some("https://repolex.ai/pan/Region/b"), Some("eye"), Some("0.9"), None, Some("bad;7,8")]),
        ];
        let r = assemble("x", head, items);
        assert!(r.segmented);
        assert_eq!(r.asked, ["eye", "hair", "hand"]);
        assert_eq!(r.min_confidence, Some(0.4));
        assert_eq!(r.regions[0].id, "b");
        assert_eq!(r.regions[0].polygon, [[7.0, 8.0]]);
        assert_eq!(r.regions[1].bbox, Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(r.regions[1].polygon.len(), 3);
    }

    #[test]
    fn an_image_not_yet_segmented_says_so() {
        let r = assemble("x", vec![row(&[Some("10"), Some("20"), None, None, None, None])], vec![]);
        assert!(!r.segmented);
        assert_eq!((r.width, r.height), (Some(10), Some(20)));
    }
}
