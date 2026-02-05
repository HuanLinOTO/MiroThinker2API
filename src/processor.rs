//! SSE 事件处理器

use crate::models::{ChatCompletionChunk, Choice, DeltaContent, SseEvent, UpstreamEventData};
use crate::MODEL_NAME;
use regex::Regex;
use serde_json::Value;

/// 流处理器状态
pub struct StreamProcessor {
    pub current_agent: Option<String>,
    pub in_main_agent: bool,
    pub main_agent_think_opened: bool,
    pub full_response: String,
    request_id: String,
}

impl StreamProcessor {
    pub fn new() -> Self {
        Self {
            current_agent: None,
            in_main_agent: false,
            main_agent_think_opened: false,
            full_response: String::new(),
            request_id: format!("chatcmpl-{}", uuid::Uuid::new_v4().to_string()[..8].to_string()),
        }
    }

    /// 创建 OpenAI 格式的 chunk
    pub fn make_chunk(&self, content: &str) -> String {
        let chunk = ChatCompletionChunk {
            id: self.request_id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: chrono::Utc::now().timestamp(),
            model: MODEL_NAME.to_string(),
            choices: vec![Choice {
                index: 0,
                delta: Some(DeltaContent {
                    content: if content.is_empty() { None } else { Some(content.to_string()) },
                    role: if self.full_response.is_empty() && content.is_empty() {
                        Some("assistant".to_string())
                    } else {
                        None
                    },
                }),
                message: None,
                finish_reason: None,
            }],
        };
        format!("data: {}\n\n", serde_json::to_string(&chunk).unwrap())
    }

    /// 创建结束 chunk
    pub fn make_done_chunk(&self) -> String {
        let chunk = ChatCompletionChunk {
            id: self.request_id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: chrono::Utc::now().timestamp(),
            model: MODEL_NAME.to_string(),
            choices: vec![Choice {
                index: 0,
                delta: Some(DeltaContent {
                    content: None,
                    role: None,
                }),
                message: None,
                finish_reason: Some("stop".to_string()),
            }],
        };
        format!("data: {}\n\ndata: [DONE]\n\n", serde_json::to_string(&chunk).unwrap())
    }

    /// 处理上游 SSE 事件
    pub fn process_event(&mut self, event: &SseEvent) -> Option<String> {
        let event_type = event.event.as_deref().unwrap_or("");
        let data_str = event.data.as_deref().unwrap_or("");

        match event_type {
            "tool_call" => self.process_tool_call(data_str),
            "start_of_agent" => {
                if let Ok(data) = serde_json::from_str::<UpstreamEventData>(data_str) {
                    let agent = data.agent_name.or(data.agent).unwrap_or_default();
                    self.current_agent = Some(agent.clone());
                    if agent == "main" {
                        self.in_main_agent = true;
                        self.main_agent_think_opened = false;
                    }
                }
                None
            }
            "end_of_agent" => {
                if let Ok(data) = serde_json::from_str::<UpstreamEventData>(data_str) {
                    let agent = data.agent_name.or(data.agent).unwrap_or_default();
                    if agent == "main" {
                        self.in_main_agent = false;
                        if self.main_agent_think_opened {
                            self.main_agent_think_opened = false;
                            return Some("\n</think>\n".to_string());
                        }
                    }
                }
                self.current_agent = None;
                None
            }
            "message" => self.process_message(data_str),
            _ => None,
        }
    }

    fn process_tool_call(&mut self, data_str: &str) -> Option<String> {
        let data: UpstreamEventData = serde_json::from_str(data_str).ok()?;
        let tool_name = data.tool_name.as_deref().unwrap_or("");

        // show_text 工具：流式输出 delta_input.text
        if tool_name == "show_text" {
            if let Some(delta_input) = &data.delta_input {
                // delta_input 可能是 {"text": "..."} 或直接是字符串
                let text = if let Some(obj) = delta_input.as_object() {
                    obj.get("text").and_then(|v| v.as_str()).unwrap_or("")
                } else if let Some(s) = delta_input.as_str() {
                    s
                } else {
                    ""
                };
                
                if !text.is_empty() {
                    return self.process_main_agent_text(text);
                }
            }
            return None;
        }

        // 其他工具：渲染 HTML
        if let Some(tool_input) = &data.tool_input {
            return Some(render_tool_call(tool_name, tool_input));
        }

        None
    }

    fn process_message(&mut self, data_str: &str) -> Option<String> {
        let data: UpstreamEventData = serde_json::from_str(data_str).ok()?;
        
        // 优先从 delta.content 获取内容
        let content = if let Some(delta) = &data.delta {
            delta.content.as_deref().unwrap_or("")
        } else {
            data.content.as_deref().unwrap_or("")
        };
        
        let agent = self.current_agent.as_deref().unwrap_or("");

        if agent == "main" {
            return self.process_main_agent_text(content);
        } else if agent == "reporter" {
            return self.process_reporter_content(content);
        }

        if !content.is_empty() {
            Some(content.to_string())
        } else {
            None
        }
    }

    fn process_main_agent_text(&mut self, text: &str) -> Option<String> {
        if text.is_empty() {
            return None;
        }

        let mut result = String::new();

        // 处理 <think> 标签
        if text.contains("<think>") {
            if !self.main_agent_think_opened {
                self.main_agent_think_opened = true;
                result.push_str("<think>\n");
            }
            // 移除 <think> 标签，保留内容
            let cleaned = text.replace("<think>", "");
            let cleaned = cleaned.trim();
            if !cleaned.is_empty() {
                result.push_str(cleaned);
            }
        } else if text.contains("</think>") {
            if self.main_agent_think_opened {
                self.main_agent_think_opened = false;
                let cleaned = text.replace("</think>", "");
                let cleaned = cleaned.trim();
                if !cleaned.is_empty() {
                    result.push_str(cleaned);
                }
                result.push_str("\n</think>\n");
            }
        } else if self.main_agent_think_opened {
            // 在 think 块内，直接输出文本（不加 >）
            result.push_str(text);
        } else {
            result.push_str(text);
        }

        if result.is_empty() {
            None
        } else {
            Some(result)
        }
    }

    fn process_reporter_content(&self, content: &str) -> Option<String> {
        if content.is_empty() {
            return None;
        }

        // 移除行首的 > 符号
        let re = Regex::new(r"(?m)^>\s?").unwrap();
        let processed = re.replace_all(content, "").to_string();

        if processed.is_empty() {
            None
        } else {
            Some(processed)
        }
    }
}

/// 渲染工具调用为 HTML
fn render_tool_call(tool_name: &str, tool_input: &Value) -> String {
    match tool_name {
        "google_search" => render_google_search(tool_input),
        "scrape_and_extract_info" => render_scrape_tool(tool_input),
        _ => render_generic_tool(tool_name, tool_input),
    }
}

fn render_google_search(tool_input: &Value) -> String {
    // 检查是否有 result 字段（包含实际搜索结果）
    if let Some(result_str) = tool_input.get("result").and_then(|v| v.as_str()) {
        if let Ok(result_data) = serde_json::from_str::<Value>(result_str) {
            if let Some(organic) = result_data.get("organic").and_then(|v| v.as_array()) {
                if !organic.is_empty() {
                    let query = tool_input.get("q")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Search Results");
                    
                    let mut parts = vec![
                        "\n<details>".to_string(),
                        format!("<summary>🔍 {} </summary>", html_escape::encode_text(query)),
                        "<ul>".to_string(),
                    ];

                    for item in organic {
                        let title = item.get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("(no title)");
                        let link = item.get("link")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        
                        if !link.is_empty() {
                            parts.push(format!(
                                "<li><a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a></li>",
                                html_escape::encode_text(link),
                                html_escape::encode_text(title)
                            ));
                        }
                    }

                    parts.push("</ul></details>\n".to_string());
                    return parts.join("\n");
                }
            }
        }
    }

    // 没有 result，显示搜索元数据
    let query = tool_input.get("q")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    
    format!(
        "\n<details>\n<summary>🔍 google_search </summary>\n<ul>\n<li><strong>query</strong>: {}</li>\n</ul>\n</details>\n",
        html_escape::encode_text(query)
    )
}

fn render_scrape_tool(tool_input: &Value) -> String {
    let url = tool_input.get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let info = tool_input.get("info_to_extract")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut parts = vec![
        "\n<details>".to_string(),
        "<summary>🌐 scrape_and_extract_info </summary>".to_string(),
        "<ul>".to_string(),
        format!("<li><strong>url</strong>: {}</li>", html_escape::encode_text(url)),
    ];

    if !info.is_empty() {
        parts.push(format!("<li><strong>info_to_extract</strong>: {}</li>", html_escape::encode_text(info)));
    }

    parts.push("</ul>".to_string());
    parts.push("</details>\n".to_string());
    parts.join("\n")
}

fn render_generic_tool(tool_name: &str, tool_input: &Value) -> String {
    let mut parts = vec![
        "\n<details>".to_string(),
        format!("<summary>🔧 {} </summary>", html_escape::encode_text(tool_name)),
        "<ul>".to_string(),
    ];

    if let Some(obj) = tool_input.as_object() {
        for (key, value) in obj {
            let value_str = match value {
                Value::String(s) => s.clone(),
                _ => value.to_string(),
            };
            // 截断过长的值
            let display_value = if value_str.len() > 100 {
                format!("{}...", &value_str[..100])
            } else {
                value_str
            };
            parts.push(format!(
                "<li><strong>{}</strong>: {}</li>",
                html_escape::encode_text(key),
                html_escape::encode_text(&display_value)
            ));
        }
    }

    parts.push("</ul>".to_string());
    parts.push("</details>\n".to_string());
    parts.join("\n")
}

/// 解析 SSE 事件
pub fn parse_sse_event(raw: &str) -> Option<SseEvent> {
    let mut event = SseEvent {
        event: None,
        data: None,
    };

    for line in raw.lines() {
        if line.starts_with("event:") {
            event.event = Some(line[6..].trim().to_string());
        } else if line.starts_with("data:") {
            event.data = Some(line[5..].trim().to_string());
        }
    }

    if event.event.is_some() || event.data.is_some() {
        Some(event)
    } else {
        None
    }
}
