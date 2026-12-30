use super::{parameters, Agent};
use crate::{common::*, vault};
use std::collections::HashSet;
use std::os::unix::fs::OpenOptionsExt;

use tang_protocol::provider_presets;

pub(super) fn preset(profile: &V) -> Option<&'static V> {
    provider_presets()
        .iter()
        .find(|p| p["baseUrl"] == profile["baseUrl"] && p["api"] == profile["api"])
}

fn defaults() -> V {
    let profiles: Vec<_> = provider_presets()
        .iter()
        .filter(|p| p.b("builtin"))
        .map(|p| {
            let mut profile = fields(p, &["id", "label", "api", "baseUrl", "models"]);
            profile["selected"] = p["models"][0].clone();
            profile
        })
        .collect();
    json!({"profiles":profiles,"active":"minimax-cn"})
}
fn slot(p: &V) -> String {
    format!("provider|{}|{}|{}", p.s("id"), p.s("api"), p.s("baseUrl"))
}
fn validate_endpoint(p: &V) -> Result<()> {
    let url = text(p.s("baseUrl"), 2000)?;
    let base = url::Url::parse(url).context("接口地址格式无效")?;
    ensure!(
        !url.contains(['\\', ' ', '@'])
            && base.host_str().is_some()
            && base.password().is_none()
            && base.username().is_empty()
            && base.query().is_none()
            && base.fragment().is_none()
            && (base.scheme() == "https"
                || base.scheme() == "http"
                    && matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
        "请使用 HTTPS 或本机接口，地址不可附带密钥"
    );
    ensure!(
        matches!(p.s("api"), "openai-completions" | "anthropic-messages"),
        "请选择支持的模型协议"
    );
    if let Some(d) = provider_presets()
        .iter()
        .find(|x| x.b("builtin") && x["id"] == p["id"])
    {
        ensure!(
            d["api"] == p["api"] && d["baseUrl"] == p["baseUrl"],
            "内置地址与协议不可变更"
        );
    } else {
        id(p.s("id"))?;
    }
    Ok(())
}
pub(super) fn model_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._/:+-".contains(&b))
}
pub fn validate(p: &V) -> Result<()> {
    validate_endpoint(p)?;
    text(p.s("label"), 48)?;
    let list = p.arr("models");
    ensure!(
        (1..=50).contains(&list.len())
            && list.contains(&p["selected"])
            && list.iter().all(|v| v.as_str().is_some_and(model_id)),
        "请选择有效的模型 ID"
    );
    Ok(())
}
fn checked_key(a: &V) -> Result<&str> {
    let secret = a.s("key").trim();
    ensure!(
        secret.len() <= 4096 && secret.bytes().all(|c| c.is_ascii_graphic()),
        "密钥不能含空格或换行"
    );
    Ok(secret)
}

// Resolve an unsaved draft without changing the active account or the vault.
// A stored key is usable only for the exact saved id, protocol and address.
pub(super) fn draft(a: &V) -> Result<(V, String)> {
    let mut profile = fields(a, &["id", "api", "baseUrl", "selected"]);
    profile["baseUrl"] = json!(a.s("baseUrl").trim().trim_end_matches('/'));
    if a.s("id").is_empty() {
        profile["id"] = json!(uid());
    }
    validate_endpoint(&profile)?;
    profile["label"] = json!("连接测试");
    profile["models"] = json!([a["selected"]]);
    if a.b("draft") {
        parameters::attach(&mut profile, &a["parameters"])?;
    }
    let key = checked_key(a)?;
    if !key.is_empty() {
        return Ok((profile, key.to_owned()));
    }
    let saved = config()?;
    let current = saved
        .arr("profiles")
        .iter()
        .find(|p| {
            p["id"] == profile["id"]
                && p["baseUrl"] == profile["baseUrl"]
                && p["api"] == profile["api"]
        })
        .context("请填写服务密钥")?;
    Ok((
        profile,
        vault::get(&slot(current)).context("请重新填写服务密钥")?,
    ))
}
fn config() -> Result<V> {
    let path = vault::data_dir()?.join("providers.json");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(defaults()),
        Ok(m) => ensure!(
            m.is_file() && m.len() <= 2 * 1024 * 1024,
            "模型配置不是可用的普通文件"
        ),
        Err(e) => return Err(e.into()),
    }
    let v = read_json(&path)?;
    let mut seen = HashSet::new();
    let mut profiles = vec![];
    for p in v.arr("profiles") {
        validate(p)?;
        ensure!(seen.insert(p.s("id")), "服务商重复");
        let mut profile = fields(p, &["id", "label", "api", "baseUrl", "models", "selected"]);
        parameters::attach(&mut profile, &p["parameters"])?;
        profiles.push(profile);
    }
    ensure!(
        seen.contains(v.s("active"))
            && profiles.len() <= 64
            && defaults()
                .arr("profiles")
                .iter()
                .all(|p| seen.contains(p.s("id"))),
        "模型配置无效"
    );
    Ok(json!({"profiles":profiles,"active":v["active"]}))
}
pub fn account() -> Result<(V, String)> {
    let c = config()?;
    let p = c
        .arr("profiles")
        .iter()
        .find(|p| p["id"] == c["active"])
        .context("服务商不存在")?;
    let k = vault::get(&slot(p)).context("请到设置的模型服务中填写密钥")?;
    Ok((p.clone(), k))
}
impl Agent {
    pub fn models(&self) -> Result<V> {
        // A corrupt provider file must neither block offline editing nor
        // silently reroute a user's text to another account.
        let Ok(mut v) = config() else {
            let mut view = defaults();
            merge(
                &mut view,
                json!({"available":false,"secure":false,"problem":"模型配置不可用，已暂停对话。工作区和离线剪辑可以继续使用。"}),
            );
            return Ok(view);
        };
        for p in v["profiles"].as_array_mut().unwrap() {
            let key = slot(p);
            p["hasKey"] = json!(vault::get(&key).is_some());
            p["temporary"] = json!(vault::transient(&key));
        }
        v["presets"] = json!(provider_presets());
        v["secure"] = json!(vault::secure());
        v["available"] = json!(true);
        Ok(v)
    }
    pub fn settings(&self, a: &V) -> Result<V> {
        let _guard = lock(&self.config);
        ensure!(!self.busy(), "请等待当前对话完成再切换模型");
        let base = vault::data_dir()?;
        let guard = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(base.join("providers.lock"))?;
        guard.try_lock().context("其他工作区正在更新配置")?;
        if a["action"] == "repair" {
            ensure!(config().is_err(), "当前模型配置正常，无需重置");
            let path = base.join("providers.json");
            let source = open_regular(&path)?;
            ensure!(
                source.metadata()?.len() <= MAX_JSON,
                "模型配置文件过大，请先检查"
            );
            let backup = base.join(format!("providers-{}.damaged", uid()));
            // Preserve exact bytes, including any unrecognized fields, before
            // replacing the name. No provider key is overwritten by this operation.
            fs::hard_link(&path, &backup).context("无法保留原配置，未重置")?;
            sync_dir(&base)?;
            save(&path, &defaults())?;
            let mut result = self.models()?;
            result["backup"] = json!(backup);
            return Ok(result);
        }
        let mut v = config()?;
        let key = a.s("id");
        let index = v.arr("profiles").iter().position(|p| p["id"] == key);
        let old = index.map(|i| v["profiles"][i].clone());
        ensure!(
            old.is_some() || key.is_empty() && a["action"] == "save",
            "服务商不存在"
        );
        match a.s("action") {
            "select" => {
                let p = &mut v["profiles"][index.unwrap()];
                ensure!(p.arr("models").contains(&a["model"]), "指定的模型不可用");
                p["selected"] = a["model"].clone();
                v["active"] = json!(key);
            }
            "reset" | "delete" => {
                ensure!(
                    a["action"] != "delete" || valid_id(key),
                    "内置服务商仅可清除密钥"
                );
                vault::set(&slot(old.as_ref().unwrap()), None)?;
                if a["action"] == "delete" {
                    v["profiles"].as_array_mut().unwrap().remove(index.unwrap());
                    if v["active"] == key {
                        v["active"] = json!("minimax-cn");
                    }
                }
            }
            "save" => {
                let mut models = vec![];
                let input = if a["models"].is_array() {
                    a.arr("models")
                        .iter()
                        .filter_map(V::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    a.s("models").to_string()
                };
                for s in input
                    .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，'))
                    .filter(|s| !s.is_empty())
                {
                    if !models.contains(&s) {
                        models.push(s);
                    }
                }
                let first = *models.first().context("请填写模型 ID")?;
                let selected = if models.contains(&a.s("selected")) {
                    a.s("selected")
                } else {
                    first
                };
                let id = if key.is_empty() {
                    uid()
                } else {
                    key.to_owned()
                };
                let mut p = json!({"id":id,"label":a.s("label").trim(),"baseUrl":a.s("baseUrl").trim().trim_end_matches('/'),"api":a["api"],"models":models,"selected":selected});
                validate(&p)?;
                let previous = old
                    .as_ref()
                    .filter(|x| slot(x) == slot(&p))
                    .map(|x| &x["parameters"]);
                if let Some(params) = a.get("parameters").or(previous) {
                    parameters::attach(&mut p, params)?;
                }
                let size = serde_json::to_vec(&v)?.len()
                    - old.as_ref().map_or(0, |s| s.to_string().len())
                    + p.to_string().len()
                    + id.len()
                    + 1;
                ensure!(size <= 2 * 1024 * 1024, "模型配置过大，请减少选中的模型");
                ensure!(
                    index.is_some() || v.arr("profiles").len() < 64,
                    "已达到服务商数量上限"
                );
                let secret = checked_key(a)?;
                if !secret.is_empty() {
                    vault::set(&slot(&p), Some(secret))?;
                }
                if let Some(old) = old.as_ref() {
                    if slot(old) != slot(&p) {
                        vault::set(&slot(old), None)?;
                    }
                }
                if let Some(i) = index {
                    v["profiles"][i] = p
                } else {
                    v["profiles"].as_array_mut().unwrap().push(p)
                }
                v["active"] = json!(id);
            }
            _ => bail!("未知的模型服务操作"),
        }
        save(&base.join("providers.json"), &v)?;
        self.models()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        let mut p = defaults()["profiles"][0].clone();
        assert!(validate(&p).is_ok());
        p["id"] = json!(uid());
        for s in [
            "http://a.cn",
            "https://a.cn?key=xxx",
            "http://127.0.0.1@a.cn",
            "ftp://localhost",
            "https://x\\@y",
        ] {
            p["baseUrl"] = json!(s);
            assert!(validate(&p).is_err());
        }
        p["baseUrl"] = json!("http://127.0.0.1:12345/v1");
        assert!(validate(&p).is_ok());
    }
}
