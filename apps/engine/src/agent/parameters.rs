//! Normalized capabilities for one exact provider/model pair. Keep manual
//! choices separate so refreshing metadata never silently resets them.
use crate::common::*;

const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const MAX_LIMIT: u64 = 100_000_000;

fn tokens(v: &V) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| (1..=MAX_LIMIT).contains(n))
}
fn levels(list: &V) -> Vec<&'static str> {
    EFFORTS
        .into_iter()
        .filter(|s| {
            list.as_array()
                .is_some_and(|items| items.iter().any(|v| v == *s || v["effort"] == *s))
        })
        .collect()
}

pub(super) fn extract(entry: &V) -> V {
    let mut out = json!({});
    for (key, paths) in [
        (
            "context",
            &[
                "/context_length",
                "/context_window",
                "/contextLength",
                "/contextWindow",
                "/limit/context",
                "/top_provider/context_length",
                "/max_model_len",
                "/context_window_size",
                "/max_input_tokens",
                "/inputTokenLimit",
            ][..],
        ),
        (
            "output",
            &[
                "/max_output_tokens",
                "/max_completion_tokens",
                "/maxOutputTokens",
                "/maxCompletionTokens",
                "/limit/output",
                "/top_provider/max_completion_tokens",
                "/outputTokenLimit",
                "/max_tokens",
            ][..],
        ),
    ] {
        if let Some(n) = paths
            .iter()
            .find_map(|path| entry.pointer(path).and_then(tokens))
        {
            out[key] = json!(n)
        }
    }
    let reasoning = [
        "/supports_reasoning",
        "/supportsReasoning",
        "/reasoning",
        "/capabilities/reasoning/supported",
        "/capabilities/reasoning",
        "/capabilities/thinking/supported",
        "/thinking",
    ]
    .iter()
    .find_map(|path| entry.pointer(path).and_then(V::as_bool));
    if let Some(enabled) = reasoning {
        out["reasoning"] = json!(enabled)
    }
    if reasoning == Some(false) {
        return out;
    }
    let mut efforts = [
        "/think_efforts/valid_efforts",
        "/reasoning/effort/valid",
        "/capabilities/reasoning/effort",
        "/supported_efforts",
        "/supported_reasoning_efforts",
        "/supportedEfforts",
        "/reasoning_levels",
        "/supported_reasoning_levels",
        "/effort/supported_levels",
        "/effort/supportedLevels",
        "/reasoning_efforts",
    ]
    .iter()
    .filter_map(|path| entry.pointer(path))
    .map(levels)
    .find(|v| !v.is_empty())
    .unwrap_or_default();
    if efforts.is_empty() {
        let caps = &entry["capabilities"]["effort"];
        efforts = EFFORTS
            .into_iter()
            .filter(|k| caps[*k]["supported"] == true || caps[*k] == true)
            .collect();
    }
    if !efforts.is_empty() {
        out["reasoning"] = json!(true);
        out["efforts"] = json!(efforts);
        if let Some(default) = [
            "/think_efforts/default_effort",
            "/reasoning/effort/default",
            "/effort/default_level",
            "/default_reasoning_effort",
        ]
        .iter()
        .filter_map(|path| entry.pointer(path)?.as_str())
        .find(|v| efforts.contains(v))
        {
            out["defaultEffort"] = json!(default)
        }
    }
    out
}

pub(super) fn needs_catalog(info: &V) -> bool {
    ["context", "output", "reasoning"]
        .iter()
        .any(|k| info[*k].is_null())
}

pub(super) fn supplement(info: &mut V, preset: &V, id: &str, catalog: &V) {
    // Documented effort controls missing from MiniMax's ID-only list.
    // https://platform.minimax.cn/docs/guides/text-models-matrix
    if matches!(preset.s("id"), "minimax-cn" | "minimax")
        && info["reasoning"] != false
        && info["efforts"].is_null()
        && matches!(
            id,
            "DeepSeek-Flash"
                | "MiniMax-M4"
                | "MiniMax-M4-Highspeed"
                | "MiniMax-M3.1-Flash"
                | "MiniMax-Internal-Model"
        )
    {
        info["efforts"] = json!(["low", "medium", "high", "xhigh", "max"]);
        info["defaultEffort"] = json!(if id == "DeepSeek-Flash" {
            "high"
        } else {
            "max"
        });
        info["reasoning"] = json!(true);
        info["sources"]["efforts"] = json!("docs");
    }
    let row = &catalog[id];
    if row["id"] == id {
        let extra = extract(row);
        for key in ["context", "output", "reasoning"] {
            if info[key].is_null() && !extra[key].is_null() {
                info[key] = extra[key].clone();
                info["sources"][key] = json!("wenpai");
            }
        }
    }
    // Last known public values for the two shipped subscriptions whose list
    // lacks fields. Live values always win, including a smaller context.
    let fallback = match (preset.s("catalog"), id) {
        ("minimax-cn-coding-plan", "DeepSeek-Flash") => [1000000, 393216],
        ("kimi-code-plan-cn", "k3.2-flash") => [1048576, 1048576],
        _ => return,
    };
    for (key, n) in ["context", "output"].into_iter().zip(fallback) {
        if info[key].is_null() {
            info[key] = json!(n);
            info["sources"][key] = json!("snapshot");
        }
    }
}

fn clean(raw: &V) -> Result<V> {
    let mut result = json!({});
    for key in ["context", "output"] {
        if let Some(n) = tokens(&raw[key]) {
            result[key] = json!(n)
        }
    }
    if let Some(b) = raw["reasoning"].as_bool() {
        result["reasoning"] = json!(b)
    }
    for key in ["context", "output", "reasoning", "efforts"] {
        if matches!(raw["sources"].s(key), "docs" | "wenpai" | "snapshot") {
            result["sources"][key] = raw["sources"][key].clone()
        }
    }
    let list = levels(&raw["efforts"]);
    if !list.is_empty() && result["reasoning"] != false {
        result["efforts"] = json!(list);
        if list.contains(&raw.s("defaultEffort")) {
            result["defaultEffort"] = raw["defaultEffort"].clone()
        }
    }
    let manual = &raw["manual"];
    for key in ["context", "output"] {
        if !manual[key].is_null() {
            let n = tokens(&manual[key]).context("请填写有效的正整数 Token 数")?;
            ensure!(
                result[key].as_u64().is_none_or(|cap| n <= cap)
                    || !result["sources"][key].is_null(),
                "手动值超出服务商上限"
            );
            result["manual"][key] = json!(n);
        }
    }
    if let Some(effort) = manual["effort"].as_str().filter(|e| !e.is_empty()) {
        ensure!(
            result["reasoning"] != false
                && EFFORTS.contains(&effort)
                && (list.is_empty() || list.contains(&effort)),
            "此模型不支持所选思考强度"
        );
        result["manual"]["effort"] = json!(effort)
    }
    if let (Some(c), Some(o)) = (
        limit(&result, "context"),
        result["manual"]["output"].as_u64(),
    ) {
        ensure!(o < c, "最大输出需小于上下文窗口，给输入留出空间");
    }
    Ok(result)
}

pub(super) fn attach(profile: &mut V, params: &V) -> Result<()> {
    let mut map = json!({});
    for id in profile.arr("models").iter().filter_map(V::as_str) {
        if let Some(raw) = params.get(id) {
            let item = clean(raw)?;
            if item != json!({}) {
                map[id] = item
            }
        }
    }
    if map != json!({}) {
        profile["parameters"] = map
    }
    Ok(())
}

pub(super) fn selected(profile: &V) -> &V {
    &profile["parameters"][profile.s("selected")]
}
pub(super) fn limit(info: &V, key: &str) -> Option<u64> {
    info["manual"][key].as_u64().or_else(|| info[key].as_u64())
}

// No shared tokenizer exists for all compatible endpoints. Count serialized
// system/tool descriptions too, leaving headroom for message framing.
fn estimate(text: &str) -> u64 {
    let mut thirds = 0;
    for c in text.chars() {
        thirds += if c.is_ascii_alphanumeric() || c == ' ' {
            1
        } else if c.is_ascii() {
            2
        } else {
            5
        };
    }
    thirds / 3 + 8
}

// Drop only whole earlier turns. A tool result may never be orphaned from
// its corresponding call, nor may we drop the current user's request.
pub(super) fn apply(data: &mut V, profile: &V, test: bool) -> Result<()> {
    let info = selected(profile);
    let mut output = limit(info, "output").unwrap_or(8192);
    if test {
        output = output.min(1024)
    }
    if let Some(effort) = info["manual"]["effort"].as_str() {
        if profile["api"] == "anthropic-messages" {
            data["output_config"] = json!({"effort":effort});
        } else if super::providers::preset(profile).is_some_and(|p| p["id"] == "openrouter") {
            data["reasoning"] = json!({"effort":effort});
        } else {
            data["reasoning_effort"] = json!(effort);
        }
    }
    if let Some(window) = limit(info, "context") {
        let mut messages = data["messages"].take();
        let rows = messages.as_array_mut().context("请求缺少消息")?;
        let prefix = usize::from(rows.first().is_some_and(|m| m["role"] == "system"));
        let header = data.to_string();
        let mut cost = estimate(&header) + 64;
        let mut bytes = header.len() + 64;
        for m in &rows[..prefix] {
            let s = m.to_string();
            cost += estimate(&s);
            bytes += s.len() + 1;
        }
        let reserve = output.min(8192).min(window / 4);
        let mut keep = None;
        for i in (prefix..rows.len()).rev() {
            let s = rows[i].to_string();
            cost += estimate(&s);
            bytes += s.len() + 1;
            if bytes >= 2 * 1024 * 1024 || cost + reserve >= window {
                break;
            }
            if rows[i]["role"] == "user" && rows[i]["content"].is_string() {
                keep = Some((i, window - cost));
            }
        }
        let (start, remaining) =
            keep.context("当前消息和工具已超出模型上下文，请缩短输入或调大上下文窗口")?;
        rows.drain(prefix..start);
        data["messages"] = messages;
        output = output.min(remaining);
    }
    let is_openai = super::providers::preset(profile).is_some_and(|p| p["id"] == "openai");
    data[if is_openai {
        "max_completion_tokens"
    } else {
        "max_tokens"
    }] = json!(output);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_wins_field_by_field() {
        let mut info = extract(
            &json!({"context_length":1048576,"think_efforts":{"valid_efforts":["low","high","max","bogus"],"default_effort":"high"}}),
        );
        let catalog = json!({"k3.2-flash":{"id":"k3.2-flash","context_window":42,"max_output_tokens":65536,"capabilities":{"reasoning":false}}});
        supplement(
            &mut info,
            &json!({"catalog":"kimi-code-plan-cn"}),
            "k3.2-flash",
            &catalog,
        );
        assert_eq!(
            info,
            json!({"context":1048576,"output":65536,"efforts":["low","high","max"],"defaultEffort":"high","reasoning":true,"sources":{"output":"wenpai"}})
        );
        let go = extract(
            &json!({"capabilities":{"reasoning":{"supported":true,"effort":["low","high","max"]}},"limit":{"context":1000000,"output":384000}}),
        );
        assert_eq!(go["output"], 384000);
        assert_eq!(go["efforts"], info["efforts"]);
        assert!(!needs_catalog(&go));
        let mut other = json!({});
        supplement(&mut other, &json!({}), "k3.2-flash:variant", &catalog);
        assert_eq!(other, json!({}));
        let mut disabled =
            extract(&json!({"reasoning":false,"top_provider":{"max_completion_tokens":"8192"}}));
        supplement(
            &mut disabled,
            &json!({"id":"minimax-cn"}),
            "DeepSeek-Flash",
            &catalog,
        );
        assert_eq!(disabled, json!({"reasoning":false,"output":8192}));
    }
    #[test]
    fn controls_and_turn_boundaries() {
        let params = json!({"m":{"context":2048,"output":512,"efforts":["low","high"],"manual":{"output":200,"effort":"low"}}});
        for api in ["anthropic-messages", "openai-completions"] {
            let mut profile = json!({"selected":"m","models":["m"],"api":api});
            attach(&mut profile, &params).unwrap();
            let mut data = json!({"messages":[{"role":"system","content":"guide"},{"role":"user","content":"old"},{"role":"assistant","content":"x".repeat(8000)},{"role":"user","content":"latest"},{"role":"assistant","tool_calls":[]},{"role":"tool","content":"result"}]});
            apply(&mut data, &profile, false).unwrap();
            assert_eq!(data["messages"][1]["content"], "latest");
            assert_eq!(data.arr("messages").len(), 4);
            assert_eq!(data["max_tokens"], 200);
            if api == "anthropic-messages" {
                assert_eq!(data["output_config"]["effort"], "low")
            } else {
                assert_eq!(data["reasoning_effort"], "low")
            }
        }
        assert!(clean(&json!({"efforts":["low"],"manual":{"effort":"high"}})).is_err());
        assert!(clean(&json!({"output":42,"manual":{"output":43}})).is_err());
        assert!(clean(&json!({"manual":{"context":0}})).is_err());
    }
}
