use egui::{Context, FontData, FontDefinitions, FontFamily};
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    En,
    Ar,
}

impl Language {
    pub fn is_rtl(self) -> bool {
        self == Language::Ar
    }
}

/// Loads a Windows system font with Arabic glyph coverage (Segoe UI -> Tahoma -> Arial)
/// so egui renders Arabic cleanly with zero bundled font bloat.
pub fn setup_fonts(ctx: &Context) {
    const DISPLAY_CANDIDATES: &[&str] = &[
        "C:\\Windows\\Fonts\\SegUIVar.ttf",
        "C:\\Windows\\Fonts\\seguisb.ttf",
    ];
    const CANDIDATES: &[&str] = &[
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ];
    let mut loaded: Option<Vec<u8>> = None;
    for path in CANDIDATES {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                loaded = Some(bytes);
                break;
            }
        }
    }
    let Some(bytes) = loaded else {
        return;
    };

    let mut fonts = FontDefinitions::default();
    for path in DISPLAY_CANDIDATES {
        if let Ok(dbytes) = fs::read(path) {
            if !dbytes.is_empty() {
                fonts
                    .font_data
                    .insert("prism_display".to_owned(), Arc::new(FontData::from_owned(dbytes)));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.insert(0, "prism_display".to_owned());
                }
                break;
            }
        }
    }
    fonts
        .font_data
        .insert("win_ui_ar".to_owned(), Arc::new(FontData::from_owned(bytes)));
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        fam.push("win_ui_ar".to_owned());
    }
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
        fam.push("win_ui_ar".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Returns localized display text. Arabic text is automatically shaped into
/// connected presentation forms and ordered visually RTL for egui.
pub fn tr(lang: Language, en: &str, ar: &str) -> String {
    match lang {
        Language::En => en.to_string(),
        Language::Ar => shape_rtl(ar),
    }
}

/// Shapes Arabic letters into connected Unicode Presentation Forms-B and
/// reverses Arabic lines visually while keeping Latin/ASCII/numeric runs upright.
pub fn shape_rtl(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    if !chars.iter().any(|c| is_arabic_base(*c) || is_arabic_mark(*c)) {
        return input.to_string();
    }

    // Step 1: Shape each Arabic letter based on its neighboring joining letters.
    let mut shaped: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if is_arabic_mark(ch) {
            shaped.push(ch);
            i += 1;
            continue;
        }

        // Check Lam + Alef ligature
        if ch == '\u{0644}' {
            let mut j = i + 1;
            while j < chars.len() && is_arabic_mark(chars[j]) {
                j += 1;
            }
            if j < chars.len() {
                if let Some((lig_iso, lig_fin)) = lam_alef_forms(chars[j]) {
                    let prev_joins = prev_non_mark(&chars, i)
                        .map(can_join_left)
                        .unwrap_or(false);
                    shaped.push(if prev_joins { lig_fin } else { lig_iso });
                    i = j + 1;
                    continue;
                }
            }
        }

        if let Some(forms) = arabic_forms(ch) {
            let prev_joins = prev_non_mark(&chars, i)
                .map(can_join_left)
                .unwrap_or(false);
            let next_joins = next_non_mark(&chars, i)
                .map(can_join_right)
                .unwrap_or(false);

            let has_left = forms.2 != '\0' && forms.3 != '\0';
            let use_prev = prev_joins && forms.1 != '\0';
            let use_next = next_joins && has_left;

            let glyph = match (use_prev, use_next) {
                (true, true) => forms.3,  // medial
                (true, false) => forms.1, // final
                (false, true) => forms.2, // initial
                (false, false) => forms.0, // isolated
            };
            shaped.push(glyph);
        } else {
            shaped.push(ch);
        }
        i += 1;
    }

    // Step 2: Reorder visually RTL while keeping contiguous ASCII/Latin/digit runs LTR.
    let mut out = String::with_capacity(shaped.len() * 2);
    for (line_idx, line) in shaped
        .split(|c| *c == '\n')
        .enumerate()
    {
        if line_idx > 0 {
            out.push('\n');
        }
        let mut rev_tokens: Vec<String> = Vec::new();
        let mut idx = 0;
        while idx < line.len() {
            let c = line[idx];
            if is_ltr_token_char(c) {
                let start = idx;
                idx += 1;
                while idx < line.len() && is_ltr_token_char(line[idx]) {
                    idx += 1;
                }
                let tok: String = line[start..idx].iter().collect();
                rev_tokens.push(tok);
            } else {
                rev_tokens.push(mirror_bracket(c).to_string());
                idx += 1;
            }
        }
        rev_tokens.reverse();
        for tok in rev_tokens {
            out.push_str(&tok);
        }
    }
    out
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    }
}

fn is_ltr_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_' | '/' | ':' | '%')
}

fn is_arabic_mark(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}')
}

fn is_arabic_base(c: char) -> bool {
    arabic_forms(c).is_some()
}

fn prev_non_mark(chars: &[char], idx: usize) -> Option<char> {
    let mut k = idx;
    while k > 0 {
        k -= 1;
        if !is_arabic_mark(chars[k]) {
            return Some(chars[k]);
        }
    }
    None
}

fn next_non_mark(chars: &[char], idx: usize) -> Option<char> {
    let mut k = idx + 1;
    while k < chars.len() {
        if !is_arabic_mark(chars[k]) {
            return Some(chars[k]);
        }
        k += 1;
    }
    None
}

fn can_join_left(c: char) -> bool {
    if c == '\u{0640}' {
        return true; // tatweel
    }
    arabic_forms(c)
        .map(|f| f.2 != '\0' && f.3 != '\0')
        .unwrap_or(false)
}

fn can_join_right(c: char) -> bool {
    if c == '\u{0640}' {
        return true;
    }
    arabic_forms(c).map(|f| f.1 != '\0').unwrap_or(false)
}

fn lam_alef_forms(alef: char) -> Option<(char, char)> {
    match alef {
        '\u{0622}' => Some(('\u{FEF5}', '\u{FEF6}')), // لآ
        '\u{0623}' => Some(('\u{FEF7}', '\u{FEF8}')), // لأ
        '\u{0625}' => Some(('\u{FEF9}', '\u{FEFA}')), // لإ
        '\u{0627}' => Some(('\u{FEFB}', '\u{FEFC}')), // لا
        _ => None,
    }
}

/// (isolated, final, initial, medial) — '\0' means form does not join on that side.
fn arabic_forms(c: char) -> Option<(char, char, char, char)> {
    let f = match c {
        '\u{0621}' => ('\u{FE80}', '\0', '\0', '\0'),         // ء
        '\u{0622}' => ('\u{FE81}', '\u{FE82}', '\0', '\0'),    // آ
        '\u{0623}' => ('\u{FE83}', '\u{FE84}', '\0', '\0'),    // أ
        '\u{0624}' => ('\u{FE85}', '\u{FE86}', '\0', '\0'),    // ؤ
        '\u{0625}' => ('\u{FE87}', '\u{FE88}', '\0', '\0'),    // إ
        '\u{0626}' => ('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}'), // ئ
        '\u{0627}' => ('\u{FE8D}', '\u{FE8E}', '\0', '\0'),    // ا
        '\u{0628}' => ('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}'), // ب
        '\u{0629}' => ('\u{FE93}', '\u{FE94}', '\0', '\0'),    // ة
        '\u{062A}' => ('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}'), // ت
        '\u{062B}' => ('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}'), // ث
        '\u{062C}' => ('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}'), // ج
        '\u{062D}' => ('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}'), // ح
        '\u{062E}' => ('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}'), // خ
        '\u{062F}' => ('\u{FEA9}', '\u{FEAA}', '\0', '\0'),    // د
        '\u{0630}' => ('\u{FEAB}', '\u{FEAC}', '\0', '\0'),    // ذ
        '\u{0631}' => ('\u{FEAD}', '\u{FEAE}', '\0', '\0'),    // ر
        '\u{0632}' => ('\u{FEAF}', '\u{FEB0}', '\0', '\0'),    // ز
        '\u{0633}' => ('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}'), // س
        '\u{0634}' => ('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}'), // ش
        '\u{0635}' => ('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}'), // ص
        '\u{0636}' => ('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}'), // ض
        '\u{0637}' => ('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}'), // ط
        '\u{0638}' => ('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}'), // ظ
        '\u{0639}' => ('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}'), // ع
        '\u{063A}' => ('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}'), // غ
        '\u{0641}' => ('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}'), // ف
        '\u{0642}' => ('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}'), // ق
        '\u{0643}' => ('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}'), // ك
        '\u{0644}' => ('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}'), // ل
        '\u{0645}' => ('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}'), // م
        '\u{0646}' => ('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}'), // ن
        '\u{0647}' => ('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}'), // ه
        '\u{0648}' => ('\u{FEED}', '\u{FEEE}', '\0', '\0'),    // و
        '\u{0649}' => ('\u{FEEF}', '\u{FEF0}', '\0', '\0'),    // ى
        '\u{064A}' => ('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}'), // ي
        _ => return None,
    };
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_connected_arabic_and_keeps_latin_ltr() {
        let s = shape_rtl("إضافة لعبة");
        assert!(s.chars().any(|c| ('\u{FE80}'..='\u{FEFC}').contains(&c)));
        let mixed = shape_rtl("تشغيل Steam");
        assert!(mixed.contains("Steam"));
    }

    #[test]
    fn shapes_lam_alef_ligatures_and_mirrors_brackets() {
        let la = shape_rtl("لا يوجد تطابق");
        assert!(la.chars().any(|c| matches!(c, '\u{FEFB}' | '\u{FEFC}')));
        let opt = shape_rtl("أغلفة (اختياري)");
        assert!(opt.contains('(') && opt.contains(')'));
    }

    #[test]
    fn preserves_shortcuts_numbers_and_multiline() {
        let hk = shape_rtl("الاختصار: Alt+G\nيد التحكم: LB+RB+View 100%");
        let lines: Vec<&str> = hk.split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("Alt+G"));
        assert!(lines[1].contains("LB+RB+View"));
        assert!(lines[1].contains("100%"));
    }

    #[test]
    fn leaves_english_untouched() {
        assert_eq!(shape_rtl("Add Game"), "Add Game");
    }
}
