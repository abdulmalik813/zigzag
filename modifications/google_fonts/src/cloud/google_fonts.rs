//! Google Fonts' families, categories, weights, styles and axes, read from
//! Google Fonts' public metadata and bundled with ZigZag. The font files
//! themselves download on demand from Google Fonts (see [`fetch_family`]),
//! so the list works offline and the app stays small.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::Value;

use crate::tr;

const CATALOGUE_JSON: &str = include_str!("google-fonts.json");

/// One weight and style of a family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Face {
    pub weight: u16,
    pub italic: bool,
}

/// One variation axis of a family.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    pub tag: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

/// One family in Google Fonts.
#[derive(Clone, Debug, PartialEq)]
pub struct GoogleFont {
    pub family: String,
    /// serif, sans-serif, display, handwriting or monospace.
    pub category: String,
    pub faces: Vec<Face>,
    pub axes: Vec<Axis>,
    pub subsets: Vec<String>,
    pub designers: Vec<String>,
    pub popularity: Option<u64>,
    pub date_added: Option<String>,
}

impl GoogleFont {
    /// The distinct weights in ascending order.
    pub fn weights(&self) -> Vec<u16> {
        let mut out: Vec<u16> = self.faces.iter().map(|f| f.weight).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn has_italic(&self) -> bool {
        self.faces.iter().any(|f| f.italic)
    }

    pub fn weight_range(&self) -> (u16, u16) {
        let weights = self.weights();
        match (weights.first(), weights.last()) {
            (Some(lo), Some(hi)) => (*lo, *hi),
            _ => (400, 400),
        }
    }

    /// The folder name in the cache.
    pub fn slug(&self) -> String {
        self.family
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .trim_matches('-')
            .to_string()
    }

    /// The weight list as people read it: 400; or 100–900.
    pub fn weights_text(&self) -> String {
        let weights = self.weights();
        if weights.is_empty() {
            return "400".into();
        }
        if weights.len() == 1 {
            return weights[0].to_string();
        }
        let contiguous = weights.windows(2).all(|w| w[1] == w[0].saturating_add(100));
        if contiguous {
            format!("{}–{}", weights[0], weights[weights.len() - 1])
        } else {
            weights
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    }
}

fn parse_face_key(key: &str) -> Option<Face> {
    let (digits, italic) = match key.strip_suffix('i') {
        Some(weight) => (weight, true),
        None => (key, false),
    };
    Some(Face {
        weight: digits.parse().ok()?,
        italic,
    })
}

fn parse_catalogue(v: &Value) -> Vec<GoogleFont> {
    let strings = |v: &Value, key: &str| -> Vec<String> {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let Some(list) = v["fonts"].as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|f| {
            let family = f["family"].as_str()?.trim().to_string();
            if family.is_empty() {
                return None;
            }
            let mut faces: Vec<Face> = f["faces"]
                .as_array()?
                .iter()
                .filter_map(|x| parse_face_key(x.as_str()?))
                // (A few variable families list a "1" weight key from the
                // axis minimum; it isn't a text weight people pick.)
                .filter(|face| face.weight >= 100)
                .collect();
            if faces.is_empty() {
                return None;
            }
            faces.sort_by_key(|f| (f.weight, f.italic));
            faces.dedup();
            let axes = f["axes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            let x = x.as_array()?;
                            Some(Axis {
                                tag: x.first()?.as_str()?.to_string(),
                                min: x.get(1)?.as_f64()?,
                                max: x.get(2)?.as_f64()?,
                                default: x.get(3)?.as_f64()?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(GoogleFont {
                family,
                category: f["category"].as_str().unwrap_or("").to_string(),
                faces,
                axes,
                subsets: strings(f, "subsets"),
                designers: strings(f, "designers"),
                popularity: f["popularity"].as_u64(),
                date_added: f["dateAdded"].as_str().map(String::from),
            })
        })
        .collect()
}

/// Every Google Fonts family, sorted by name.
pub fn all() -> &'static [GoogleFont] {
    static ALL: OnceLock<Vec<GoogleFont>> = OnceLock::new();
    ALL.get_or_init(|| {
        let v: Value = serde_json::from_str(CATALOGUE_JSON).unwrap_or(Value::Null);
        let mut fonts = parse_catalogue(&v);
        fonts.sort_by_key(|f| f.family.to_lowercase());
        fonts
    })
}

pub fn find(family: &str) -> Option<&'static GoogleFont> {
    all()
        .iter()
        .find(|f| f.family.eq_ignore_ascii_case(family.trim()))
}

/// Every face of a family: all its weights, upright and italic. Each face
/// is kept as its own TTF file, so lettering can choose any weight.
pub fn files_to_fetch(f: &GoogleFont) -> Vec<Face> {
    let mut out: Vec<Face> = Vec::new();
    for italic in [false, true] {
        let mut of: Vec<Face> = f
            .faces
            .iter()
            .copied()
            .filter(|face| face.italic == italic)
            .collect();
        of.sort_by_key(|face| face.weight);
        for face in of {
            if !out.contains(&face) {
                out.push(face);
            }
        }
    }
    out
}

/// Google Fonts' CSS address for the files lettering needs, asking for TTF
/// files (Google returns them to clients that don't ask for WOFF2).
pub fn css_url(f: &GoogleFont) -> String {
    let axes: Vec<String> = files_to_fetch(f)
        .iter()
        .map(|face| {
            format!(
                "{},{}",
                u8::from(face.italic),
                face.weight
            )
        })
        .collect();
    format!(
        "https://fonts.googleapis.com/css2?family={}:ital,wght@{}",
        super::encode(&f.family),
        axes.join(";")
    )
}

/// One font face named in a CSS answer.
#[derive(Clone, Debug, PartialEq)]
pub struct CssFace {
    pub weight: u16,
    pub italic: bool,
    pub url: String,
}

/// Read Google Fonts' CSS answer: each `@font-face`'s style, weight and TTF
/// address. Entries without a Google HTTPS address are left out.
pub fn parse_css(css: &str) -> Vec<CssFace> {
    let mut out = Vec::new();
    for block in css.split("@font-face").skip(1) {
        let body = block.split('}').next().unwrap_or(block);
        let mut weight = 400u16;
        let mut italic = false;
        let mut url = None;
        for line in body.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix("font-weight:") {
                let v = v.trim().trim_end_matches(';').trim();
                if let Some(w) = v.split_whitespace().next().and_then(|w| w.parse().ok()) {
                    weight = w;
                }
            } else if let Some(v) = line.strip_prefix("font-style:") {
                let v = v.trim().trim_end_matches(';').trim();
                italic = v == "italic" || v == "oblique";
            } else if let Some(rest) = line.strip_prefix("src:") {
                if let Some(start) = rest.find("url(") {
                    let after = &rest[start + 4..];
                    if let Some(end) = after.find(')') {
                        let u = after[..end].trim().trim_matches(['"', '\'']);
                        if u.starts_with("https://fonts.gstatic.com/") {
                            url = Some(u.to_string());
                        }
                    }
                }
            }
        }
        if let Some(url) = url {
            out.push(CssFace { weight, italic, url });
        }
    }
    out
}

fn face_file(face: Face) -> String {
    format!("{}{}.ttf", face.weight, if face.italic { "i" } else { "" })
}

fn valid_font(bytes: &[u8], family: &str) -> bool {
    let mut db = usvg::fontdb::Database::new();
    db.load_font_data(bytes.to_vec());
    db.faces()
        .any(|f| f.families.iter().any(|(name, _)| name.eq_ignore_ascii_case(family)))
}

/// Download a Google family's files into `dir` and return their paths.
/// Already-downloaded files are reused. Every file is checked to be a font
/// of the family before it takes its place.
pub fn fetch_family(
    dir: &Path,
    f: &GoogleFont,
    get: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<Vec<PathBuf>, String> {
    fetch_family_with(dir, f, get, |_| {})
}

/// Like [`fetch_family`], calling `on_file` as each new file is saved so
/// callers can make faces usable for previews while the rest download.
/// The common upright weights are fetched first.
pub fn fetch_family_with(
    dir: &Path,
    f: &GoogleFont,
    get: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    mut on_file: impl FnMut(&Path),
) -> Result<Vec<PathBuf>, String> {
    let wanted = files_to_fetch(f);
    if wanted.is_empty() {
        return Err(tr!("Google Fonts has no files for {font}", font = f.family));
    }
    let folder = dir.join("google").join(f.slug());
    let mut missing: Vec<Face> = wanted
        .iter()
        .copied()
        .filter(|face| !folder.join(face_file(*face)).is_file())
        .collect();
    missing.sort_by_key(|face| {
        let rank = match (face.italic, face.weight) {
            (false, 400) => 0,
            (false, 700) => 1,
            (true, 400) => 2,
            (true, 700) => 3,
            (false, _) => 4,
            (true, _) => 5,
        };
        (rank, face.italic, face.weight.abs_diff(400))
    });
    if !missing.is_empty() {
        let css = get(&css_url(f))?;
        let offered = parse_css(&String::from_utf8_lossy(&css));
        if offered.is_empty() {
            return Err(tr!(
                "Google Fonts didn't offer {font} in a usable format",
                font = f.family
            ));
        }
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for face in missing {
            let Some(found) = offered
                .iter()
                .find(|o| o.weight == face.weight && o.italic == face.italic)
            else {
                // (Google's metadata can list a face its CSS doesn't offer:
                // keep what it does offer rather than lose the family.)
                continue;
            };
            let bytes = get(&found.url)?;
            if !valid_font(&bytes, &f.family) {
                return Err(tr!(
                    "The download of {font} wasn't a {font} font file",
                    font = f.family
                ));
            }
            let path = folder.join(face_file(face));
            let part = path.with_extension("part");
            std::fs::write(&part, &bytes).map_err(|e| e.to_string())?;
            std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
            on_file(&path);
        }
    }
    let files: Vec<PathBuf> = wanted
        .iter()
        .map(|face| folder.join(face_file(*face)))
        .filter(|path| path.is_file())
        .collect();
    if files.is_empty() {
        return Err(tr!(
            "Google Fonts didn't offer {font} in a usable format",
            font = f.family
        ));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_whole_google_fonts_list_is_bundled_with_weights_and_categories() {
        let all = all();
        assert!(all.len() > 1900, "{} families", all.len());
        assert!(all.windows(2).all(|w| w[0].family.to_lowercase() <= w[1].family.to_lowercase()));
        let roboto = find("Roboto").expect("Roboto");
        assert_eq!(roboto.category, "sans-serif");
        assert_eq!(roboto.weight_range(), (100, 900));
        assert!(roboto.has_italic());
        assert!(roboto.weights().contains(&400) && roboto.weights().contains(&700));
        let playfair = find("Playfair Display").expect("Playfair Display");
        assert_eq!(playfair.category, "serif");
        assert!(playfair.axes.iter().any(|a| a.tag == "wght" && a.min == 400.0 && a.max == 900.0));
        assert!(find("ABeeZee").is_some());
        assert!(find("No Such Google Font").is_none());
        let hepta = find("Hepta Slab").expect("Hepta Slab");
        assert_eq!(hepta.weights_text(), "100–900");
        assert!(all.iter().all(|f| f.weights().iter().all(|&w| w >= 100)));
    }

    #[test]
    fn a_familys_faces_are_all_chosen_and_listed_in_its_css_address() {
        let roboto = find("Roboto").unwrap();
        let faces = files_to_fetch(roboto);
        assert_eq!(faces.len(), roboto.faces.len());
        for face in &roboto.faces {
            assert!(faces.contains(face), "{face:?}");
        }
        assert!(faces.contains(&Face { weight: 500, italic: false }));
        assert!(faces.contains(&Face { weight: 900, italic: true }));
        let url = css_url(roboto);
        assert!(url.starts_with("https://fonts.googleapis.com/css2?family=Roboto:ital,wght@"), "{url}");
        assert!(url.contains("0,100") && url.contains("0,400") && url.contains("0,900"));
        assert!(url.contains("1,400") && url.contains("1,900"));
        let abeezee = find("ABeeZee").unwrap();
        assert_eq!(
            files_to_fetch(abeezee),
            [
                Face { weight: 400, italic: false },
                Face { weight: 400, italic: true }
            ]
        );
    }

    #[test]
    fn google_css_gives_each_faces_weight_style_and_ttf_address() {
        let css = r#"
@font-face {
  font-family: 'Roboto';
  font-style: italic;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/roboto/v51/italic.ttf) format('truetype');
}
@font-face {
  font-family: 'Roboto';
  font-style: normal;
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/roboto/v51/bold.ttf) format('truetype');
}
@font-face {
  font-family: 'Bad';
  font-style: normal;
  font-weight: 400;
  src: url(http://elsewhere.example/font.ttf) format('truetype');
}
"#;
        let faces = parse_css(css);
        assert_eq!(
            faces,
            [
                CssFace {
                    weight: 400,
                    italic: true,
                    url: "https://fonts.gstatic.com/s/roboto/v51/italic.ttf".into()
                },
                CssFace {
                    weight: 700,
                    italic: false,
                    url: "https://fonts.gstatic.com/s/roboto/v51/bold.ttf".into()
                }
            ]
        );
    }

    #[test]
    fn fetching_a_google_family_keeps_its_checked_ttf_files_and_reuses_them() {
        let dir = std::env::temp_dir().join(format!("zigzag-google-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Hershey Sans is the stand-in font: the mock CSS answer points at
        // its real family name, so fetching checks the same thing a real
        // download does and the second call reuses the kept TTF.
        let family = "Hershey Sans";
        let font = GoogleFont {
            family: family.into(),
            category: "handwriting".into(),
            faces: vec![Face { weight: 400, italic: false }],
            axes: Vec::new(),
            subsets: Vec::new(),
            designers: Vec::new(),
            popularity: None,
            date_added: None,
        };
        let ttf = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fonts/hershey-sans.ttf"
        ))
        .unwrap();
        let calls = Mutex::new(Vec::<String>::new());
        let get = |url: &str| -> Result<Vec<u8>, String> {
            calls.lock().unwrap().push(url.to_string());
            if url.starts_with("https://fonts.googleapis.com/css2?") {
                Ok(
                    "@font-face {\n  font-style: normal;\n  font-weight: 400;\n  src: url(https://fonts.gstatic.com/s/hershey/400.ttf) format('truetype');\n}\n"
                        .as_bytes()
                        .to_vec(),
                )
            } else {
                Ok(ttf.clone())
            }
        };
        let files = fetch_family(&dir, &font, &get).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].is_file());
        let first = calls.lock().unwrap().len();
        assert_eq!(first, 2, "CSS then the TTF");
        // A second call uses the kept file and needs no network.
        let again = fetch_family(&dir, &font, &|_| Err("no network".into())).unwrap();
        assert_eq!(again, files);
        assert_eq!(calls.lock().unwrap().len(), first);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
