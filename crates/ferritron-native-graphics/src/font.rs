//! Font data and the font registry.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ttf_parser::PlatformId;
use ttf_parser::name::{Name, name_id};

use crate::fonts::FontQuery;
use crate::geom::Point;
use crate::path::Path;

/// A parsed-on-demand font face: the file's bytes plus the index of the face in the file.
pub struct FontData {
    pub(crate) uid: u64,
    data: FontBytes,
    index: u32,
    units_per_em: u16,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    weight: u16,
    italic: bool,
    family: String,
}

impl fmt::Debug for FontData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontData")
            .field("family", &self.family)
            .field("weight", &self.weight)
            .field("index", &self.index)
            .finish()
    }
}

/// The family of a face from its names: the typographic one first, and names in Unicode first.
fn family_name<'a>(names: impl Iterator<Item = Name<'a>> + Clone) -> Option<String> {
    let ids = [name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY];
    let first = |text: fn(&Name) -> Option<String>| {
        ids.iter().find_map(|&id| {
            names
                .clone()
                .filter(|n| n.name_id == id)
                .find_map(|n| text(&n))
        })
    };
    first(|n| n.to_string()).or_else(|| first(macintosh_name))
}

/// A name with a Macintosh encoding, which `ttf_parser` does not decode. Some of Apple's fonts
/// have no other names. ASCII only: those bytes mean the same in every such encoding.
fn macintosh_name(name: &Name) -> Option<String> {
    (name.platform_id == PlatformId::Macintosh && name.name.is_ascii())
        .then(|| String::from_utf8_lossy(name.name).into_owned())
}

static NEXT_UID: AtomicU64 = AtomicU64::new(1);

impl FontData {
    /// Parse face `index` of the font file `data` (`index` is 0 for plain `.ttf` / `.otf`).
    pub fn new(data: Arc<[u8]>, index: u32) -> Option<FontData> {
        FontData::from_bytes(FontBytes::Heap(data), index)
    }

    fn from_bytes(data: FontBytes, index: u32) -> Option<FontData> {
        let (units_per_em, ascender, descender, line_gap, weight, italic, family) = {
            let face = ttf_parser::Face::parse(data.as_slice(), index).ok()?;
            let family = family_name(face.names().into_iter()).unwrap_or_default();
            (
                face.units_per_em(),
                face.ascender(),
                face.descender(),
                face.line_gap(),
                face.weight().to_number(),
                face.is_italic(),
                family,
            )
        };
        Some(FontData {
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            data,
            index,
            units_per_em: units_per_em.max(1),
            ascender,
            descender,
            line_gap,
            weight,
            italic,
            family,
        })
    }

    /// Process-unique id of this face (a cache key).
    pub fn uid(&self) -> u64 {
        self.uid
    }
    pub fn family(&self) -> &str {
        &self.family
    }
    pub fn weight(&self) -> u16 {
        self.weight
    }
    pub fn is_italic(&self) -> bool {
        self.italic
    }
    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }
    pub fn bytes(&self) -> &[u8] {
        self.data.as_slice()
    }
    pub fn face_index(&self) -> u32 {
        self.index
    }
    /// The parsed face (cheap to create: tables are read lazily).
    pub fn face(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(self.data.as_slice(), self.index)
            .expect("validated in FontData::new")
    }
    /// Ascent above the baseline, in pixels at font size `size` (positive).
    pub fn ascent(&self, size: f32) -> f32 {
        self.ascender as f32 * size / self.units_per_em as f32
    }
    /// Descent below the baseline, in pixels (positive).
    pub fn descent(&self, size: f32) -> f32 {
        -(self.descender as f32) * size / self.units_per_em as f32
    }
    pub fn line_gap(&self, size: f32) -> f32 {
        self.line_gap as f32 * size / self.units_per_em as f32
    }

    /// The outline of `glyph` scaled to `size` pixels per em, y down, origin at the glyph's
    /// baseline origin. Returns false for glyphs without an outline (spaces).
    pub fn outline(
        &self,
        face: &ttf_parser::Face<'_>,
        glyph: u16,
        size: f32,
        path: &mut Path,
    ) -> bool {
        let scale = size / self.units_per_em as f32;
        let mut b = OutlineBuilder {
            path,
            scale,
            any: false,
        };
        face.outline_glyph(ttf_parser::GlyphId(glyph), &mut b)
            .is_some()
            && b.any
    }
}

struct OutlineBuilder<'a> {
    path: &'a mut Path,
    scale: f32,
    any: bool,
}

impl ttf_parser::OutlineBuilder for OutlineBuilder<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.any = true;
        self.path
            .move_to(Point::new(x * self.scale, -y * self.scale));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path
            .line_to(Point::new(x * self.scale, -y * self.scale));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(
            Point::new(x1 * self.scale, -y1 * self.scale),
            Point::new(x * self.scale, -y * self.scale),
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(
            Point::new(x1 * self.scale, -y1 * self.scale),
            Point::new(x2 * self.scale, -y2 * self.scale),
            Point::new(x * self.scale, -y * self.scale),
        );
    }
    fn close(&mut self) {
        self.path.close();
    }
}

/// Handle of a face inside a [`Fonts`] registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u32);

/// A fallback chain: the first font that has a glyph for a character is used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontChain(pub Vec<FontId>);

impl FontChain {
    pub fn new(ids: &[FontId]) -> FontChain {
        FontChain(ids.to_vec())
    }
}

#[derive(Debug)]
pub enum FontError {
    /// The bytes are not a font file this library can read.
    Invalid,
    Io(std::io::Error),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontError::Invalid => {
                write!(f, "invalid font data / フォントのデータが正しくありません")
            }
            FontError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FontError {}

/// The font registry: fonts registered by the app and fonts found in the system. Create one,
/// keep it, and pass it to layout calls.
pub struct Fonts {
    pub(crate) faces: Vec<Arc<FontData>>,
    /// Faces that came from `register` (the app's own fonts), in order.
    registered: Vec<FontId>,
    by_file: HashMap<(String, u32), FontId>,
    pub(crate) layouts: crate::text::LayoutCache,
    system_enabled: bool,
}

impl Default for Fonts {
    fn default() -> Self {
        Fonts::new()
    }
}

impl Fonts {
    /// A registry that also searches the operating system's fonts (when the `system-fonts`
    /// feature is on).
    pub fn new() -> Fonts {
        Fonts {
            faces: Vec::new(),
            registered: Vec::new(),
            by_file: HashMap::new(),
            layouts: crate::text::LayoutCache::default(),
            system_enabled: cfg!(feature = "system-fonts"),
        }
    }

    /// A registry that never looks at the operating system (only `register`ed fonts).
    pub fn without_system_fonts() -> Fonts {
        Fonts {
            system_enabled: false,
            ..Fonts::new()
        }
    }

    /// Register font file bytes (a `.ttf`, `.otf`, or a `.ttc` collection: every face is added).
    /// Registered fonts win over system fonts in [`Fonts::query`].
    pub fn register(&mut self, bytes: impl Into<Arc<[u8]>>) -> Result<Vec<FontId>, FontError> {
        let bytes: Arc<[u8]> = bytes.into();
        let n = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
        let mut ids = Vec::new();
        for i in 0..n {
            let fd = FontData::new(bytes.clone(), i).ok_or(FontError::Invalid)?;
            let id = FontId(self.faces.len() as u32);
            self.faces.push(Arc::new(fd));
            self.registered.push(id);
            ids.push(id);
        }
        if ids.is_empty() {
            Err(FontError::Invalid)
        } else {
            Ok(ids)
        }
    }

    /// Read and register a font file.
    pub fn register_file(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<Vec<FontId>, FontError> {
        let bytes = std::fs::read(path).map_err(FontError::Io)?;
        self.register(bytes)
    }

    pub fn get(&self, id: FontId) -> Option<&Arc<FontData>> {
        self.faces.get(id.0 as usize)
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Load (once) a face from a font file in the system.
    pub(crate) fn load_system(&mut self, path: &str, index: u32) -> Option<FontId> {
        if let Some(id) = self.by_file.get(&(path.to_string(), index)) {
            return Some(*id);
        }
        let bytes = shared_file(path)?;
        let fd = FontData::from_bytes(bytes, index)?;
        let id = FontId(self.faces.len() as u32);
        self.faces.push(Arc::new(fd));
        self.by_file.insert((path.to_string(), index), id);
        Some(id)
    }

    /// Find fonts for `q` and return the fallback chain (see [`FontQuery`]). The order is:
    /// registered fonts of the requested families, system fonts of the requested families, the
    /// generic family and the language's fallbacks from the system, then the remaining
    /// registered fonts.
    pub fn query(&mut self, q: &FontQuery<'_>) -> FontChain {
        let mut chain: Vec<FontId> = Vec::new();
        let push = |chain: &mut Vec<FontId>, id: FontId| {
            if !chain.contains(&id) {
                chain.push(id);
            }
        };
        let want_w = q.weight as i32;
        // 1. registered fonts by family
        for fam in q.families {
            let mut best: Option<(i32, FontId)> = None;
            for id in &self.registered {
                let f = &self.faces[id.0 as usize];
                if f.family.eq_ignore_ascii_case(fam) {
                    let score = (f.weight as i32 - want_w).abs()
                        + if f.italic != q.italic { 1000 } else { 0 };
                    if best.is_none_or(|(s, _)| score < s) {
                        best = Some((score, *id));
                    }
                }
            }
            if let Some((_, id)) = best {
                push(&mut chain, id);
            }
        }
        // 2. system fonts by family, then generic and language fallbacks
        if self.system_enabled {
            let mut names: Vec<&str> = q.families.to_vec();
            let extra = crate::fonts::fallback_families(q.generic, q.language);
            names.extend(extra.iter().copied());
            for name in names {
                if let Some((path, index)) =
                    crate::fonts::find_system_font(name, q.weight, q.italic)
                {
                    if let Some(id) = self.load_system(&path, index) {
                        push(&mut chain, id);
                    }
                }
            }
        }
        // 3. everything else that was registered
        for id in self.registered.clone() {
            push(&mut chain, id);
        }
        FontChain(chain)
    }

    /// Make a chain out of registered faces only (all of them, in registration order).
    pub fn registered_chain(&self) -> FontChain {
        FontChain(self.registered.clone())
    }
}
/// The bytes of a font file: in the heap (registered by the app) or mapped from a file.
#[derive(Clone)]
enum FontBytes {
    Heap(Arc<[u8]>),
    #[cfg_attr(not(windows), allow(dead_code))]
    Mapped(Arc<MappedFile>),
}

impl FontBytes {
    fn as_slice(&self) -> &[u8] {
        match self {
            FontBytes::Heap(b) => b,
            FontBytes::Mapped(m) => m.as_slice(),
        }
    }
}

/// A read-only view of a whole file in memory (Windows). The pages are the file's own: they are
/// read from disk when touched, dropped by the system under pressure, shared with every other
/// process that maps the same file, and count as no private memory. A Japanese system font
/// (10 to 20 MB each, several in a fallback chain) costs only the pages its glyphs touch.
struct MappedFile {
    ptr: *const u8,
    len: usize,
}

// SAFETY: the view is read-only and lives until `drop`; reading it from any thread is fine.
unsafe impl Send for MappedFile {}
unsafe impl Sync for MappedFile {}

impl MappedFile {
    fn as_slice(&self) -> &[u8] {
        // SAFETY: `ptr` is a mapped view of `len` bytes, valid until `drop` (Windows refuses to
        // truncate a file while a view of it is mapped).
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    #[cfg(windows)]
    fn open(path: &str) -> Option<MappedFile> {
        use std::os::windows::io::AsRawHandle;
        type Handle = *mut std::ffi::c_void;
        unsafe extern "system" {
            fn CreateFileMappingW(
                file: Handle,
                attributes: *const std::ffi::c_void,
                protect: u32,
                size_high: u32,
                size_low: u32,
                name: *const u16,
            ) -> Handle;
            fn MapViewOfFile(
                mapping: Handle,
                access: u32,
                offset_high: u32,
                offset_low: u32,
                bytes: usize,
            ) -> *mut std::ffi::c_void;
            fn CloseHandle(handle: Handle) -> i32;
        }
        const PAGE_READONLY: u32 = 0x02;
        const FILE_MAP_READ: u32 = 0x04;
        let file = std::fs::File::open(path).ok()?;
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if len == 0 {
            return None;
        }
        // SAFETY: plain Win32 calls on a handle this function owns; the view keeps the file
        // mapped after both handles are closed.
        unsafe {
            let mapping = CreateFileMappingW(
                file.as_raw_handle() as Handle,
                std::ptr::null(),
                PAGE_READONLY,
                0,
                0,
                std::ptr::null(),
            );
            if mapping.is_null() {
                return None;
            }
            let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
            CloseHandle(mapping);
            if view.is_null() {
                return None;
            }
            Some(MappedFile {
                ptr: view as *const u8,
                len,
            })
        }
    }

    #[cfg(not(windows))]
    fn open(_path: &str) -> Option<MappedFile> {
        None
    }
}

impl Drop for MappedFile {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            unsafe extern "system" {
                fn UnmapViewOfFile(base: *const std::ffi::c_void) -> i32;
            }
            // SAFETY: `ptr` came from MapViewOfFile and nothing borrows it any more.
            unsafe {
                UnmapViewOfFile(self.ptr as *const std::ffi::c_void);
            }
        }
    }
}

/// The bytes of a system font file, opened once per process and shared by every `Fonts`
/// (performance guide D-2: reopening an editor took 30 ms more when it read the files again).
/// On Windows the file is mapped, not read: it costs no private memory (see [`MappedFile`]);
/// elsewhere it is read, and the files an editor used stay in memory until the process ends.
fn shared_file(path: &str) -> Option<FontBytes> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static FILES: Mutex<Option<HashMap<String, FontBytes>>> = Mutex::new(None);
    let mut files = FILES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let files = files.get_or_insert_with(HashMap::new);
    if let Some(bytes) = files.get(path).cloned() {
        return Some(bytes);
    }
    let bytes = match MappedFile::open(path) {
        Some(m) => FontBytes::Mapped(Arc::new(m)),
        None => FontBytes::Heap(Arc::from(std::fs::read(path).ok()?)),
    };
    files.insert(path.to_string(), bytes.clone());
    Some(bytes)
}
