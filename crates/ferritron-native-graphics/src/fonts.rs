//! Finding fonts in the operating system.
//!
//! All operating-system specific code of the library lives here. Windows uses DirectWrite,
//! macOS CoreText. iOS, Linux (fontconfig), Android (fonts.xml) and Web (registered fonts
//! only) are stage M6 and not written yet: there `find_system_font` finds nothing, and only
//! fonts given to [`Fonts::register`](crate::Fonts::register) are used.

/// The generic family to fall back to when a requested family is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Generic {
    SansSerif,
    Serif,
    Monospace,
}

/// What [`Fonts::query`](crate::Fonts::query) looks for.
#[derive(Clone, Copy, Debug)]
pub struct FontQuery<'a> {
    /// Preferred families in order; missing ones are skipped.
    pub families: &'a [&'a str],
    pub generic: Generic,
    /// 100..=900 (400 regular, 700 bold).
    pub weight: u16,
    pub italic: bool,
    /// BCP 47 language such as `"ja"`, `"zh-Hans"`, `"ko"`: picks the right CJK fallbacks.
    pub language: Option<&'a str>,
}

impl Default for FontQuery<'_> {
    fn default() -> Self {
        FontQuery {
            families: &[],
            generic: Generic::SansSerif,
            weight: 400,
            italic: false,
            language: None,
        }
    }
}

/// Families that follow the requested ones (generic family first, then the language's
/// fallbacks, then a Japanese-capable font so that plain queries can still show Japanese).
pub(crate) fn fallback_families(generic: Generic, language: Option<&str>) -> Vec<&'static str> {
    let lang = language.unwrap_or("").to_ascii_lowercase();
    let mut v: Vec<&'static str> = Vec::new();
    if cfg!(windows) {
        match generic {
            Generic::SansSerif => v.push("Segoe UI"),
            Generic::Serif => v.push("Times New Roman"),
            Generic::Monospace => v.push("Consolas"),
        }
        let cjk: &[&'static str] = if lang.starts_with("ja") {
            match generic {
                Generic::Serif => &["Yu Mincho", "MS Mincho", "Yu Gothic UI", "Meiryo UI"],
                Generic::Monospace => &["BIZ UDGothic", "MS Gothic", "Yu Gothic UI"],
                Generic::SansSerif => &[
                    "Yu Gothic UI",
                    "Meiryo UI",
                    "Yu Gothic",
                    "Meiryo",
                    "MS UI Gothic",
                ],
            }
        } else if lang.starts_with("zh-hant") || lang == "zh-tw" || lang == "zh-hk" {
            &["Microsoft JhengHei UI", "Yu Gothic UI"]
        } else if lang.starts_with("zh") {
            &["Microsoft YaHei UI", "Yu Gothic UI"]
        } else if lang.starts_with("ko") {
            &["Malgun Gothic", "Yu Gothic UI"]
        } else {
            &[
                "Yu Gothic UI",
                "Meiryo UI",
                "Microsoft YaHei UI",
                "Malgun Gothic",
            ]
        };
        v.extend_from_slice(cjk);
        v.push("Segoe UI Symbol");
    } else if cfg!(target_os = "macos") {
        // Fonts every macOS since 10.11 has (the system UI font, SF, cannot be found by name).
        match generic {
            Generic::SansSerif => v.push("Helvetica Neue"),
            Generic::Serif => v.push("Times New Roman"),
            Generic::Monospace => v.push("Menlo"),
        }
        let cjk: &[&'static str] = if lang.starts_with("ja") {
            match generic {
                Generic::Serif => &["Hiragino Mincho ProN", "Hiragino Sans"],
                _ => &["Hiragino Sans", "Hiragino Kaku Gothic ProN"],
            }
        } else if lang.starts_with("zh-hant") || lang == "zh-tw" || lang == "zh-hk" {
            &["PingFang TC", "Hiragino Sans"]
        } else if lang.starts_with("zh") {
            &["PingFang SC", "Hiragino Sans"]
        } else if lang.starts_with("ko") {
            &["Apple SD Gothic Neo", "Hiragino Sans"]
        } else {
            &["Hiragino Sans", "PingFang SC", "Apple SD Gothic Neo"]
        };
        v.extend_from_slice(cjk);
        v.extend_from_slice(&["Helvetica", "Arial", "Apple Symbols"]);
    } else {
        v.push(generic_default(generic));
    }
    v
}

fn generic_default(g: Generic) -> &'static str {
    match g {
        Generic::SansSerif => "sans-serif",
        Generic::Serif => "serif",
        Generic::Monospace => "monospace",
    }
}

/// Look up a family in the system and return the font file and the face index in it.
pub(crate) fn find_system_font(family: &str, weight: u16, italic: bool) -> Option<(String, u32)> {
    #[cfg(all(any(windows, target_os = "macos"), feature = "system-fonts"))]
    {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        type Cache = Mutex<HashMap<(String, u16, bool), Option<(String, u32)>>>;
        static CACHE: OnceLock<Cache> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let key = (family.to_ascii_lowercase(), weight, italic);
        if let Some(hit) = cache.lock().ok()?.get(&key) {
            return hit.clone();
        }
        #[cfg(windows)]
        let found = windows_impl::find(family, weight, italic);
        #[cfg(target_os = "macos")]
        let found = mac_impl::find(family, weight, italic);
        if let Ok(mut c) = cache.lock() {
            c.insert(key, found.clone());
        }
        found
    }
    #[cfg(not(all(any(windows, target_os = "macos"), feature = "system-fonts")))]
    {
        let _ = (family, weight, italic);
        None
    }
}

#[cfg(all(windows, feature = "system-fonts"))]
mod windows_impl {

    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWriteCreateFactory, IDWriteFactory,
        IDWriteFontCollection, IDWriteFontFile, IDWriteLocalFontFileLoader,
    };
    use windows::core::{BOOL, Interface, PCWSTR};

    pub fn find(family: &str, weight: u16, italic: bool) -> Option<(String, u32)> {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let mut coll: Option<IDWriteFontCollection> = None;
            factory.GetSystemFontCollection(&mut coll, false).ok()?;
            let coll = coll?;
            let wide: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
            let mut index = 0u32;
            let mut exists = BOOL(0);
            coll.FindFamilyName(PCWSTR(wide.as_ptr()), &mut index, &mut exists)
                .ok()?;
            if !exists.as_bool() {
                return None;
            }
            let fam = coll.GetFontFamily(index).ok()?;
            let style = if italic {
                DWRITE_FONT_STYLE_ITALIC
            } else {
                DWRITE_FONT_STYLE_NORMAL
            };
            let font = fam
                .GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STRETCH_NORMAL,
                    style,
                )
                .ok()?;
            let face = font.CreateFontFace().ok()?;
            let mut n = 0u32;
            face.GetFiles(&mut n, None).ok()?;
            if n == 0 {
                return None;
            }
            let mut files: Vec<Option<IDWriteFontFile>> = vec![None; n as usize];
            face.GetFiles(&mut n, Some(files.as_mut_ptr())).ok()?;
            let file = files.into_iter().next()??;
            let mut key: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut key_size = 0u32;
            file.GetReferenceKey(
                &mut key as *mut _ as *mut *mut core::ffi::c_void,
                &mut key_size,
            )
            .ok()?;
            let loader = file.GetLoader().ok()?;
            let local: IDWriteLocalFontFileLoader = loader.cast().ok()?;
            let len = local.GetFilePathLengthFromKey(key, key_size).ok()?;
            let mut buf = vec![0u16; len as usize + 1];
            local.GetFilePathFromKey(key, key_size, &mut buf).ok()?;
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            Some((path, face.GetIndex()))
        }
    }
}

/// CoreText: the faces of a family (`CTFontDescriptorCreateMatchingFontDescriptors` with the family
/// name mandatory, so no other family stands in), the one nearest the weight and slant, and its
/// file. In a collection (.ttc) the face index is found by the face's PostScript name.
#[cfg(all(target_os = "macos", feature = "system-fonts"))]
mod mac_impl {
    use std::ffi::c_void;

    type CFTypeRef = *const c_void;

    const NUMBER_SINT32: isize = 3;
    const NUMBER_FLOAT64: isize = 6;
    const UTF8: u32 = 0x0800_0100;
    // CTFontSymbolicTraits
    const ITALIC_TRAIT: u32 = 1 << 0;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: u8;
        static kCFTypeDictionaryValueCallBacks: u8;
        static kCFTypeSetCallBacks: u8;
        fn CFRelease(cf: CFTypeRef);
        fn CFStringCreateWithBytes(
            alloc: CFTypeRef,
            bytes: *const u8,
            len: isize,
            encoding: u32,
            external: u8,
        ) -> CFTypeRef;
        fn CFStringGetCString(s: CFTypeRef, buffer: *mut u8, size: isize, encoding: u32) -> u8;
        fn CFDictionaryCreate(
            alloc: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            n: isize,
            kcb: *const c_void,
            vcb: *const c_void,
        ) -> CFTypeRef;
        fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFSetCreate(
            alloc: CFTypeRef,
            values: *const CFTypeRef,
            n: isize,
            cb: *const c_void,
        ) -> CFTypeRef;
        fn CFArrayGetCount(array: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CFTypeRef, i: isize) -> CFTypeRef;
        fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
        fn CFURLGetFileSystemRepresentation(
            url: CFTypeRef,
            resolve: u8,
            buffer: *mut u8,
            size: isize,
        ) -> u8;
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        static kCTFontFamilyNameAttribute: CFTypeRef;
        static kCTFontNameAttribute: CFTypeRef;
        static kCTFontTraitsAttribute: CFTypeRef;
        static kCTFontURLAttribute: CFTypeRef;
        static kCTFontWeightTrait: CFTypeRef;
        static kCTFontSymbolicTrait: CFTypeRef;
        fn CTFontDescriptorCreateWithAttributes(attributes: CFTypeRef) -> CFTypeRef;
        fn CTFontDescriptorCreateMatchingFontDescriptors(
            descriptor: CFTypeRef,
            mandatory: CFTypeRef,
        ) -> CFTypeRef;
        fn CTFontDescriptorCopyAttribute(descriptor: CFTypeRef, attribute: CFTypeRef) -> CFTypeRef;
    }

    /// Releases a CF object at the end of a scope.
    struct Owned(CFTypeRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn cf_string(s: &str) -> Owned {
        Owned(unsafe {
            CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0)
        })
    }

    fn rust_string(s: CFTypeRef) -> Option<String> {
        if s.is_null() {
            return None;
        }
        let mut buf = vec![0u8; 1024];
        if unsafe { CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, UTF8) } == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0)?;
        String::from_utf8(buf[..end].to_vec()).ok()
    }

    /// CoreText's weight (-1..1) as CSS (100..900), after Apple's NSFontWeight values.
    fn css_weight(ct: f64) -> u16 {
        const TABLE: [(f64, u16); 9] = [
            (-0.8, 100),
            (-0.6, 200),
            (-0.4, 300),
            (0.0, 400),
            (0.23, 500),
            (0.3, 600),
            (0.4, 700),
            (0.56, 800),
            (0.62, 900),
        ];
        TABLE
            .iter()
            .min_by(|a, b| (a.0 - ct).abs().total_cmp(&(b.0 - ct).abs()))
            .map_or(400, |t| t.1)
    }

    /// A face: its file, PostScript name, CSS weight and slant.
    struct Candidate {
        path: String,
        postscript: Option<String>,
        weight: u16,
        italic: bool,
    }

    fn candidate(descriptor: CFTypeRef) -> Option<Candidate> {
        unsafe {
            let url = Owned(CTFontDescriptorCopyAttribute(
                descriptor,
                kCTFontURLAttribute,
            ));
            if url.0.is_null() {
                return None;
            }
            let mut buf = vec![0u8; 4096];
            if CFURLGetFileSystemRepresentation(url.0, 1, buf.as_mut_ptr(), buf.len() as isize) == 0
            {
                return None;
            }
            let end = buf.iter().position(|&b| b == 0)?;
            let path = String::from_utf8(buf[..end].to_vec()).ok()?;
            let name = Owned(CTFontDescriptorCopyAttribute(
                descriptor,
                kCTFontNameAttribute,
            ));
            let postscript = rust_string(name.0);
            let (mut weight, mut italic) = (400, false);
            let traits = Owned(CTFontDescriptorCopyAttribute(
                descriptor,
                kCTFontTraitsAttribute,
            ));
            if !traits.0.is_null() {
                let w = CFDictionaryGetValue(traits.0, kCTFontWeightTrait);
                let mut value = 0f64;
                if !w.is_null()
                    && CFNumberGetValue(w, NUMBER_FLOAT64, &mut value as *mut f64 as *mut c_void)
                        != 0
                {
                    weight = css_weight(value);
                }
                let s = CFDictionaryGetValue(traits.0, kCTFontSymbolicTrait);
                let mut symbolic = 0i32;
                if !s.is_null()
                    && CFNumberGetValue(s, NUMBER_SINT32, &mut symbolic as *mut i32 as *mut c_void)
                        != 0
                {
                    italic = symbolic as u32 & ITALIC_TRAIT != 0;
                }
            }
            Some(Candidate {
                path,
                postscript,
                weight,
                italic,
            })
        }
    }

    /// The index of the face named `postscript` in a collection file (0 for a single font).
    fn face_index(path: &str, postscript: Option<&str>) -> u32 {
        let lower = path.to_ascii_lowercase();
        if !(lower.ends_with(".ttc") || lower.ends_with(".otc")) {
            return 0;
        }
        let (Some(wanted), Ok(data)) = (postscript, std::fs::read(path)) else {
            return 0;
        };
        let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
        (0..count)
            .find(|&i| {
                ttf_parser::Face::parse(&data, i).is_ok_and(|face| {
                    face.names().into_iter().any(|n| {
                        n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME
                            && n.to_string().map_or_else(
                                // Legacy Mac names are not decoded; PostScript names are ASCII.
                                || n.name == wanted.as_bytes(),
                                |name| name == wanted,
                            )
                    })
                })
            })
            .unwrap_or(0)
    }

    pub fn find(family: &str, weight: u16, italic: bool) -> Option<(String, u32)> {
        unsafe {
            let name = cf_string(family);
            if name.0.is_null() {
                return None;
            }
            let keys = [kCTFontFamilyNameAttribute];
            let values = [name.0];
            let attributes = Owned(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &raw const kCFTypeDictionaryKeyCallBacks as *const c_void,
                &raw const kCFTypeDictionaryValueCallBacks as *const c_void,
            ));
            let descriptor = Owned(CTFontDescriptorCreateWithAttributes(attributes.0));
            let mandatory = Owned(CFSetCreate(
                std::ptr::null(),
                keys.as_ptr(),
                1,
                &raw const kCFTypeSetCallBacks as *const c_void,
            ));
            if descriptor.0.is_null() || mandatory.0.is_null() {
                return None;
            }
            let matches = Owned(CTFontDescriptorCreateMatchingFontDescriptors(
                descriptor.0,
                mandatory.0,
            ));
            if matches.0.is_null() {
                return None;
            }
            let best = (0..CFArrayGetCount(matches.0))
                .filter_map(|i| candidate(CFArrayGetValueAtIndex(matches.0, i)))
                .min_by_key(|c| {
                    (c.italic != italic) as u32 * 10_000
                        + (c.weight as i32 - weight as i32).unsigned_abs()
                })?;
            let index = face_index(&best.path, best.postscript.as_deref());
            Some((best.path, index))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "macos", feature = "system-fonts"))]
    #[test]
    fn menlo_bold_uses_a_different_face() {
        let (regular_path, regular) = find_system_font("Menlo", 400, false).unwrap();
        let (bold_path, bold) = find_system_font("Menlo", 700, false).unwrap();
        assert_eq!(regular_path, bold_path);
        assert_ne!(regular, bold);
        let data = std::fs::read(bold_path).unwrap();
        let face = ttf_parser::Face::parse(&data, bold).unwrap();
        assert!(face.is_bold());
        assert_eq!(face.weight().to_number(), 700);
    }

    #[test]
    fn fallbacks_for_japanese_start_with_a_japanese_font_after_the_latin_one() {
        let v = fallback_families(Generic::SansSerif, Some("ja"));
        if cfg!(windows) {
            assert_eq!(v[0], "Segoe UI");
            assert_eq!(v[1], "Yu Gothic UI");
        }
        assert!(!v.is_empty());
    }

    #[cfg(all(windows, feature = "system-fonts"))]
    #[test]
    fn finds_segoe_ui_on_windows() {
        let (path, _) =
            find_system_font("Segoe UI", 400, false).expect("Segoe UI is part of Windows");
        assert!(
            path.to_ascii_lowercase().ends_with(".ttf")
                || path.to_ascii_lowercase().ends_with(".ttc"),
            "{path}"
        );
        assert!(find_system_font("No Such Family 12345", 400, false).is_none());
    }
}
