//! Read-only model discovery. Neither upstream links nor renderer arguments
//! can override the destination of a stored credential.
use super::{catalog, parameters, providers, transport, Agent};
use crate::common::*;
use curl::easy::Easy;
use std::collections::BTreeMap;

fn endpoint(profile: &V) -> String {
    let path = providers::preset(profile)
        .and_then(|p| p["modelsPath"].as_str())
        .unwrap_or("/models");
    format!("{}{path}", profile.s("baseUrl"))
}

fn chat(entry: &V, id: &str) -> bool {
    if let Some(types) = entry["supported_endpoint_types"].as_array() {
        if !types.is_empty()
            && types.iter().all(|t| {
                matches!(
                    t.as_str(),
                    Some("embedding" | "embeddings" | "rerank" | "image" | "audio" | "video")
                )
            })
        {
            return false;
        }
    }
    if let Some(outputs) = entry["architecture"]["output_modalities"].as_array() {
        if !outputs.is_empty() && !outputs.iter().any(|v| v == "text") {
            return false;
        }
    }
    let name = id.rsplit('/').next().unwrap_or(id).to_ascii_lowercase();
    ![
        "text-embedding-",
        "embedding-",
        "rerank-",
        "tts-",
        "whisper-",
        "dall-e-",
        "gpt-image-",
        "omni-moderation-",
        "sora-",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        && !name.contains("-embedding-")
        && !name.contains("-rerank-")
}

fn parse_models(body: &[u8], secret: &str) -> Result<BTreeMap<String, V>> {
    let reply: V =
        serde_json::from_slice(body).map_err(|_| anyhow!("此接口未返回有效的模型列表"))?;
    let items = reply["data"]
        .as_array()
        .or_else(|| reply["models"].as_array())
        .or_else(|| reply.as_array())
        .context("此接口不支持获取模型列表")?;
    let mut ids = BTreeMap::new();
    for item in items {
        let id = item
            .as_str()
            .or_else(|| item["id"].as_str())
            .or_else(|| item["slug"].as_str())
            .or_else(|| item["name"].as_str());
        if let Some(id) = id.map(str::trim) {
            if providers::model_id(id) && !id.contains(secret) && chat(item, id) {
                ids.entry(id.to_owned())
                    .or_insert_with(|| parameters::extract(item));
            }
        }
    }
    ensure!(!ids.is_empty(), "接口未返回可用的对话模型");
    ensure!(ids.len() <= 10000, "模型列表过长，请手动添加");
    Ok(ids)
}

fn discovery_result(p: &V, mut items: BTreeMap<String, V>, additional: &[V]) -> V {
    // The public directory may fill capabilities but must never add models
    // to the list returned by this subscription.
    let models: Vec<_> = items.keys().cloned().collect();
    if let Some(preset) = providers::preset(p) {
        for id in additional
            .iter()
            .take(50)
            .filter_map(V::as_str)
            .filter(|s| providers::model_id(s))
        {
            items.entry(id.to_owned()).or_insert_with(|| json!({}));
        }
        let data = if items.values().any(parameters::needs_catalog) {
            catalog::models(preset)
        } else {
            V::Null
        };
        for (id, info) in &mut items {
            parameters::supplement(info, preset, id, &data)
        }
    }
    items.retain(|_, v| v.as_object().is_some_and(|obj| !obj.is_empty()));
    json!({"models":models,"parameters":items})
}
impl Agent {
    pub fn discover(&self, a: &V) -> Result<V> {
        if a.b("catalogOnly") {
            return Ok(discovery_result(a, BTreeMap::new(), a.arr("models")));
        }
        let (p, key) = providers::draft(a)?;
        let mut h = Easy::new();
        h.url(&endpoint(&p))?;
        h.follow_location(false)?;
        h.connect_timeout(Duration::from_secs(8))?;
        h.timeout(Duration::from_secs(20))?;
        h.useragent("TangVideo/1.0")?;
        let mut headers = transport::auth_headers(p["api"] == "anthropic-messages", &key)?;
        headers.append("Accept: application/json")?;
        h.http_headers(headers)?;
        let mut body = Vec::new();
        let mut too_large = false;
        let result = {
            let mut transfer = h.transfer();
            transfer.write_function(|chunk| {
                if body.len() + chunk.len() > 8 * 1024 * 1024 {
                    too_large = true;
                    return Ok(0);
                }
                body.extend_from_slice(chunk);
                Ok(chunk.len())
            })?;
            transfer.perform()
        };
        ensure!(!too_large, "模型列表超过 8 MB");
        result.map_err(|e| {
            if e.is_operation_timedout() {
                anyhow!("获取模型列表超时，请重试")
            } else {
                anyhow!("无法连接模型接口，请检查网络、证书和接口地址")
            }
        })?;
        let status = h.response_code()?;
        if matches!(status, 404 | 405 | 501) {
            bail!("此接口不支持获取模型列表 (HTTP {status})")
        }
        if !(200..300).contains(&status) {
            let message = transport::message(status, &String::from_utf8_lossy(&body));
            bail!("{message} (HTTP {status})")
        }
        Ok(discovery_result(
            &p,
            parse_models(&body, &key)?,
            a.arr("models"),
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn formats_and_filtering() {
        let raw = br#"{"data":[{"id":"z/llm:free"},{"id":"text-embedding-3-small"},{"id":"second"},{"id":"second"},{"id":"leak-secret"},{"id":"img","architecture":{"output_modalities":["image"]}},{"id":"no space"},{"id":"vector","supported_endpoint_types":["embeddings"]}]}"#;
        assert_eq!(
            parse_models(raw, "secret")
                .unwrap()
                .into_keys()
                .collect::<Vec<_>>(),
            ["second", "z/llm:free"]
        );
        assert_eq!(
            parse_models(
                br#"{"models":[{"slug":"local"},{"name":"demo"},"alpha"]}"#,
                "secret"
            )
            .unwrap()
            .into_keys()
            .collect::<Vec<_>>(),
            ["alpha", "demo", "local"]
        );
        for input in ["{}", "not json", r#"{"data":[]}"#] {
            assert!(parse_models(input.as_bytes(), "secret").is_err());
        }
    }
    #[test]
    fn preset_destinations() {
        let mut seen = BTreeSet::new();
        for p in tang_protocol::provider_presets() {
            assert!(seen.insert(p.s("id")));
            if p.s("baseUrl").is_empty() {
                continue;
            }
            let url = url::Url::parse(&endpoint(p)).unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(
                url.origin(),
                url::Url::parse(p.s("baseUrl")).unwrap().origin()
            );
            assert!(p.s("keys").starts_with("https://"));
            assert!(url.path().ends_with("/models"));
            if p["id"] == "minimax-cn" {
                assert_eq!(url.path(), "/anthropic/v1/models")
            }
        }
        assert_eq!(
            endpoint(&json!({"baseUrl":"https://example.org/v1","modelsPath":"//invalid"})),
            "https://example.org/v1/models"
        );
    }
}
