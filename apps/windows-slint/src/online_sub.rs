#[path = "episode_match.rs"]
pub mod episode_match;
#[path = "sub_providers.rs"]
pub mod providers;
impl Hit {
    pub fn action(&self) -> &'static str {
        match self.ext.as_str() {
            "web" => "网页",
            "cat" | "vault" => "展开",
            x if x.starts_with("aj:") => "展开",
            _ => "加载",
        }
    }
    pub fn details(&self, file: &str) -> String {
        let mut parts = vec![self.label()];
        if self.action() == "加载" {
            parts.push(self.ext.to_ascii_uppercase())
        }
        if episode_match::same(&self.name, file) {
            parts.push("同版".into())
        }
        if self.millis > 0 {
            parts.push(format!(
                "{:02}:{:02}",
                self.millis / 60000,
                self.millis / 1000 % 60
            ))
        }
        parts.join(" · ")
    }
    pub fn web(&self) -> Option<&str> {
        (self.ext == "web").then_some(&self.url)
    }
}
use anyhow::{Result, ensure};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{collections::HashSet, io::Read, time::Duration};

#[derive(Clone, Default)]
pub struct Hit {
    pub name: String,
    pub lang: String,
    pub millis: u64,
    url: String,
    ext: String,
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}
fn read(r: reqwest::blocking::Response, limit: u64) -> Result<Vec<u8>> {
    ensure!(r.status().is_success(), "字幕库请求失败");
    let mut data = Vec::new();
    r.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "文件过大");
    Ok(data)
}
fn allowed(u: &str) -> bool {
    reqwest::Url::parse(u).is_ok_and(|v| {
        v.scheme() == "https"
            && v.host_str() == Some("subtitle.v.geilijiasu.com")
            && v.port().is_none()
            && v.username().is_empty()
            && v.password().is_none()
    })
}
pub fn search(q: &str) -> Result<Vec<Hit>> {
    let q = q.trim();
    ensure!(
        !q.is_empty() && q.len() < 512 && !q.contains("://"),
        "请填写片名"
    );
    let r = client()?
        .get("https://api-shoulei-ssl.xunlei.com/oracle/subtitle")
        .query(&[("name", q)])
        .send()?;
    let v: Value = serde_json::from_slice(&read(r, 1024 * 1024)?)?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in v["data"].as_array().ok_or(anyhow::anyhow!("无结果"))? {
        let field = |k: &str| item[k].as_str().unwrap_or_default().trim().to_owned();
        let name = field("name");
        let ext = field("ext").to_ascii_lowercase();
        let url = field("url");
        if matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt")
            && allowed(&url)
            && !name.is_empty()
            && seen.insert(url.clone())
        {
            let lang = item["languages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("&");
            out.push(Hit {
                name,
                url,
                ext,
                lang,
                millis: item["duration"].as_u64().unwrap_or_default(),
            });
        }
    }
    if let Some(ep) = q
        .split_whitespace()
        .last()
        .filter(|s| s.len() == 2 && s.bytes().all(|c| c.is_ascii_digit()))
    {
        out.sort_by_key(|h| !h.name.split(|c: char| !c.is_ascii_digit()).any(|n| n == ep));
    }
    Ok(out)
}
pub fn download(h: &Hit) -> Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let bytes = read(client()?.get(&h.url).send()?, 5 * 1024 * 1024)?;
    let ext = h.ext.as_str();
    let text = String::from_utf8_lossy(&bytes);
    ensure!(
        text.contains("-->") || text.contains("Dialogue:"),
        "无效字幕"
    );
    let mut f = tempfile::Builder::new()
        .prefix("LinPlayer-")
        .suffix(&format!(".{ext}"))
        .tempfile()?;
    f.write_all(&bytes)?;
    f.flush()?;
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources() {
        assert!(!allowed(
            "https://subtitle.v.geilijiasu.com.example.com/file"
        ));
        assert!(!allowed("http://127.0.0.1/"));
    }
    #[test]
    #[ignore]
    fn live() {
        let hits =
            search(&std::env::var("SUBTITLE_TEST_QUERY").expect("provide a subtitle search query"))
                .unwrap();
        let hit = hits.first().unwrap();
        let file = download(hit).unwrap();
        println!(
            "{} / {} bytes",
            hit.name,
            file.as_file().metadata().unwrap().len()
        );
    }
}
