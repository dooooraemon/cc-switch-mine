//! Antigravity OpenAI Chat Completions ↔ OpenAI Responses API 转换模块。
//!
//! 仅在 Antigravity 代理模式且供应商配置 `gateway.wireProtocol == "openai"` 与
//! `gateway.upstreamApiFormat == "openai_responses"` 时启用。

use std::collections::{HashMap, HashSet};
use std::io;

use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::{json, Map, Value};

use crate::proxy::error::ProxyError;
use crate::proxy::sse::{split_sse_lines, strip_sse_field, SseBuffer};

use super::transform_codex_chat_gemini_schema::adapt_chat_tools_for_gemini;
use super::transform_responses::RESPONSES_MIN_MAX_OUTPUT_TOKENS;

/// 将 Chat Completions 请求体转换为 OpenAI Responses API 请求体。
pub fn chat_completions_to_responses(mut body: Value) -> Result<Value, ProxyError> {
    if !body.is_object() {
        return Err(ProxyError::InvalidRequest(
            "Chat Completions request body must be a JSON object".into(),
        ));
    }

    // 先按 Gemini 兼容规则清洗非字符串 enum（仅对 Gemini 模型生效）。
    adapt_chat_tools_for_gemini(&mut body);

    let obj = body.as_object_mut().expect("checked object");
    let mut out = Map::new();

    if let Some(model) = obj.remove("model") {
        out.insert("model".into(), model);
    }
    if let Some(stream) = obj.remove("stream") {
        out.insert("stream".into(), stream);
    }
    match obj.remove("store") {
        Some(store) => {
            out.insert("store".into(), store);
        }
        None => {
            out.insert("store".into(), json!(false));
        }
    }

    let mut instructions: Vec<String> = Vec::new();
    let mut input: Vec<Value> = Vec::new();

    if let Some(Value::Array(messages)) = obj.remove("messages") {
        for message in messages {
            convert_chat_message(message, &mut instructions, &mut input);
        }
    }

    if !instructions.is_empty() {
        out.insert("instructions".into(), json!(instructions.join("\n\n")));
    }
    out.insert("input".into(), Value::Array(input));

    if let Some(Value::Array(tools)) = obj.remove("tools") {
        let converted_tools: Vec<Value> = tools
            .into_iter()
            .filter_map(convert_chat_tool)
            .collect();
        if !converted_tools.is_empty() {
            out.insert("tools".into(), Value::Array(converted_tools));
        }
    }

    if let Some(tool_choice) = obj.remove("tool_choice") {
        if let Some(converted) = convert_chat_tool_choice(tool_choice) {
            out.insert("tool_choice".into(), converted);
        }
    }

    for key in ["parallel_tool_calls", "temperature", "top_p"] {
        if let Some(value) = obj.remove(key) {
            out.insert(key.into(), value);
        }
    }

    // max_completion_tokens 优先于 max_tokens，下限钳制到 RESPONSES_MIN_MAX_OUTPUT_TOKENS。
    let max_completion = obj.remove("max_completion_tokens");
    let max_tokens = obj.remove("max_tokens");
    if let Some(limit) = max_completion
        .or(max_tokens)
        .and_then(|v| v.as_u64())
    {
        let clamped = limit.max(RESPONSES_MIN_MAX_OUTPUT_TOKENS);
        out.insert("max_output_tokens".into(), json!(clamped));
    }

    // reasoning_effort 非空时原样透传到 reasoning.effort（不强加 summary）；
    // 否则若客户端已传 reasoning 对象则保留。
    let effort = obj
        .remove("reasoning_effort")
        .and_then(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string));
    let existing_reasoning = obj.remove("reasoning");
    if let Some(effort) = effort {
        out.insert("reasoning".into(), json!({ "effort": effort }));
    } else if let Some(reasoning) = existing_reasoning.filter(Value::is_object) {
        out.insert("reasoning".into(), reasoning);
    }

    // 显式丢弃 Chat 专属字段。
    obj.remove("stream_options");

    // 保留其他未被显式处理且非 null 的通用字段（若用户显式传入）。
    for (key, value) in std::mem::take(obj) {
        if !matches!(
            key.as_str(),
            "messages"
                | "stream_options"
                | "max_tokens"
                | "max_completion_tokens"
                | "reasoning_effort"
        ) && !value.is_null()
        {
            out.insert(key, value);
        }
    }

    Ok(Value::Object(out))
}

fn extract_text_parts(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            let mut out = Vec::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push(text);
                } else if let Some(text) = part.as_str() {
                    out.push(text);
                }
            }
            out.join("\n")
        }
        _ => String::new(),
    }
}

fn convert_chat_message(
    message: Value,
    instructions: &mut Vec<String>,
    input: &mut Vec<Value>,
) {
    let Some(obj) = message.as_object() else {
        return;
    };
    let role = obj.get("role").and_then(Value::as_str).unwrap_or("");
    let content = obj.get("content");

    match role {
        "system" | "developer" => {
            if let Some(content) = content {
                let text = extract_text_parts(content);
                if !text.is_empty() {
                    instructions.push(text);
                }
            }
        }
        "user" => {
            let parts = match content {
                Some(Value::String(text)) => {
                    if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![json!({ "type": "input_text", "text": text })]
                    }
                }
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(convert_user_content_part)
                    .collect(),
                _ => Vec::new(),
            };
            if !parts.is_empty() {
                input.push(json!({
                    "type": "message",
                    "role": "user",
                    "content": parts,
                }));
            }
        }
        "assistant" => {
            if let Some(content) = content {
                let text = extract_text_parts(content);
                if !text.is_empty() {
                    input.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": text }],
                    }));
                }
            }
            if let Some(Value::Array(tool_calls)) = obj.get("tool_calls") {
                for call in tool_calls {
                    let Some(call_obj) = call.as_object() else {
                        continue;
                    };
                    let Some(function) = call_obj.get("function").and_then(Value::as_object) else {
                        continue;
                    };
                    let Some(name) = function.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let call_id = call_obj
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let arguments = match function.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => serde_json::to_string(other).unwrap_or_default(),
                        None => String::new(),
                    };
                    input.push(json!({
                        "type": "function_call",
                        "call_id": call_id,
                        "name": name,
                        "arguments": arguments,
                    }));
                }
            }
        }
        "tool" => {
            let call_id = obj
                .get("tool_call_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let output = match content {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => serde_json::to_string(other).unwrap_or_default(),
            };
            input.push(json!({
                "type": "function_call_output",
                "call_id": call_id,
                "output": output,
            }));
        }
        _ => {}
    }
}

fn convert_user_content_part(part: &Value) -> Option<Value> {
    let part_type = part.get("type").and_then(Value::as_str);
    match part_type {
        Some("text") | Some("input_text") => {
            let text = part.get("text").and_then(Value::as_str)?;
            Some(json!({ "type": "input_text", "text": text }))
        }
        Some("image_url") => {
            let image_url = part.get("image_url")?;
            match image_url {
                Value::String(url) => Some(json!({
                    "type": "input_image",
                    "image_url": url,
                })),
                Value::Object(obj) => {
                    let url = obj.get("url").and_then(Value::as_str)?;
                    let mut item = Map::new();
                    item.insert("type".into(), json!("input_image"));
                    item.insert("image_url".into(), json!(url));
                    if let Some(detail) = obj.get("detail").filter(|v| !v.is_null()) {
                        item.insert("detail".into(), detail.clone());
                    }
                    Some(Value::Object(item))
                }
                _ => None,
            }
        }
        Some("input_image") => Some(part.clone()),
        _ => None,
    }
}

fn convert_chat_tool(tool: Value) -> Option<Value> {
    let obj = tool.as_object()?;
    let tool_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if tool_type == "function" {
        if let Some(function) = obj.get("function").and_then(Value::as_object) {
            let mut flat = Map::new();
            flat.insert("type".into(), json!("function"));
            if let Some(name) = function.get("name") {
                flat.insert("name".into(), name.clone());
            }
            for key in ["description", "parameters", "strict"] {
                if let Some(val) = function.get(key) {
                    flat.insert(key.into(), val.clone());
                }
            }
            return Some(Value::Object(flat));
        }
        // 已是 Responses 扁平形状则直接保留。
        if obj.contains_key("name") {
            return Some(tool);
        }
        return None;
    }
    Some(tool)
}

fn convert_chat_tool_choice(choice: Value) -> Option<Value> {
    match choice {
        Value::String(mode) => Some(Value::String(mode)),
        Value::Object(obj) => {
            if obj.get("type").and_then(Value::as_str) == Some("function") {
                if let Some(name) = obj
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .or_else(|| obj.get("name"))
                {
                    return Some(json!({ "type": "function", "name": name }));
                }
            }
            Some(Value::Object(obj))
        }
        _ => None,
    }
}

/// 将 OpenAI Responses API 非流式响应体转换为 Chat Completions 响应体。
pub fn responses_to_chat_completions(body: Value) -> Result<Value, ProxyError> {
    let obj = body.as_object().ok_or_else(|| {
        ProxyError::TransformError("Responses API body must be a JSON object".into())
    })?;

    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("resp_agy")
        .to_string();
    let model = obj
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let created = obj
        .get("created_at")
        .or_else(|| obj.get("created"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let mut content_parts: Vec<String> = Vec::new();
    let mut reasoning_parts: Vec<String> = Vec::new();
    let mut tool_calls: Vec<Value> = Vec::new();

    if let Some(Value::Array(output)) = obj.get("output") {
        for item in output {
            let Some(item_obj) = item.as_object() else {
                continue;
            };
            match item_obj.get("type").and_then(Value::as_str) {
                Some("message") => {
                    if let Some(Value::Array(contents)) = item_obj.get("content") {
                        for part in contents {
                            match part.get("type").and_then(Value::as_str) {
                                Some("output_text") => {
                                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                                        content_parts.push(text.to_string());
                                    }
                                }
                                Some("refusal") => {
                                    if let Some(text) = part
                                        .get("refusal")
                                        .or_else(|| part.get("text"))
                                        .and_then(Value::as_str)
                                    {
                                        content_parts.push(text.to_string());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Some("reasoning") => {
                    let before = reasoning_parts.len();
                    if let Some(Value::Array(summary)) = item_obj.get("summary") {
                        for part in summary {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    reasoning_parts.push(text.to_string());
                                }
                            }
                        }
                    }
                    if reasoning_parts.len() == before {
                        if let Some(Value::Array(contents)) = item_obj.get("content") {
                            for part in contents {
                                if let Some(text) = part.get("text").and_then(Value::as_str) {
                                    if !text.is_empty() {
                                        reasoning_parts.push(text.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                Some("function_call") => {
                    let call_id = item_obj
                        .get("call_id")
                        .or_else(|| item_obj.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let name = item_obj.get("name").and_then(Value::as_str).unwrap_or("");
                    let arguments = match item_obj.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => serde_json::to_string(other).unwrap_or_default(),
                        None => String::new(),
                    };
                    tool_calls.push(json!({
                        "id": call_id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": arguments,
                        },
                    }));
                }
                _ => {}
            }
        }
    }

    let content_value = if !content_parts.is_empty() {
        Value::String(content_parts.join(""))
    } else if !tool_calls.is_empty() {
        Value::Null
    } else {
        Value::String(String::new())
    };

    let mut message = Map::new();
    message.insert("role".into(), json!("assistant"));
    message.insert("content".into(), content_value);
    if !reasoning_parts.is_empty() {
        message.insert("reasoning_content".into(), json!(reasoning_parts.join("")));
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".into(), Value::Array(tool_calls.clone()));
    }

    let finish_reason = finish_reason_from_response(&body, !tool_calls.is_empty());

    let mut chat = Map::new();
    chat.insert("id".into(), json!(id));
    chat.insert("object".into(), json!("chat.completion"));
    chat.insert("created".into(), json!(created));
    chat.insert("model".into(), json!(model));
    chat.insert(
        "choices".into(),
        json!([{
            "index": 0,
            "message": Value::Object(message),
            "finish_reason": finish_reason,
        }]),
    );
    if let Some(usage) = obj.get("usage").and_then(convert_responses_usage) {
        chat.insert("usage".into(), usage);
    }

    Ok(Value::Object(chat))
}

fn finish_reason_from_response(response: &Value, has_tool_call: bool) -> &'static str {
    if has_tool_call {
        return "tool_calls";
    }
    if response.get("status").and_then(Value::as_str) == Some("incomplete") {
        let reason = response
            .pointer("/incomplete_details/reason")
            .and_then(Value::as_str);
        return match reason {
            Some("max_output_tokens") => "length",
            Some("content_filter") => "content_filter",
            _ => "stop",
        };
    }
    if response
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
        == Some("content_filter")
    {
        return "content_filter";
    }
    "stop"
}

fn convert_responses_usage(raw: &Value) -> Option<Value> {
    let obj = raw.as_object()?;
    let input_tokens = obj.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let output_tokens = obj.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
    let total_tokens = obj
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| input_tokens.saturating_add(output_tokens));

    let mut usage = Map::new();
    usage.insert("prompt_tokens".into(), json!(input_tokens));
    usage.insert("completion_tokens".into(), json!(output_tokens));
    usage.insert("total_tokens".into(), json!(total_tokens));

    if let Some(cached) = raw
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
    {
        usage.insert(
            "prompt_tokens_details".into(),
            json!({ "cached_tokens": cached }),
        );
    }
    if let Some(reasoning) = raw
        .pointer("/output_tokens_details/reasoning_tokens")
        .and_then(Value::as_u64)
    {
        usage.insert(
            "completion_tokens_details".into(),
            json!({ "reasoning_tokens": reasoning }),
        );
    }
    Some(Value::Object(usage))
}

#[derive(Default)]
struct ResponsesToChatSseState {
    id: String,
    model: String,
    created: u64,
    sent_role: bool,
    started_output: bool,
    saw_tool_call: bool,
    finished: bool,
    next_tool_index: usize,
    tool_call_index_by_item_id: HashMap<String, usize>,
    tool_args_emitted: HashSet<usize>,
}

impl ResponsesToChatSseState {
    fn chunk(&self, delta: Value, finish_reason: Option<&str>, usage: Option<Value>) -> Bytes {
        let mut payload = json!({
            "id": if self.id.is_empty() { "resp_agy" } else { self.id.as_str() },
            "object": "chat.completion.chunk",
            "created": self.created,
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": delta,
                "finish_reason": finish_reason,
            }],
        });
        if let Some(usage) = usage {
            payload["usage"] = usage;
        }
        let line = format!("data: {}\n\n", serde_json::to_string(&payload).unwrap_or_default());
        Bytes::from(line)
    }

    fn ensure_role(&mut self, out: &mut Vec<Bytes>) {
        if !self.sent_role {
            self.sent_role = true;
            self.started_output = true;
            out.push(self.chunk(json!({ "role": "assistant", "content": "" }), None, None));
        }
    }

    fn allocate_tool_index(&mut self, item_id: &str) -> usize {
        if !item_id.is_empty() {
            if let Some(&idx) = self.tool_call_index_by_item_id.get(item_id) {
                return idx;
            }
            let idx = self.next_tool_index;
            self.next_tool_index += 1;
            self.tool_call_index_by_item_id
                .insert(item_id.to_string(), idx);
            return idx;
        }
        let idx = self.next_tool_index;
        self.next_tool_index += 1;
        idx
    }

    fn update_meta(&mut self, response: &Value) {
        if let Some(id) = response.get("id").and_then(Value::as_str) {
            if !id.is_empty() {
                self.id = id.to_string();
            }
        }
        if let Some(model) = response.get("model").and_then(Value::as_str) {
            if !model.is_empty() {
                self.model = model.to_string();
            }
        }
        if let Some(created) = response
            .get("created_at")
            .or_else(|| response.get("created"))
            .and_then(Value::as_u64)
        {
            self.created = created;
        }
    }

    fn process_block(&mut self, block: &str, out: &mut Vec<Bytes>) {
        if self.finished {
            return;
        }
        let mut event_name: Option<String> = None;
        let mut data_lines: Vec<&str> = Vec::new();
        for line in split_sse_lines(block) {
            if let Some(ev) = strip_sse_field(line, "event") {
                event_name = Some(ev.trim().to_string());
            } else if let Some(data) = strip_sse_field(line, "data") {
                data_lines.push(data);
            }
        }
        if data_lines.is_empty() {
            return;
        }
        let data_raw = data_lines.join("\n");
        let trimmed = data_raw.trim();
        if trimmed == "[DONE]" {
            if !self.finished {
                if self.started_output {
                    let reason = if self.saw_tool_call {
                        "tool_calls"
                    } else {
                        "stop"
                    };
                    out.push(self.chunk(json!({}), Some(reason), None));
                }
                out.push(Bytes::from_static(b"data: [DONE]\n\n"));
                self.finished = true;
            }
            return;
        }
        let Ok(payload) = serde_json::from_str::<Value>(trimmed) else {
            return;
        };
        let event_type = event_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| payload.get("type").and_then(Value::as_str))
            .unwrap_or("");

        match event_type {
            "response.created" => {
                if let Some(response) = payload.get("response") {
                    self.update_meta(response);
                }
                self.ensure_role(out);
            }
            "response.output_text.delta" => {
                if let Some(delta) = payload.get("delta").and_then(Value::as_str) {
                    self.ensure_role(out);
                    out.push(self.chunk(json!({ "content": delta }), None, None));
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = payload.get("delta").and_then(Value::as_str) {
                    self.ensure_role(out);
                    out.push(self.chunk(json!({ "reasoning_content": delta }), None, None));
                }
            }
            "response.output_item.added" => {
                if let Some(item) = payload.get("item") {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        self.ensure_role(out);
                        let item_id = item
                            .get("id")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("call_id").and_then(Value::as_str))
                            .unwrap_or("");
                        let index = self.allocate_tool_index(item_id);
                        self.saw_tool_call = true;
                        let call_id = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                        out.push(self.chunk(
                            json!({
                                "tool_calls": [{
                                    "index": index,
                                    "id": call_id,
                                    "type": "function",
                                    "function": {
                                        "name": name,
                                        "arguments": "",
                                    },
                                }],
                            }),
                            None,
                            None,
                        ));
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let item_id = payload
                    .get("item_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let delta = payload.get("delta").and_then(Value::as_str).unwrap_or("");
                if !delta.is_empty() {
                    self.ensure_role(out);
                    let index = self.allocate_tool_index(item_id);
                    self.saw_tool_call = true;
                    self.tool_args_emitted.insert(index);
                    out.push(self.chunk(
                        json!({
                            "tool_calls": [{
                                "index": index,
                                "function": {
                                    "arguments": delta,
                                },
                            }],
                        }),
                        None,
                        None,
                    ));
                }
            }
            "response.output_item.done" => {
                if let Some(item) = payload.get("item") {
                    if item.get("type").and_then(Value::as_str) == Some("function_call") {
                        let item_id = item
                            .get("id")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("call_id").and_then(Value::as_str))
                            .unwrap_or("");
                        let arguments = match item.get("arguments") {
                            Some(Value::String(s)) => s.clone(),
                            Some(other) => serde_json::to_string(other).unwrap_or_default(),
                            None => String::new(),
                        };
                        let seen = !item_id.is_empty()
                            && self.tool_call_index_by_item_id.contains_key(item_id);
                        let index = self.allocate_tool_index(item_id);
                        self.saw_tool_call = true;
                        if !seen {
                            self.ensure_role(out);
                            let call_id = item
                                .get("call_id")
                                .or_else(|| item.get("id"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                            if !arguments.is_empty() {
                                self.tool_args_emitted.insert(index);
                            }
                            out.push(self.chunk(
                                json!({
                                    "tool_calls": [{
                                        "index": index,
                                        "id": call_id,
                                        "type": "function",
                                        "function": {
                                            "name": name,
                                            "arguments": arguments,
                                        },
                                    }],
                                }),
                                None,
                                None,
                            ));
                        } else if !self.tool_args_emitted.contains(&index) && !arguments.is_empty() {
                            self.ensure_role(out);
                            self.tool_args_emitted.insert(index);
                            out.push(self.chunk(
                                json!({
                                    "tool_calls": [{
                                        "index": index,
                                        "function": {
                                            "arguments": arguments,
                                        },
                                    }],
                                }),
                                None,
                                None,
                            ));
                        }
                    }
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = payload.get("response").unwrap_or(&payload);
                self.update_meta(response);
                self.ensure_role(out);
                let usage = response.get("usage").and_then(convert_responses_usage);
                let finish_reason = finish_reason_from_response(response, self.saw_tool_call);
                out.push(self.chunk(json!({}), Some(finish_reason), usage));
                out.push(Bytes::from_static(b"data: [DONE]\n\n"));
                self.finished = true;
            }
            "response.failed" | "error" => {
                let err_obj = payload
                    .pointer("/response/error")
                    .or_else(|| payload.get("error"))
                    .cloned()
                    .unwrap_or_else(|| json!({ "message": "Upstream Responses API error" }));
                let err_payload = json!({ "error": err_obj });
                out.push(Bytes::from(format!(
                    "data: {}\n\n",
                    serde_json::to_string(&err_payload).unwrap_or_default()
                )));
                out.push(Bytes::from_static(b"data: [DONE]\n\n"));
                self.finished = true;
            }
            _ => {}
        }
    }

    fn finish_eof(&mut self, out: &mut Vec<Bytes>) {
        if self.finished {
            return;
        }
        if self.started_output {
            let reason = if self.saw_tool_call {
                "tool_calls"
            } else {
                "stop"
            };
            out.push(self.chunk(json!({}), Some(reason), None));
            out.push(Bytes::from_static(b"data: [DONE]\n\n"));
        }
        self.finished = true;
    }
}

/// 将上游 OpenAI Responses SSE 字节流转换为 Chat Completions SSE 字节流。
pub fn create_chat_sse_stream_from_responses<S, E>(
    stream: S,
) -> impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: Into<io::Error> + Send + 'static,
{
    futures::stream::unfold(
        (
            Box::pin(stream),
            SseBuffer::new(),
            ResponsesToChatSseState::default(),
            std::collections::VecDeque::<Result<Bytes, io::Error>>::new(),
            false,
        ),
        |(mut inner, mut buffer, mut state, mut pending, mut eof)| async move {
            loop {
                if let Some(item) = pending.pop_front() {
                    return Some((item, (inner, buffer, state, pending, eof)));
                }
                if eof {
                    return None;
                }
                match inner.next().await {
                    Some(Ok(chunk)) => {
                        if let Err(err) = buffer.try_push_bytes(&chunk) {
                            return Some((Err(err), (inner, buffer, state, pending, true)));
                        }
                        let mut out = Vec::new();
                        while let Some(block) = buffer.next_block() {
                            state.process_block(block, &mut out);
                        }
                        for bytes in out {
                            pending.push_back(Ok(bytes));
                        }
                    }
                    Some(Err(err)) => {
                        return Some((Err(err.into()), (inner, buffer, state, pending, true)));
                    }
                    None => {
                        eof = true;
                        let tail = buffer.take_tail();
                        let mut out = Vec::new();
                        if !tail.trim().is_empty() {
                            state.process_block(&tail, &mut out);
                        }
                        state.finish_eof(&mut out);
                        for bytes in out {
                            pending.push_back(Ok(bytes));
                        }
                    }
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;

    #[test]
    fn converts_chat_request_with_system_tools_reasoning_and_gemini_enum_cleanup() {
        let chat = json!({
            "model": "gemini-4-carbon",
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": 10,
            "reasoning_effort": "medium",
            "temperature": 0.5,
            "messages": [
                { "role": "system", "content": "Be concise." },
                { "role": "developer", "content": [{ "type": "text", "text": "Use tools." }] },
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "Inspect" },
                        { "type": "image_url", "image_url": { "url": "https://img.test/a.png", "detail": "high" } }
                    ]
                },
                {
                    "role": "assistant",
                    "content": "Calling tool.",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": { "name": "create_worktree", "arguments": "{\"allowAsync\":true}" }
                    }]
                },
                {
                    "role": "tool",
                    "tool_call_id": "call_1",
                    "content": { "ok": true }
                }
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "create_worktree",
                    "description": "Make worktree",
                    "strict": true,
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "allowAsync": { "type": "boolean", "enum": [true] }
                        }
                    }
                }
            }],
            "tool_choice": { "type": "function", "function": { "name": "create_worktree" } }
        });

        let out = chat_completions_to_responses(chat).unwrap();
        assert_eq!(out["model"], "gemini-4-carbon");
        assert_eq!(out["stream"], true);
        assert_eq!(out["store"], false);
        assert_eq!(out["instructions"], "Be concise.\n\nUse tools.");
        assert_eq!(out["max_output_tokens"], 16);
        assert_eq!(out["reasoning"], json!({ "effort": "medium" }));
        assert_eq!(out["temperature"], 0.5);
        assert!(out.get("messages").is_none());
        assert!(out.get("stream_options").is_none());
        assert!(out.get("max_tokens").is_none());
        assert!(out.get("reasoning_effort").is_none());
        assert_eq!(
            out["tool_choice"],
            json!({ "type": "function", "name": "create_worktree" })
        );
        // Gemini 非字符串 enum 已清洗。
        let allow_async = &out["tools"][0]["parameters"]["properties"]["allowAsync"];
        assert!(allow_async.get("enum").is_none());
        assert_eq!(allow_async["type"], "boolean");
        assert_eq!(out["tools"][0]["name"], "create_worktree");
        assert_eq!(out["tools"][0]["strict"], true);
        assert_eq!(
            out["input"],
            json!([
                {
                    "type": "message",
                    "role": "user",
                    "content": [
                        { "type": "input_text", "text": "Inspect" },
                        { "type": "input_image", "image_url": "https://img.test/a.png", "detail": "high" }
                    ]
                },
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": "Calling tool." }]
                },
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "create_worktree",
                    "arguments": "{\"allowAsync\":true}"
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "{\"ok\":true}"
                }
            ])
        );
    }

    #[test]
    fn converts_non_stream_responses_with_reasoning_tool_calls_and_usage() {
        let resp = json!({
            "id": "resp_123",
            "model": "gemini-4-neon",
            "created_at": 1700000000,
            "status": "completed",
            "output": [
                { "type": "reasoning", "summary": [{ "type": "summary_text", "text": "thinking..." }] },
                { "type": "message", "content": [{ "type": "output_text", "text": "Hello" }] },
                { "type": "function_call", "call_id": "call_9", "name": "ping", "arguments": "{}" }
            ],
            "usage": {
                "input_tokens": 100,
                "output_tokens": 50,
                "total_tokens": 150,
                "input_tokens_details": { "cached_tokens": 40 },
                "output_tokens_details": { "reasoning_tokens": 20 }
            }
        });
        let chat = responses_to_chat_completions(resp).unwrap();
        assert_eq!(chat["id"], "resp_123");
        assert_eq!(chat["object"], "chat.completion");
        assert_eq!(chat["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(chat["choices"][0]["message"]["content"], "Hello");
        assert_eq!(
            chat["choices"][0]["message"]["reasoning_content"],
            "thinking..."
        );
        assert_eq!(
            chat["choices"][0]["message"]["tool_calls"],
            json!([{
                "id": "call_9",
                "type": "function",
                "function": { "name": "ping", "arguments": "{}" }
            }])
        );
        assert_eq!(
            chat["usage"],
            json!({
                "prompt_tokens": 100,
                "completion_tokens": 50,
                "total_tokens": 150,
                "prompt_tokens_details": { "cached_tokens": 40 },
                "completion_tokens_details": { "reasoning_tokens": 20 }
            })
        );
    }

    #[tokio::test]
    async fn converts_sse_stream_without_event_lines_and_handles_tool_done_fallback() {
        let raw = concat!(
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-6.3-astra\",\"created_at\":1}}\n\n",
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"hmm\"}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_1\",\"call_id\":\"call_1\",\"type\":\"function_call\",\"name\":\"lookup\"}}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"fc_1\",\"call_id\":\"call_1\",\"type\":\"function_call\",\"name\":\"lookup\",\"arguments\":\"{\\\"q\\\":1}\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":5,\"output_tokens\":7}}}\n\n",
        );
        let input = stream::iter(vec![Ok::<_, io::Error>(Bytes::from_static(raw.as_bytes()))]);
        let chunks: Vec<Bytes> = create_chat_sse_stream_from_responses(input)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        let text = String::from_utf8(chunks.concat()).unwrap();
        assert!(text.contains("\"role\":\"assistant\""));
        assert!(text.contains("\"reasoning_content\":\"hmm\""));
        assert!(text.contains("\"content\":\"hi\""));
        assert!(text.contains("\"name\":\"lookup\""));
        assert!(text.contains("\"arguments\":\"{\\\"q\\\":1}\""));
        assert!(text.contains("\"finish_reason\":\"tool_calls\""));
        assert!(text.contains("\"prompt_tokens\":5"));
        assert!(text.contains("\"completion_tokens\":7"));
        assert!(text.ends_with("data: [DONE]\n\n"));
    }

    #[test]
    fn incomplete_max_output_tokens_maps_to_length() {
        let resp = json!({
            "id": "r2",
            "status": "incomplete",
            "incomplete_details": { "reason": "max_output_tokens" },
            "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "cut" }] }]
        });
        let chat = responses_to_chat_completions(resp).unwrap();
        assert_eq!(chat["choices"][0]["finish_reason"], "length");
    }

    #[tokio::test]
    async fn sse_error_event_emits_error_and_done() {
        let raw = "event: response.failed\ndata: {\"response\":{\"error\":{\"message\":\"boom\"}}}\n\n";
        let input = stream::iter(vec![Ok::<_, io::Error>(Bytes::from_static(raw.as_bytes()))]);
        let text = String::from_utf8(
            create_chat_sse_stream_from_responses(input)
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
                .concat(),
        )
        .unwrap();
        assert!(text.contains("\"error\":{\"message\":\"boom\"}"));
        assert!(text.ends_with("data: [DONE]\n\n"));
    }

    #[tokio::test]
    async fn sse_concurrent_tool_calls_without_ids_do_not_collide() {
        let raw = concat!(
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"name\":\"first\"}}\n\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"name\":\"second\"}}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"function_call\",\"name\":\"third\",\"arguments\":\"{}\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n",
        );
        let input = stream::iter(vec![Ok::<_, io::Error>(Bytes::from_static(raw.as_bytes()))]);
        let text = String::from_utf8(
            create_chat_sse_stream_from_responses(input)
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
                .concat(),
        )
        .unwrap();

        let tool_indices: Vec<(String, u64)> = text
            .split("\n\n")
            .filter_map(|block| block.strip_prefix("data: "))
            .filter(|data| *data != "[DONE]")
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .filter_map(|payload| {
                let tc = payload.pointer("/choices/0/delta/tool_calls/0")?;
                let name = tc.pointer("/function/name")?.as_str()?.to_string();
                let index = tc.get("index")?.as_u64()?;
                Some((name, index))
            })
            .collect();
        assert_eq!(
            tool_indices,
            vec![
                ("first".to_string(), 0),
                ("second".to_string(), 1),
                ("third".to_string(), 2),
            ]
        );
    }

    #[test]
    fn non_stream_reasoning_falls_back_to_content_per_item() {
        let resp = json!({
            "id": "resp_reason_mix",
            "model": "gemini-4-neon",
            "status": "completed",
            "output": [
                {
                    "type": "reasoning",
                    "summary": [{ "type": "summary_text", "text": "first-summary;" }],
                    "content": [{ "type": "reasoning_text", "text": "ignored-first-content" }]
                },
                {
                    "type": "reasoning",
                    "summary": [],
                    "content": [{ "type": "reasoning_text", "text": "second-content" }]
                },
                {
                    "type": "message",
                    "content": [{ "type": "output_text", "text": "answer" }]
                }
            ]
        });
        let chat = responses_to_chat_completions(resp).unwrap();
        assert_eq!(
            chat["choices"][0]["message"]["reasoning_content"],
            "first-summary;second-content"
        );
        assert_eq!(chat["choices"][0]["message"]["content"], "answer");
    }
}
