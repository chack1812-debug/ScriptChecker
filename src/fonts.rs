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

fn fc_match_font() -> Option<(String, Vec<u8>)> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "Noto Sans CJK JP"])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some((path.to_owned(), bytes))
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
            assert!(p.to_string_lossy().ends_with(&format!(r"C:\Windows\Fonts\{n}")));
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
            s.contains("IPAexGothic") || s.contains("ipag")
        }));
    }

    #[test]
    fn linux_candidates_have_no_windows_paths() {
        assert!(font_candidates(false).iter().all(|(_, p)| !p.to_string_lossy().contains(r"C:\")));
    }
}
