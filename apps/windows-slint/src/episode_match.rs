use super::Hit;
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
macro_rules! re {
    ($name:ident,$pat:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}
re!(
    SEASON,
    r"(?i)(?:^|[^a-z])s(?:eason)?[ ._-]*(\d{1,2})(?:[^0-9]|$)|第\s*([零一二三四五六七八九十两\d]+)\s*[季期]|(?:^|[^a-z])([iv]{2,4})(?:[^a-z]|$)|(Ⅱ|Ⅲ|Ⅳ)"
);
re!(
    EXPLICIT,
    r"(?i)(?:s\d{1,2}[ ._-]*|^|[^a-z])e(?:p(?:isode)?)?[ ._-]*(\d{1,3})(?:v\d+)?(?:[^0-9]|$)|第\s*(\d{1,3})\s*[集话話]|(?:^|[^0-9])\d{1,2}x(\d{1,3})(?:[^0-9]|$)"
);
re!(PAIR, r"(?i)(?:^|[ ._\[-])(\d{1,2})x\d{1,3}(?:[^0-9]|$)");
re!(BRACKET, r"(?i)[\[【](\d{1,3})(?:v\d+)?(?:[\]】( ]|$)");
re!(
    LOOSE,
    r"(?i)(?:^|[ _\-.]|成品)(\d{1,3})(?:v\d+)?(?:$|[ _\-.()\[])"
);
re!(
    EXTRA,
    r"(?i)(?:^|[^a-z])(?:nc[ ._-]*(?:op|ed|ver)|oad|ova|sp|pv|cm|op|ed)(?:$|[^a-z])|特典|映像特典"
);
re!(GROUP, r"^\s*(?:\[[^\]]+\]\s*)+");
re!(
    EP_MARK,
    r"(?i)(?:\[\d{1,3}(?:v\d+)?\]|[ ._-]+s\d{1,2}e\d+|[ ._-]+(?:ep)?\d{2,3}(?:v\d+)?[ ._(-])"
);
re!(
    SIMPLIFIED,
    r"(?i)简|簡|[._\[\- ](?:jpsc|sc|chs|zh[-_.]?(?:cn|hans))(?:[^a-z]|$)"
);
re!(
    TRAD,
    r"(?i)繁|[._\[\- ](?:jptc|tc|cht|zh[-_.]?(?:tw|hant))(?:[^a-z]|$)"
);
fn number(s: &str) -> Option<u32> {
    match s.to_lowercase().as_str() {
        "零" => Some(0),
        "一" => Some(1),
        "二" | "两" | "ii" | "Ⅱ" => Some(2),
        "三" | "iii" | "Ⅲ" => Some(3),
        "四" | "iv" | "Ⅳ" => Some(4),
        "五" => Some(5),
        "六" => Some(6),
        "七" => Some(7),
        "八" => Some(8),
        "九" => Some(9),
        "十" => Some(10),
        _ => s.parse().ok(),
    }
}
fn first(re: &Regex, n: &str) -> Option<u32> {
    re.captures(n)?
        .iter()
        .skip(1)
        .flatten()
        .find_map(|m| number(m.as_str()))
}
fn key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
pub fn file_title(file: &str) -> String {
    let base = file.rsplit(['\\', '/']).next().unwrap_or("");
    let clean = GROUP.replace(base, "");
    let Some(marker) = EP_MARK.find(&clean) else {
        return String::new();
    };
    let name = clean[..marker.start()]
        .split(['~', '～', '(', '['])
        .next()
        .unwrap_or("")
        .trim()
        .replace(['.', '_'], " ");
    if name.len() > 150 || name.contains(['?', '|', ':', '&', '=']) {
        String::new()
    } else {
        name.trim().to_owned()
    }
}

impl Hit {
    pub fn label(&self) -> String {
        let raw = self.lang.to_lowercase();
        let a = if raw.is_empty() || raw == "其他" {
            self.name.to_lowercase()
        } else {
            format!(" {raw} ")
        };
        let mut parts = Vec::new();
        if SIMPLIFIED.is_match(&a) {
            parts.push("简中")
        }
        if TRAD.is_match(&a) {
            parts.push("繁中")
        }
        if raw == "zh" {
            parts.push("中文")
        }
        if JA.is_match(&a) {
            parts.push("日语")
        }
        if EN.is_match(&a) {
            parts.push("英语")
        }
        if KO.is_match(&a) {
            parts.push("韩语")
        }
        if parts.is_empty() {
            if raw.is_empty() {
                "未标注".into()
            } else {
                raw
            }
        } else {
            parts.join("+")
        }
    }
    pub fn accepts(&self, idx: i32) -> bool {
        let label = self.label();
        match idx {
            1 => label.contains("简中"),
            2 => label.contains("繁中"),
            3 => label.contains('+'),
            4 => label == "日语",
            5 => label == "英语",
            6 => label == "韩语",
            7 => {
                !label.contains('+')
                    && !matches!(label.as_str(), "简中" | "繁中" | "日语" | "英语" | "韩语")
            }
            _ => true,
        }
    }
}
re!(
    JA,
    r"(?i)日语|日文|日語|中日|(?:^|[^a-z])(?:ja|jp|jpn|japanese|jpsc|jptc)(?:$|[^a-z])"
);
re!(
    EN,
    r"(?i)英语|英文|英語|中英|(?:^|[^a-z])(?:en|eng|english)(?:$|[^a-z])"
);
re!(
    KO,
    r"(?i)韩语|韩文|(?:^|[^a-z])(?:ko|kor|korean)(?:$|[^a-z])"
);

// Prefer a matching runtime. Keep unknown lengths ahead of clearly truncated copies.
pub fn prefer_complete(hits: &mut Vec<Hit>, seconds: f32) {
    let target = (seconds * 1000.) as u64;
    hits.sort_by_key(|h| {
        let diff = h.millis.abs_diff(target);
        if target == 0 {
            (0, u64::MAX - h.millis)
        } else if h.millis == 0 {
            (1, u64::from(!h.lang.contains('&')))
        } else if diff <= target / 20 {
            (0, diff)
        } else {
            (2, diff)
        }
    });
    let mut seen = HashSet::new();
    hits.retain(|h| seen.insert((h.name.to_lowercase(), h.label())));
}
pub fn same(name: &str, file: &str) -> bool {
    let stem = file.rsplit_once('.').map_or(file, |p| p.0);
    !stem.is_empty()
        && name
            .to_lowercase()
            .starts_with(&format!("{}.", stem.to_lowercase()))
}
pub fn filter(hits: &mut Vec<Hit>, season: u32, ep: u32, titles: &str, file: &str) {
    let mut keys = Vec::new();
    for t in titles.split('|') {
        let short = t.split(['~', '～', '：', ':', '(']).next().unwrap_or("");
        let k = key(short);
        if k.chars().count() >= 2 {
            keys.push(k);
        }
    }
    let mut seen = HashSet::new();
    let mut ranked = vec![];
    for h in hits.drain(..) {
        let n = h.name.as_str();
        let exact = same(n, file);
        let listed_season = first(&SEASON, n).or_else(|| first(&PAIR, n));
        let listed_ep = first(&EXPLICIT, n)
            .or_else(|| first(&BRACKET, n))
            .or_else(|| first(&LOOSE, n));
        if listed_season.is_some_and(|s| s != season) || listed_ep.is_some_and(|e| e != ep) {
            continue;
        }
        if !exact && EXTRA.is_match(n) {
            continue;
        }
        let norm = key(n);
        let named = keys.iter().any(|k| norm.contains(k));
        if !exact && !named && !keys.is_empty() {
            continue;
        }
        if !seen.insert((norm, h.label())) {
            continue;
        }
        let tier = if exact {
            0
        } else if listed_ep == Some(ep) && listed_season == Some(season) {
            1
        } else if listed_ep == Some(ep) && season == 1 {
            2
        } else {
            3
        };
        let lang = match h.label().as_str() {
            x if x.contains("简中") => 0,
            x if x.contains("繁中") => 1,
            _ => 2,
        };
        ranked.push(((tier == 3, !exact, lang, tier), h));
    }
    ranked.sort_by_key(|r| r.0);
    let known = ranked.iter().any(|r| !r.0.0);
    for (rank, mut h) in ranked {
        if rank.0 && known {
            continue;
        }
        if rank.0 {
            h.name = format!("季集待核对 · {}", h.name)
        }
        hits.push(h);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn check(s: u32, names: &[&str]) -> Vec<String> {
        let mut hits: Vec<_> = names
            .iter()
            .map(|n| Hit {
                name: n.to_string(),
                url: String::new(),
                ext: "ass".into(),
                ..Default::default()
            })
            .collect();
        filter(
            &mut hits,
            s,
            2,
            "示例剧集|Example Series",
            "[Group] Example Series [02].strm",
        );
        hits.into_iter().map(|h| h.name).collect()
    }
    #[test]
    fn strict() {
        let bad = [
            "示例剧集 S02E02",
            "示例剧集 S01E07",
            "示例剧集S2 EP09",
            "示例剧集 第二季 02",
            "Example Series II 02",
            "Example Series - 11v2",
            "Example Series [02(NC Ver.)]",
            "示例剧集成品01.ass",
            "Example Series 2x02",
            "unrelated 02",
            "示例剧集 第12话",
        ];
        assert!(check(1, &bad).is_empty());
        assert_eq!(
            check(2, &["示例剧集 S02E02", "示例剧集 S01E02", "示例剧集 02"]),
            ["示例剧集 S02E02"]
        );
    }
    #[test]
    fn rank() {
        let r = check(
            1,
            &[
                "示例剧集 第2集",
                "示例剧集 S01E02",
                "[Group] Example Series [02].JPSC.ass",
                "Example Series [02v2]",
                "示例剧集 1080p",
            ],
        );
        assert_eq!(r.len(), 4);
        assert!(r[0].ends_with(".JPSC.ass"));
        assert_eq!(
            file_title("[Group] Example Series ~Example~ [02][HEVC].strm"),
            "Example Series"
        );
    }
}

#[test]
fn runtime_and_filters() {
    let mut hits = vec![467000, 0, 1421000, 2200000]
        .into_iter()
        .map(|millis| Hit {
            name: "Example.ass".into(),
            millis,
            lang: "简体&日语".into(),
            ..Default::default()
        })
        .collect();
    prefer_complete(&mut hits, 1422.);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].millis, 1421000);
    assert!(hits[0].accepts(1) && hits[0].accepts(3) && !hits[0].accepts(4));
    assert!(
        Hit {
            lang: "ja".into(),
            ..Default::default()
        }
        .accepts(4)
    );
    assert!(
        Hit {
            lang: "en".into(),
            ..Default::default()
        }
        .accepts(5)
    );
}

impl Hit {
    pub fn heading(&self, query: &str) -> String {
        let (title, _, _) = super::providers::parse(query);
        if self.web().is_some() {
            return format!("网页搜索 · {title}");
        }
        if self.name.starts_with("季集待核对") {
            return format!("待核对 · {title}");
        }
        let season = first(&SEASON, &self.name).or_else(|| first(&PAIR, &self.name));
        let episode = first(&EXPLICIT, &self.name)
            .or_else(|| first(&BRACKET, &self.name))
            .or_else(|| {
                (title != query)
                    .then(|| first(&LOOSE, &self.name))
                    .flatten()
            });
        match (season, episode) {
            (Some(s), Some(e)) => format!("S{s:02}E{e:02}  {title}"),
            (None, Some(e)) => format!("第 {e:02} 集  {title}"),
            (Some(s), None) => format!("第 {s:02} 季  {title}"),
            _ => title.to_owned(),
        }
    }
}
#[test]
fn result_summary() {
    let hit = Hit {
        name: "[Team] Example.S02E04.en.srt".into(),
        ext: "srt".into(),
        millis: 1422000,
        ..Default::default()
    };
    assert_eq!(hit.heading("示例剧集 S01E02"), "S02E04  示例剧集");
    assert_eq!(hit.details(""), "英语 · SRT · 23:42");
}

#[test]
fn same_name_distinct_languages() {
    let mut hits: Vec<_> = ["日语", "英语", "日语"]
        .into_iter()
        .map(|l| Hit {
            name: "Example S01E02.srt".into(),
            lang: l.into(),
            ..Default::default()
        })
        .collect();
    prefer_complete(&mut hits, 1200.);
    filter(&mut hits, 1, 2, "Example", "");
    assert_eq!(hits.len(), 2);
}
