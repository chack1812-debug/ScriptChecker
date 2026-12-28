use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

pub(crate) fn font_candidates(windows: bool) -> Vec<(String, PathBuf)> {
    let list: Vec<(&str, String)> = if windows {
        ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]
            .iter()
            .map(|n| (*n, format!(r"C:\Windows\Fonts\{n}")))
            .collect()
    } else {
        vec![
            (
                "NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".to_owned(),
            ),
            (
                "NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc".to_owned(),
            ),
            (
                "ipaexg.ttf",
                "/usr/share/fonts/opentype/ipaexfont-gothic/ipaexg.ttf".to_owned(),
            ),
            (
                "ipag.ttf",
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf".to_owned(),
            ),
        ]
    };
    list.into_iter()
        .map(|(n, p)| (n.to_owned(), PathBuf::from(p)))
        .collect()
}

pub fn install_japanese_font(ctx: &egui::Context) -> Result<(), String> {
    let candidates = font_candidates(cfg!(windows));
    let mut found = candidates
        .iter()
        .find_map(|(name, path)| std::fs::read(path).ok().map(|bytes| (name.clone(), bytes)));
    if found.is_none() && !cfg!(windows) {
        found = fc_match_font();
    }
    let (name, bytes) = found.ok_or_else(|| {
        let tried = candidates
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let hint = if cfg!(windows) {
            ""
        } else {
            " (fonts-noto-cjk を入れてください)"
        };
        format!("日本語フォントが見つかりません: {tried}{hint}")
    })?;
    let mut definitions = egui::FontDefinitions::default();
    definitions
        .font_data
        .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        definitions
            .families
            .entry(family)
            .or_default()
            .insert(0, name.clone());
    }
    ctx.set_fonts(definitions);
    Ok(())
}

/// `fc-match -f '%{family}|%{file}'` の出力から、日本語フォントのパスだけを取り出す。
/// 非 CJK のフォールバック(DejaVu など)は None。
pub(crate) fn parse_fc_match(output: &str) -> Option<PathBuf> {
    let (family, file) = output.trim().split_once('|')?;
    let file = file.trim();
    let is_japanese = ["CJK", "Gothic", "ゴシック"]
        .iter()
        .any(|key| family.contains(key));
    (is_japanese && !file.is_empty()).then(|| PathBuf::from(file))
}

fn fc_match_font() -> Option<(String, Vec<u8>)> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{family}|%{file}", "Noto Sans CJK JP:lang=ja"])
        .output()
        .ok()?;
    let path = parse_fc_match(&String::from_utf8(out.stdout).ok()?)?;
    let bytes = std::fs::read(&path).ok()?;
    Some((path.to_string_lossy().into_owned(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_candidates_keep_current_order() {
        let c = font_candidates(true);
        let names: Vec<&str> = c.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]);
        for (n, p) in &c {
            assert!(
                p.to_string_lossy()
                    .ends_with(&format!(r"C:\Windows\Fonts\{n}"))
            );
        }
    }

    #[test]
    fn linux_candidates_prefer_noto_cjk() {
        let c = font_candidates(false);
        assert_eq!(
            c[0].1,
            std::path::PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc")
        );
    }

    #[test]
    fn linux_candidates_include_ipa_fallback() {
        let c = font_candidates(false);
        assert!(c.iter().any(|(_, p)| {
            let s = p.to_string_lossy();
            s.contains("ipaexg.ttf")
        }));
        assert!(
            c.iter()
                .any(|(_, p)| p.to_string_lossy().contains("ipag.ttf"))
        );
    }

    #[test]
    fn parse_fc_match_accepts_cjk_family() {
        let out = "Noto Sans CJK JP,Noto Sans CJK JP Regular|/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc";
        assert_eq!(
            parse_fc_match(out),
            Some(PathBuf::from(
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
            ))
        );
        assert!(
            parse_fc_match("IPAexGothic|/usr/share/fonts/opentype/ipaexfont-gothic/ipaexg.ttf")
                .is_some()
        );
    }

    #[test]
    fn parse_fc_match_rejects_non_cjk_fallback() {
        assert_eq!(
            parse_fc_match("DejaVu Sans|/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
            None
        );
        assert_eq!(parse_fc_match(""), None);
        assert_eq!(parse_fc_match("garbage"), None);
    }

    #[test]
    fn linux_candidates_have_no_windows_paths() {
        assert!(
            font_candidates(false)
                .iter()
                .all(|(_, p)| !p.to_string_lossy().contains(r"C:\"))
        );
    }
}
