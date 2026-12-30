//! MATE-170: a project's own icon, as the lists of TUMR and TUMR Mate show it. It is read from the
//! project's files as they are, without a build: Android's launcher icon (also the adaptive one, which
//! is made of drawing instructions), Expo's `app.json`, or a web page's icon. The icon a framework
//! puts into every new project does not count: such a project has none of its own.
//!
//! Everything becomes one SVG, which is drawn into a PNG. Nothing outside of the project's folder is
//! read, and nothing that its files name on the network.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use roxmltree::{Document, Node};
use sha2::{Digest, Sha256};

/// Sharp at the largest size anybody shows it.
const SIZE: u32 = 128;
const LARGEST: u64 = 2 * 1024 * 1024;
/// A changed icon shows after this time.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
const ANDROID: &str = "http://schemas.android.com/apk/res/android";

/// SHA-256 (first 16 digits) of the icons in new projects: React Native, Expo, Flutter, Android
/// Studio, Vite, Next.js.
const TEMPLATES: &[&str] = &[
    "9ff27328b6916b7f",
    "3c34e1f298d0c9ea",
    "01d1a6a6c1234eb7",
    "5f4c0a732b6325bf",
    "24272cdaeff82cc5",
    "74c64047eb557b13",
    "9e3d0315a33c6799",
    "a4e030697a7571b3",
    "7a667804bb80a6a4",
    "4a748afd443918bb",
    "61bc9a161de58248",
];

/// A drawn icon.
#[derive(Debug, Clone)]
pub(crate) struct Icon {
    /// Another picture has another one.
    pub mark: String,
    pub png: Arc<Vec<u8>>,
}

struct Known {
    at: Instant,
    mark: String,
    icon: Option<Icon>,
}

/// The project's own icon, or `None`.
pub(crate) fn of(project: &Path) -> Option<Icon> {
    static ALL: Mutex<Option<HashMap<PathBuf, Known>>> = Mutex::new(None);
    let lock = || ALL.lock().unwrap_or_else(PoisonError::into_inner);
    let mut mark_before = None;
    if let Some(k) = lock().get_or_insert_default().get(project) {
        if k.at.elapsed() < LOOK_AGAIN {
            return k.icon.clone();
        }
        mark_before = Some((k.mark.clone(), k.icon.clone()));
    }
    let svg = find(project).unwrap_or_default();
    let mark = hex(svg.as_bytes());
    let icon = match mark_before {
        Some((m, icon)) if m == mark => icon,
        _ if svg.is_empty() => None,
        _ => draw(&svg).map(|png| Icon {
            mark: mark.clone(),
            png: Arc::new(png),
        }),
    };
    let known = Known {
        at: Instant::now(),
        mark,
        icon: icon.clone(),
    };
    lock()
        .get_or_insert_default()
        .insert(project.to_path_buf(), known);
    icon
}

/// The PNG as text, for JSON.
pub(crate) fn text(icon: &Icon) -> String {
    base64::engine::general_purpose::STANDARD.encode(icon.png.as_slice())
}

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .take(8)
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn draw(svg: &str) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options::default();
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            // a name in the SVG would be a file of this PC
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    // a damaged picture in a project is no reason to end TUMR
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let tree = usvg::Tree::from_str(svg, &options, &resolvers).ok()?;
        let mut to = tiny_skia::Pixmap::new(SIZE, SIZE)?;
        resvg::render(&tree, tiny_skia::Transform::default(), &mut to.as_mut());
        // nothing visible is no icon
        if to.data().iter().skip(3).step_by(4).all(|a| *a == 0) {
            return None;
        }
        to.encode_png().ok()
    }))
    .ok()
    .flatten()
}

/// The icon as one SVG.
fn find(project: &Path) -> Option<String> {
    let root = project.canonicalize().ok()?;
    let files = Files { root: &root };
    let app = files.text(&root.join("app.json")).unwrap_or_default();
    let app: serde_json::Value = serde_json::from_str(&app).unwrap_or_default();
    // Expo makes the Android files from these, so what they say is all there is
    let (view, content) = if app["expo"].is_object() {
        expo(&files, &app["expo"])?
    } else {
        android(&files).or_else(|| web(&files))?
    };
    let (x, y, w) = view;
    let r = w * 0.23;
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{SIZE}\" height=\"{SIZE}\" viewBox=\"{x} {y} {w} {w}\"><defs><clipPath id=\"round\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{w}\" rx=\"{r}\"/></clipPath></defs><g clip-path=\"url(#round)\">{content}</g></svg>"
    ))
}

type View = (f32, f32, f32);
/// All of the 108 units.
const WHOLE: View = (0.0, 0.0, 108.0);
/// What every launcher shows of an adaptive icon.
const ADAPTIVE: View = (18.0, 18.0, 72.0);

/// Reads only what is in the project.
struct Files<'a> {
    root: &'a Path,
}

impl Files<'_> {
    fn read(&self, file: &Path) -> Option<Vec<u8>> {
        let file = file.canonicalize().ok()?;
        let size = std::fs::metadata(&file).ok()?;
        if !file.starts_with(self.root) || !size.is_file() || size.len() > LARGEST {
            return None;
        }
        std::fs::read(file).ok()
    }

    /// `None` also for a framework's own.
    fn picture(&self, file: &Path) -> Option<String> {
        let kind = match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => "png",
            "webp" => "webp",
            "jpg" | "jpeg" => "jpeg",
            "svg" => "svg+xml",
            _ => return None,
        };
        let mut b = self.read(file)?;
        if kind == "svg+xml" {
            b.retain(|c| *c != b'\r');
        }
        if TEMPLATES.contains(&hex(&b).as_str()) {
            return None;
        }
        let data = base64::engine::general_purpose::STANDARD.encode(b);
        Some(format!(
            "<image width=\"108\" height=\"108\" href=\"data:image/{kind};base64,{data}\"/>"
        ))
    }

    fn text(&self, file: &Path) -> Option<String> {
        String::from_utf8(self.read(file)?).ok()
    }
}

fn expo(files: &Files, v: &serde_json::Value) -> Option<(View, String)> {
    let picture = |p: &serde_json::Value| {
        let p = p.as_str().filter(|p| !p.contains(':'))?;
        files.picture(&files.root.join(p.trim_start_matches(['.', '/'])))
    };
    let a = &v["android"]["adaptiveIcon"];
    if let Some(front) = picture(&a["foregroundImage"]) {
        let back = picture(&a["backgroundImage"]).or_else(|| {
            let c = colour(a["backgroundColor"].as_str().unwrap_or("#FFFFFF"))?;
            Some(plain(&c))
        });
        return Some((ADAPTIVE, back.unwrap_or_default() + &front));
    }
    let own = picture(&v["android"]["icon"]).or_else(|| picture(&v["icon"]))?;
    Some((WHOLE, own))
}

fn android(files: &Files) -> Option<(View, String)> {
    let mut mains = vec![
        files.root.join("app/src/main"),
        files.root.join("android/app/src/main"),
    ];
    // a module with a name of its own
    let more = std::fs::read_dir(files.root)
        .into_iter()
        .flatten()
        .flatten();
    mains.extend(more.map(|e| e.path().join("src/main")).take(40));
    let (res, icon) = mains.into_iter().find_map(|m| {
        let text = files.text(&m.join("AndroidManifest.xml"))?;
        let doc = Document::parse(&text).ok()?;
        let app = doc.descendants().find(|n| n.has_tag_name("application"))?;
        let icon = app.attribute((ANDROID, "icon"))?.to_string();
        Some((m.join("res"), icon))
    })?;
    let mut r = Resources {
        files,
        res,
        colours: None,
        ids: 0,
        template: false,
    };
    let drawn = r.named(&icon, 0)?;
    (!r.template).then_some(drawn)
}

struct Resources<'a> {
    files: &'a Files<'a>,
    res: PathBuf,
    colours: Option<HashMap<String, String>>,
    ids: u32,
    /// One of its parts is what every new project has.
    template: bool,
}

const DEEP: u8 = 6;

impl Resources<'_> {
    /// `@mipmap/ic_launcher`, `@color/red`, `#FF0000`.
    fn named(&mut self, name: &str, deep: u8) -> Option<(View, String)> {
        if deep > DEEP {
            return None;
        }
        if name.starts_with('#') || name.contains("color/") {
            let c = self.colour(name)?;
            return Some((WHOLE, plain(&c)));
        }
        let (kind, name) = name.strip_prefix('@')?.split_once('/')?;
        let safe = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !safe(kind) || !safe(name) {
            return None;
        }
        let mut found: Vec<(u32, PathBuf)> = Vec::new();
        for dir in std::fs::read_dir(&self.res).ok()?.flatten() {
            let folder = dir.file_name().to_string_lossy().into_owned();
            let rest = match folder.strip_prefix(kind) {
                Some(r) if r.is_empty() || r.starts_with('-') => r,
                _ => continue,
            };
            if rest.contains("night") || rest.contains("watch") {
                continue;
            }
            let dense = ["ldpi", "mdpi", "hdpi", "xhdpi", "xxhdpi", "xxxhdpi"];
            let dense = dense.iter().position(|d| rest == format!("-{d}"));
            let dense = dense.map_or(0, |d| u32::try_from(d).unwrap_or(0) + 1);
            for end in ["xml", "png", "webp", "jpg"] {
                let file = dir.path().join(format!("{name}.{end}"));
                if file.is_file() {
                    // drawing instructions first: Android takes them too
                    found.push((if end == "xml" { 100 } else { dense }, file));
                }
            }
        }
        found.sort();
        for (_, file) in found.into_iter().rev() {
            if file.extension().is_some_and(|e| e != "xml") {
                match self.files.picture(&file) {
                    Some(p) => return Some((WHOLE, p)),
                    None => self.template = true,
                }
                continue;
            }
            let Some(text) = self.files.text(&file).map(|t| t.replace('\r', "")) else {
                continue;
            };
            if TEMPLATES.contains(&hex(text.as_bytes()).as_str()) {
                self.template = true;
                continue;
            }
            let Ok(doc) = Document::parse(&text) else {
                continue;
            };
            if let Some(d) = self.drawable(doc.root_element(), deep + 1) {
                return Some(d);
            }
        }
        None
    }

    fn drawable(&mut self, n: Node, deep: u8) -> Option<(View, String)> {
        if deep > DEEP {
            return None;
        }
        match n.tag_name().name() {
            "adaptive-icon" => {
                let mut all = String::new();
                for part in ["background", "foreground"] {
                    if let Some(p) = n.children().find(|c| c.has_tag_name(part)) {
                        all += &self.inner(p, deep)?;
                    }
                }
                Some((ADAPTIVE, all))
            }
            "vector" => Some((WHOLE, self.vector(n))),
            "bitmap" => self.named(n.attribute((ANDROID, "src"))?, deep + 1),
            "layer-list" => {
                let items = n.children().filter(|c| c.has_tag_name("item"));
                let all: String = items.filter_map(|i| self.inner(i, deep)).collect();
                Some((WHOLE, all))
            }
            "inset" => {
                let inside = self.inner(n, deep)?;
                let by = n.attribute((ANDROID, "inset")).unwrap_or("0");
                let by = by.strip_suffix('%').and_then(|p| p.parse::<f32>().ok());
                let by = by.unwrap_or(0.0).clamp(0.0, 45.0) / 100.0;
                let (at, scale) = (108.0 * by, 1.0 - 2.0 * by);
                Some((
                    WHOLE,
                    format!("<g transform=\"translate({at} {at}) scale({scale})\">{inside}</g>"),
                ))
            }
            "shape" | "color" => {
                let solid = n
                    .descendants()
                    .find_map(|c| c.attribute((ANDROID, "color")))?;
                let c = self.colour(solid)?;
                Some((WHOLE, plain(&c)))
            }
            _ => None,
        }
    }

    /// What an element names with `android:drawable`, or holds itself.
    fn inner(&mut self, n: Node, deep: u8) -> Option<String> {
        if let Some(name) = n.attribute((ANDROID, "drawable")) {
            return self.named(name, deep + 1).map(|d| d.1);
        }
        let own = n.children().find(Node::is_element)?;
        self.drawable(own, deep + 1).map(|d| d.1)
    }

    fn vector(&mut self, n: Node) -> String {
        let size = |k| number(n, k).filter(|v: &f32| *v > 0.0).unwrap_or(108.0);
        let (w, h) = (size("viewportWidth"), size("viewportHeight"));
        let mut out = format!("<svg width=\"108\" height=\"108\" viewBox=\"0 0 {w} {h}\">");
        self.paths(n, &mut out);
        out + "</svg>"
    }

    fn paths(&mut self, n: Node, out: &mut String) {
        let mut open = 0;
        for c in n.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "group" => {
                    let g = |k, other| number(c, k).unwrap_or(other);
                    let (px, py) = (g("pivotX", 0.0), g("pivotY", 0.0));
                    let _ = write!(
                        out,
                        "<g transform=\"translate({} {}) rotate({}) scale({} {}) translate({} {})\">",
                        g("translateX", 0.0) + px,
                        g("translateY", 0.0) + py,
                        g("rotation", 0.0),
                        g("scaleX", 1.0),
                        g("scaleY", 1.0),
                        -px,
                        -py
                    );
                    self.paths(c, out);
                    out.push_str("</g>");
                }
                "clip-path" => {
                    // for all that follows in this group
                    let id = self.id();
                    let d = data(c);
                    let _ = write!(out, "<clipPath id=\"{id}\"><path d=\"{d}\"/></clipPath><g clip-path=\"url(#{id})\">");
                    open += 1;
                }
                "path" => self.path(c, out),
                _ => {}
            }
        }
        out.push_str(&"</g>".repeat(open));
    }

    fn path(&mut self, c: Node, out: &mut String) {
        let mut look = String::new();
        for (part, what) in [("fill", "fillColor"), ("stroke", "strokeColor")] {
            let paint = self.paint(c, what, out);
            let alpha = number(
                c,
                if part == "fill" {
                    "fillAlpha"
                } else {
                    "strokeAlpha"
                },
            );
            let (paint, own) = paint.unwrap_or_else(|| ("none".into(), 1.0));
            let alpha = alpha.unwrap_or(1.0) * own;
            let _ = write!(look, " {part}=\"{paint}\" {part}-opacity=\"{alpha}\"");
        }
        let word = |k, from: &[&'static str]| {
            let v = c.attribute((ANDROID, k))?;
            from.iter().find(|w| **w == v).copied()
        };
        let width = number(c, "strokeWidth").unwrap_or(0.0);
        let cap = word("strokeLineCap", &["round", "square"]).unwrap_or("butt");
        let join = word("strokeLineJoin", &["round", "bevel"]).unwrap_or("miter");
        let rule = word("fillType", &["evenOdd"]).map_or("nonzero", |_| "evenodd");
        let d = data(c);
        let _ = write!(out, "<path d=\"{d}\" stroke-width=\"{width}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" fill-rule=\"{rule}\"{look}/>");
    }

    /// A colour, or a gradient that is written to `out` first.
    fn paint(&mut self, c: Node, what: &str, out: &mut String) -> Option<(String, f32)> {
        if let Some(v) = c.attribute((ANDROID, what)) {
            return self.colour(v);
        }
        let name = format!("android:{what}");
        let g = c
            .children()
            .find(|a| {
                a.has_tag_name(("http://schemas.android.com/aapt", "attr"))
                    && a.attribute("name") == Some(&name)
            })?
            .children()
            .find(|g| g.has_tag_name("gradient"))?;
        let at = |k| number(g, k).unwrap_or(0.0);
        let id = self.id();
        let end = if g.attribute((ANDROID, "type")) == Some("radial") {
            let _ = write!(
                out,
                "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">",
                at("centerX"), at("centerY"), at("gradientRadius")
            );
            "</radialGradient>"
        } else {
            let _ = write!(
                out,
                "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">",
                at("startX"), at("startY"), at("endX"), at("endY")
            );
            "</linearGradient>"
        };
        let mut stops: Vec<(f32, String)> = Vec::new();
        for (k, o) in [("startColor", 0.0), ("centerColor", 0.5), ("endColor", 1.0)] {
            if let Some(v) = g.attribute((ANDROID, k)) {
                stops.push((o, v.to_string()));
            }
        }
        for i in g.children().filter(|i| i.has_tag_name("item")) {
            if let Some(v) = i.attribute((ANDROID, "color")) {
                stops.push((number(i, "offset").unwrap_or(0.0), v.to_string()));
            }
        }
        for (o, v) in stops {
            if let Some((rgb, a)) = self.colour(&v) {
                let _ = write!(
                    out,
                    "<stop offset=\"{o}\" stop-color=\"{rgb}\" stop-opacity=\"{a}\"/>"
                );
            }
        }
        out.push_str(end);
        Some((format!("url(#{id})"), 1.0))
    }

    fn id(&mut self) -> String {
        self.ids += 1;
        format!("i{}", self.ids)
    }

    fn colour(&mut self, v: &str) -> Option<(String, f32)> {
        let mut v = v.to_string();
        for _ in 0..DEEP {
            if v.starts_with('#') {
                return colour(&v);
            }
            v = match v.strip_prefix("@android:color/") {
                Some("white") => "#FFFFFF".into(),
                Some("black") => "#000000".into(),
                Some("transparent") => "#00000000".into(),
                Some(_) => return None,
                None => {
                    let name = v.strip_prefix("@color/")?.to_string();
                    self.colours().get(&name)?.clone()
                }
            };
        }
        None
    }

    fn colours(&mut self) -> &HashMap<String, String> {
        if self.colours.is_none() {
            let mut all = HashMap::new();
            let dir = std::fs::read_dir(self.res.join("values"));
            for f in dir.into_iter().flatten().flatten() {
                let Some(text) = self.files.text(&f.path()) else {
                    continue;
                };
                let Ok(doc) = Document::parse(&text) else {
                    continue;
                };
                for c in doc.descendants().filter(|c| c.has_tag_name("color")) {
                    if let (Some(n), Some(v)) = (c.attribute("name"), c.text()) {
                        all.insert(n.to_string(), v.trim().to_string());
                    }
                }
            }
            self.colours = Some(all);
        }
        self.colours.get_or_insert_default()
    }
}

fn number(n: Node, name: &str) -> Option<f32> {
    let v = n.attribute((ANDROID, name))?;
    let v: f32 = v
        .trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .ok()?;
    v.is_finite().then_some(v)
}

/// The path's instructions, which are the same in SVG; nothing else gets into the SVG with them.
fn data(n: Node) -> String {
    let d = n.attribute((ANDROID, "pathData")).unwrap_or_default();
    let fine = |c: &char| c.is_ascii_alphanumeric() || " .,+-\n\t".contains(*c);
    d.chars().filter(fine).collect()
}

fn plain((rgb, alpha): &(String, f32)) -> String {
    format!("<rect width=\"108\" height=\"108\" fill=\"{rgb}\" fill-opacity=\"{alpha}\"/>")
}

/// `#RGB`, `#ARGB`, `#RRGGBB`, `#AARRGGBB` as a colour and how opaque it is.
fn colour(v: &str) -> Option<(String, f32)> {
    let v = v.trim().strip_prefix('#')?;
    if !v.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v: String = if v.len() <= 4 {
        v.chars().flat_map(|c| [c, c]).collect()
    } else {
        v.into()
    };
    let (alpha, rgb) = match v.len() {
        6 => ("FF", v.as_str()),
        8 => v.split_at(2),
        _ => return None,
    };
    let alpha = f32::from(u8::from_str_radix(alpha, 16).ok()?) / 255.0;
    Some((format!("#{rgb}"), alpha))
}

fn web(files: &Files) -> Option<(View, String)> {
    let root = files.root;
    let mut all: Vec<PathBuf> = Vec::new();
    if let Some(page) = files.text(&root.join("index.html")) {
        for tag in page.split('<').filter(|t| t.starts_with("link")) {
            let value = |k: &str| {
                let v = &tag[tag.find(&format!("{k}="))? + k.len() + 1..];
                let q = v.chars().next().filter(|q| "\"'".contains(*q))?;
                v[1..].split(q).next()
            };
            let href = value("rel")
                .filter(|r| r.contains("icon"))
                .and(value("href"));
            let Some(href) = href.filter(|h| !h.contains(':') && !h.starts_with("//")) else {
                continue;
            };
            let href = href.split(['?', '#']).next().unwrap_or_default();
            let href = href.trim_start_matches(['.', '/']);
            all.extend([root.join(href), root.join("public").join(href)]);
        }
        // one that is drawn is sharp in every size
        all.sort_by_key(|p| p.extension().is_none_or(|e| e != "svg"));
    }
    for dir in ["", "public", "app", "src/app", "static"] {
        for name in [
            "icon.svg",
            "favicon.svg",
            "icon.png",
            "apple-touch-icon.png",
            "apple-icon.png",
            "logo192.png",
            "favicon.png",
        ] {
            all.push(root.join(dir).join(name));
        }
    }
    let own = all.iter().find_map(|p| files.picture(p))?;
    Some((WHOLE, own))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TUMR_ICONS=<folder with projects>;<folder for the pictures>`: a look at real ones.
    #[test]
    #[ignore = "a look by hand"]
    fn look() {
        let v = std::env::var("TUMR_ICONS").unwrap();
        let (from, to) = v.split_once(';').unwrap();
        for d in std::fs::read_dir(from).unwrap().flatten() {
            let begun = Instant::now();
            let icon = of(&d.path());
            let name = d.file_name().to_string_lossy().into_owned();
            println!("{name}: {} in {:?}", icon.is_some(), begun.elapsed());
            if std::env::var("TUMR_SVG").is_ok_and(|n| n == name) {
                let svg = find(&d.path());
                println!("SVG {svg:?}");
                println!(
                    "{:?}",
                    svg.map(|s| resvg::usvg::Tree::from_str(
                        &s,
                        &resvg::usvg::Options::default(),
                        &resvg::usvg::Resolvers::default()
                    )
                    .map(|_| ()))
                );
            }
            if let Some(i) = icon {
                std::fs::write(Path::new(to).join(format!("{name}.png")), i.png.as_slice())
                    .unwrap();
            }
        }
    }

    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-icon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (f, text) in files {
            let f = d.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        }
        d
    }

    fn middle(png: &[u8]) -> [u8; 3] {
        let p = resvg::tiny_skia::Pixmap::decode_png(png).unwrap();
        let c = p.pixel(SIZE / 2, SIZE / 2).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    const MANIFEST: &str = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application android:icon="@mipmap/ic_launcher"/></manifest>"#;

    #[test]
    fn an_adaptive_icon_is_drawn_from_its_instructions() {
        let d = project(
            "adaptive",
            &[
                ("app/src/main/AndroidManifest.xml", MANIFEST),
                (
                    "app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml",
                    r#"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android"><background android:drawable="@color/back"/><foreground android:drawable="@drawable/front"/></adaptive-icon>"#,
                ),
                (
                    "app/src/main/res/values/colors.xml",
                    r#"<resources><color name="back">#0000FF</color></resources>"#,
                ),
                (
                    "app/src/main/res/drawable/front.xml",
                    r##"<vector xmlns:android="http://schemas.android.com/apk/res/android" android:viewportWidth="24" android:viewportHeight="24"><path android:fillColor="#FF0000" android:pathData="M10,10h4v4h-4z"/></vector>"##,
                ),
            ],
        );
        let icon = of(&d).expect("an icon");
        assert_eq!(middle(&icon.png), [255, 0, 0]);
        let p = resvg::tiny_skia::Pixmap::decode_png(&icon.png).unwrap();
        assert_eq!(p.pixel(SIZE / 2, 8).unwrap().blue(), 255);
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0, "round corners");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_page_names_its_icon_and_nothing_outside_is_read() {
        let red = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#ff0000"/></svg>"##;
        let d = project(
            "web",
            &[
                ("in/index.html", r#"<link rel="icon" href="/dots.svg">"#),
                ("in/public/dots.svg", red),
                (
                    "out/index.html",
                    r#"<link rel="icon" href="x/../../secret.svg">"#,
                ),
                ("out/x/a.txt", ""),
                ("secret.svg", red),
            ],
        );
        assert_eq!(middle(&of(&d.join("in")).unwrap().png), [255, 0, 0]);
        assert!(of(&d.join("out")).is_none());
        assert!(of(&d.join("nowhere")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn colours_as_android_writes_them() {
        assert_eq!(colour("#80FF0000").unwrap().0, "#FF0000");
        assert_eq!(colour("#F00").unwrap(), ("#FF0000".into(), 1.0));
        assert!(colour("#zz").is_none() && colour("red").is_none());
    }
}
