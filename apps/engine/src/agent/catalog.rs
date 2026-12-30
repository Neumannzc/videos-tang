//! Public WenPai model data. Fetch the whole preset shard without sending
//! model IDs, credentials, user-defined URLs, messages or any account details.
use crate::{common::*, vault};
use curl::easy::{Easy, List};

const DAY: u64 = 86_400_000;

fn fetch(provider: &str, cached: &V) -> Result<V> {
    ensure!(
        !provider.is_empty()
            && provider
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        "目录标识无效"
    );
    let mut h = Easy::new();
    h.url(&format!(
        "https://api.wpcy.net/models/v1/providers/{provider}.json"
    ))?;
    h.follow_location(false)?;
    h.connect_timeout(Duration::from_secs(3))?;
    h.timeout(Duration::from_secs(6))?;
    h.useragent("TangVideo/1.0")?;
    let mut headers = List::new();
    headers.append("Accept: application/json")?;
    let tag = cached.s("etag");
    if !tag.is_empty() && tag.len() <= 128 && tag.bytes().all(|c| c.is_ascii_graphic()) {
        headers.append(&format!("If-None-Match: {tag}"))?;
    }
    h.http_headers(headers)?;
    let mut body = Vec::new();
    let mut etag = String::new();
    {
        let mut t = h.transfer();
        t.header_function(|line| {
            if let Some((k, v)) = std::str::from_utf8(line)
                .ok()
                .and_then(|l| l.split_once(':'))
            {
                if k.eq_ignore_ascii_case("etag") && v.len() <= 128 {
                    etag = v.trim().into()
                }
            }
            true
        })?;
        t.write_function(|chunk| {
            if body.len() + chunk.len() > 4 * 1024 * 1024 {
                return Ok(0);
            }
            body.extend_from_slice(chunk);
            Ok(chunk.len())
        })?;
        t.perform()?;
    }
    let status = h.response_code()?;
    if status == 304 && cached["models"].is_object() {
        let mut result = cached.clone();
        result["time"] = json!(now());
        return Ok(result);
    }
    ensure!(status == 200, "目录请求失败");
    let data: V = serde_json::from_slice(&body)?;
    ensure!(
        data["dataset"] == "models" && data["provider"] == provider && data["models"].is_object(),
        "目录内容无效"
    );
    Ok(json!({"models":data["models"],"etag":etag,"time":now()}))
}

pub(super) fn models(preset: &V) -> V {
    let provider = preset.s("catalog");
    if provider.is_empty() {
        return V::Null;
    }
    let path = vault::data_dir()
        .ok()
        .map(|base| base.join("model-catalog").join(format!("{provider}.json")));
    let mut cached = path
        .as_ref()
        .and_then(|p| read_json(p).ok())
        .filter(|entry| entry["models"].is_object())
        .unwrap_or_default();
    let fresh = cached["time"]
        .as_u64()
        .is_some_and(|t| now().checked_sub(t).is_some_and(|age| age < DAY));
    if !fresh {
        if let Ok(data) = fetch(provider, &cached) {
            if let Some(p) = path {
                let _ = save(&p, &data);
            }
            cached = data;
        }
    }
    cached.get_mut("models").map(V::take).unwrap_or_default()
}
