use super::{Hit, client, read};
use anyhow::{Result, ensure};
use reqwest::Url;
use scraper::{Html, Selector};
use serde_json::Value;
use std::collections::HashSet;

const CAT: &str = "https://www.subtitlecat.com/";
const SUB: &str = "https://subhd.tv/";
const AJ: &str = "https://subtitles.ajatt.top/";
const VAULT: &str = "https://api.subvault.tv/";

fn path(base: &str, q: &str) -> Result<String> {
    let mut url = Url::parse(base)?;
    url.path_segments_mut().unwrap().pop_if_empty().push(q);
    Ok(url.into())
}
fn link(base: &str, raw: &str, prefix: &str) -> Option<String> {
    let domain = Url::parse(base).ok()?;
    let u = domain.join(raw).ok()?;
    (u.origin() == domain.origin()
        && u.username().is_empty()
        && u.password().is_none()
        && u.path().starts_with(prefix))
    .then(|| u.into())
}
fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let r = client()?.get(url).send()?;
    if r.status().as_u16() == 404 && url.starts_with(VAULT) {
        return Ok(b"{}".to_vec());
    }
    read(r, limit)
}
fn page(url: &str) -> Result<Html> {
    Ok(Html::parse_document(&String::from_utf8_lossy(&get(
        url,
        8 << 20,
    )?)))
}
fn api(url: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&get(url, 4 << 20)?)?)
}
pub fn parse(q: &str) -> (&str, u32, u32) {
    let re = regex::Regex::new(r"(?i)^(.+?)\s+(?:S(\d{1,2})E|EP?)?(\d{1,3})$").unwrap();
    if let Some(c) = re.captures(q) {
        (
            c.get(1).unwrap().as_str(),
            c.get(2).and_then(|x| x.as_str().parse().ok()).unwrap_or(1),
            c[3].parse().unwrap_or(1),
        )
    } else {
        (q, 1, 1)
    }
}
fn priority(hits: &mut [Hit], ep: u32) {
    // Match episode markers, not a release revision such as 11v2 or a checksum.
    let pattern =
        format!(r"(?i)(?:^|[ ._\[-]|S[0-9]+E|EP?|第)0*{ep}(?:v[0-9]+)?(?:$|[ ._\]-]|集|話)");
    let episode = regex::Regex::new(&pattern).unwrap();
    hits.sort_by_key(|h| !episode.is_match(&h.name));
}
fn row(name: &str, url: String, ext: &str) -> Hit {
    Hit {
        name: name.into(),
        url,
        ext: ext.into(),
        ..Default::default()
    }
}
fn matches_title(name: &str, query: &str) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let n = norm(name);
    let q = norm(query);
    !q.is_empty() && n.contains(&q)
}
pub fn search(source: i32, q: &str) -> Result<Vec<Hit>> {
    let q = q.trim();
    ensure!(
        !q.is_empty()
            && q.len() < 512
            && !q.contains("://")
            && !q.contains('\\')
            && !q.contains('?'),
        "请填写片名"
    );
    let (title, s, e) = parse(q);
    let mut out = vec![];
    let mut seen = HashSet::new();
    match source {
        0 => return super::search(q),
        1 => {
            let url = path("https://subhd.tv/search/", title)?;
            for a in page(&url)?.select(&Selector::parse("a[href^='/a/']").unwrap()) {
                let Some(u) = link(SUB, a.attr("href").unwrap(), "/a/") else {
                    continue;
                };
                let name = a.text().collect::<String>().trim().to_owned();
                if name.is_empty() {
                    continue;
                }
                if let Some(prev) = out.last_mut().filter(|h: &&mut Hit| h.url == u) {
                    if !prev.name.contains(&name) {
                        prev.name.push_str(" · ");
                        prev.name.push_str(&name)
                    }
                } else if seen.insert(u.clone()) {
                    out.push(row(&name, u, &format!("subhd:{e}")))
                }
            }
            priority(&mut out, e);
            if out.is_empty() {
                out.push(row("前往 SubHD 核对搜索结果", url, &format!("subhd:{e}")))
            }
        }
        2 => {
            let mut url = Url::parse("https://www.subtitlecat.com/index.php")?;
            url.query_pairs_mut().append_pair("search", title);
            for a in page(url.as_str())?.select(&Selector::parse("a[href*='subs/']").unwrap()) {
                let Some(u) = link(CAT, a.attr("href").unwrap(), "/subs/") else {
                    continue;
                };
                let name = a.text().collect::<String>();
                if matches_title(&name, title) && seen.insert(u.clone()) {
                    out.push(row(name.trim(), u, "cat"))
                }
            }
            priority(&mut out, e);
            if out.is_empty() {
                out.push(row("站点未返回匹配项，打开网页搜索", url.into(), "web"))
            }
        }
        3 => {
            let shows = api(&path("https://api.subvault.tv/shows/search/", title)?)?;
            for show in shows["shows"].as_array().into_iter().flatten() {
                let (Some(id), Some(name)) = (show["id"].as_str(), show["name"].as_str()) else {
                    continue;
                };
                if id.chars().all(|c| c.is_ascii_alphanumeric()) {
                    out.push(row(
                        &format!("{name} S{s:02}E{e:02} · English"),
                        format!("{VAULT}subtitles/get/{id}/{s}/{e}/English"),
                        "vault",
                    ))
                }
            }
        }
        4 => {
            for a in page(AJ)?.select(&Selector::parse("a[href$='.html']").unwrap()) {
                let name = a.text().collect::<String>();
                if !matches_title(&name, title) {
                    continue;
                }
                let Some(u) = link(AJ, a.attr("href").unwrap(), "/") else {
                    continue;
                };
                if seen.insert(u.clone()) {
                    out.push(row(name.trim(), u, &format!("aj:{e}")))
                }
            }
            out.sort_by_key(|h| h.name.len());
        }
        _ => anyhow::bail!("未知字幕源"),
    }
    Ok(out)
}
pub fn expand(hit: &Hit) -> Result<Vec<Hit>> {
    let mut out = vec![];
    if hit.ext == "vault" {
        let r = api(&hit.url)?;
        for item in r["matchingSubtitles"].as_array().into_iter().flatten() {
            if item["completed"] != true {
                continue;
            }
            let Some(u) = item["downloadUri"]
                .as_str()
                .and_then(|x| link(VAULT, x, "/subtitles/download/"))
            else {
                continue;
            };
            out.push(row(
                &format!(
                    "{} · {}",
                    hit.name,
                    item["version"].as_str().unwrap_or("SRT")
                ),
                u,
                "srt",
            ))
        }
    } else if hit.ext == "cat" {
        for a in page(&hit.url)?.select(&Selector::parse("a[id^='download_'][href]").unwrap()) {
            let Some(u) = link(CAT, a.attr("href").unwrap(), "/subs/") else {
                continue;
            };
            if !u.to_lowercase().ends_with(".srt") {
                continue;
            }
            let lang = a.attr("id").unwrap().trim_start_matches("download_");
            let mut sub=row(&format!("{lang} · {}", hit.name), u, "srt");
            sub.lang=lang.to_owned();
            out.push(sub);
        }
        out.sort_by_key(|h| {
            if h.name.starts_with("zh") {
                0
            } else if h.name.starts_with("en") {
                1
            } else if h.name.starts_with("ja") {
                2
            } else {
                3
            }
        });
        out.push(row("打开原站查看其他语言", hit.url.clone(), "web"));
    } else if let Some(ep) = hit.ext.strip_prefix("aj:") {
        for a in page(&hit.url)?.select(&Selector::parse("a[download][href]").unwrap()) {
            let name = a.attr("download").unwrap();
            let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
                continue;
            }
            let Some(u) = link(
                "https://raw.githubusercontent.com/",
                a.attr("href").unwrap(),
                "/Ajatt-Tools/kitsunekko-mirror/",
            ) else {
                continue;
            };
            out.push(row(name, u, &ext));
        }
        priority(&mut out, ep.parse()?);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn episode() {
        let mut rows = [
            row("Show - 11v2 [ABC]", String::new(), "srt"),
            row("Show - 02v2 [ABC]", String::new(), "srt"),
        ];
        priority(&mut rows, 2);
        assert!(rows[0].name.contains("02v2"));
        assert_eq!(parse("Show S02E12"), ("Show", 2, 12));
        assert_eq!(parse("Show 02"), ("Show", 1, 2));
        assert!(!matches_title("other", "Show"));
        assert!(link(CAT, "//example.org/subs/f", "/subs/").is_none());
    }
}

pub fn aliases(original: &str, file: &str) -> String {
    let mut out = Vec::new();
    if !original.is_empty() && !original.contains(['/', '\\', '?', '|']) && original.len() < 200 {
        out.push(original.to_owned())
    }
    let stem = file.rsplit(['/', '\\']).next().unwrap_or("");
    let marker = regex::Regex::new(r"(?i)[ ._-]+(?:s\d{1,2}e\d+|\d{4}[._ ]|ep\d{1,3})").unwrap();
    if let Some(m) = marker.find(stem) {
        let name = stem[..m.start()].replace(['.', '_'], " ");
        if name.len() < 160
            && name
                .chars()
                .all(|x| x.is_alphanumeric() || " -:(),'".contains(x))
        {
            out.push(name);
        }
    }
    let anime=super::episode_match::file_title(file);
    if !anime.is_empty() && !out.contains(&anime){out.push(anime)}
    out.join("|")
}
pub fn multi(source: i32, q: &str, extra: &str, token: &str) -> Result<Vec<Hit>> {
    let mut parts = q.split('|').map(str::trim).filter(|s| !s.is_empty());
    let first = parts.next().ok_or(anyhow::anyhow!("请填写片名"))?;
    let (title, season, ep) = parse(first);
    let tail = &first[title.len()..];
    let mut queries = vec![first.to_owned()];
    for alt in parts
        .chain(extra.split('|'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !queries.iter().any(|x| parse(x).0.eq_ignore_ascii_case(alt)) && queries.len() < 3 {
            queries.push(format!("{alt}{tail}"));
        }
    }
    if source==0 && season==1 && !tail.is_empty() {
        let alt=format!("{title} {ep:02}");
        if !queries.contains(&alt){queries.push(alt)}
    }
    if source == 5 {
        ensure!(!token.trim().is_empty(), "请填写 Assrt Token");
        let mut rows = assrt("search", "q", title, token)?;
        if rows.is_empty() && queries.len() > 1 {
            rows = assrt("search", "q", parse(queries.last().unwrap()).0, token)?
        }
        priority(&mut rows, ep);
        return Ok(rows);
    }
    if source == 4 {
        queries.sort_by_key(|q| !q.is_ascii());
        queries.truncate(1);
    }
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut ok = false;
    std::thread::scope(|s| {
        let tasks: Vec<_> = queries
            .iter()
            .map(|x| s.spawn(move || search(source, x)))
            .collect();
        for task in tasks {
            if let Ok(Ok(group)) = task.join() {
                ok = true;
                for h in group {
                    if seen.insert(h.url.clone()) {
                        out.push(h)
                    }
                }
            }
        }
    });
    ensure!(ok, "搜索失败，请稍后重试");
    if out
        .iter()
        .any(|h| h.ext != "web" && !h.url.contains("/search/"))
    {
        out.retain(|h| h.ext != "web" && !h.url.contains("/search/"));
    } else {
        out.truncate(1)
    }
    if !tail.is_empty() {
        let marker = format!("s{season:02}e{ep:02}");
        priority(&mut out, ep);
        out.sort_by_key(|h| !h.name.to_lowercase().contains(&marker));
    }
    Ok(out)
}
pub fn assrt(action: &str, key: &str, value: &str, token: &str) -> Result<Vec<Hit>> {
    use std::{sync::Mutex, time::Instant};
    static RECENT: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    {
        let mut calls = RECENT.lock().unwrap();
        calls.retain(|t| t.elapsed().as_secs() < 60);
        ensure!(calls.len() < 5, "Assrt 每分钟最多 5 次，请稍后重试");
        calls.push(Instant::now());
    }
    let result = client()?
        .get(format!("https://api.assrt.net/v1/sub/{action}"))
        .query(&[("token", token.trim()), (key, value)])
        .send()
        .map_err(|_| anyhow::anyhow!("Assrt 连接失败"))?;
    let v: Value = serde_json::from_slice(&read(result, 4 << 20)?)?;
    ensure!(v["status"] == 0, "Assrt 请求失败，请检查 Token 或限额");
    Ok(assrt_rows(&v, action == "detail"))
}
fn assrt_rows(v: &Value, detail: bool) -> Vec<Hit> {
    let mut out = vec![];
    for sub in v["sub"]["subs"].as_array().into_iter().flatten() {
        if detail {
            for f in sub["filelist"].as_array().into_iter().flatten() {
                let Some(name) = f["f"].as_str() else {
                    continue;
                };
                let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
                if !matches!(ext.as_str(), "ass" | "srt" | "ssa" | "vtt") {
                    continue;
                }
                let Ok(mut u) = Url::parse(f["url"].as_str().unwrap_or("")) else {
                    continue;
                };
                if !u.host_str().is_some_and(|h| h.ends_with(".assrt.net"))
                    || !matches!(u.scheme(), "https" | "http")
                    || u.port().is_some()
                    || !u.username().is_empty()
                    || u.password().is_some()
                {
                    continue;
                }
                if u.set_scheme("https").is_ok() {
                    out.push(row(name, u.into(), &ext))
                }
            }
        } else {
            let id = sub["id"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| sub["id"].to_string());
            if id.parse::<u64>().is_err() {
                continue;
            }
            let name = ["videoname", "native_name", "title", "filename"]
                .iter()
                .find_map(|k| sub[*k].as_str().filter(|n| !n.is_empty()))
                .unwrap_or("Assrt");
            out.push(row(
                &format!("{name} · {}", sub["subtype"].as_str().unwrap_or("字幕")),
                id,
                "assrt",
            ));
        }
    }
    out
}
#[cfg(test)]
mod provider_tests {
    use super::*;
    #[test]
    fn multilingual() {
        assert_eq!(
            aliases("예시드라마", "Example.Series.S01E02.Episode.2.strm"),
            "예시드라마|Example Series"
        );
    }
    #[test]
    fn assrt_files() {
        let data = serde_json::json!({"sub":{"subs":[{"filelist":[{"f":"a.srt","url":"http://file0.assrt.net/a.srt"},{"f":"b.srt","url":"https://example.org/b.srt"}]}]}});
        let h = assrt_rows(&data, true);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].url, "https://file0.assrt.net/a.srt");
    }
}
