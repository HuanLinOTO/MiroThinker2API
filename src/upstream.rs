//! 上游 API 调用

use crate::models::ChatMessage;
use crate::processor::{parse_sse_event, StreamProcessor};
use crate::UPSTREAM_BASE_URL;
use futures::StreamExt;
use reqwest::Client;
use tokio_stream::Stream;
use std::pin::Pin;

/// 将多轮对话历史拼接成单条消息
pub fn merge_messages_to_single_prompt(messages: &[ChatMessage]) -> String {
    if messages.len() == 1 {
        return messages[0].content.clone();
    }

    let parts: Vec<String> = messages
        .iter()
        .map(|msg| {
            let content = msg.content.trim();
            match msg.role.as_str() {
                "system" => format!("[系统指令]\n{}", content),
                "user" => format!("[用户]\n{}", content),
                "assistant" => format!("[助手]\n{}", content),
                role => format!("[{}]\n{}", role, content),
            }
        })
        .collect();

    parts.join("\n\n")
}

/// 获取上游 session cookie
async fn get_session(client: &Client) -> Result<String, reqwest::Error> {
    let response = client
        .get(format!("{}/api/config", UPSTREAM_BASE_URL))
        .header("accept", "application/json")
        .header("cache-control", "no-cache")
        .send()
        .await?;

    // 从 Set-Cookie header 获取
    let mut cookies = Vec::new();
    for cookie in response.cookies() {
        cookies.push(format!("{}={}", cookie.name(), cookie.value()));
    }
    
    if !cookies.is_empty() {
        return Ok(cookies.join("; "));
    }
    
    // 尝试从 JSON body 获取
    if let Ok(data) = response.json::<serde_json::Value>().await {
        if let Some(cookie) = data.get("cookie").or(data.get("cookies")) {
            if let Some(s) = cookie.as_str() {
                return Ok(s.to_string());
            }
        }
    }

    Ok(String::new())
}

/// 流式调用上游 API
pub async fn stream_chat_completion(
    messages: Vec<ChatMessage>,
) -> Pin<Box<dyn Stream<Item = String> + Send>> {
    let stream = async_stream::stream! {
        let client = Client::builder()
            .cookie_store(true)
            .build()
            .unwrap();

        let mut processor = StreamProcessor::new();

        // 发送初始 chunk (role)
        yield processor.make_chunk("");

        // 获取 session
        let cookie_str = match get_session(&client).await {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to get session: {}", e);
                yield processor.make_done_chunk();
                return;
            }
        };

        // 将多轮对话拼接成单条消息
        let merged_content = merge_messages_to_single_prompt(&messages);

        // 准备请求
        let request_body = serde_json::json!({
            "messages": [{"role": "user", "content": merged_content}],
            "debug": false
        });

        let response = match client
            .post(format!("{}/api/chat/stream", UPSTREAM_BASE_URL))
            .header("accept", "*/*")
            .header("accept-language", "zh-CN,zh;q=0.9")
            .header("authorization", "")
            .header("cache-control", "no-cache")
            .header("content-type", "application/json")
            .header("pragma", "no-cache")
            .header("cookie", &cookie_str)
            .header("referer", format!("{}/", UPSTREAM_BASE_URL))
            .json(&request_body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Failed to send request: {}", e);
                yield processor.make_done_chunk();
                return;
            }
        };

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();

        while let Some(chunk_result) = stream.next().await {
            let chunk = match chunk_result {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("Stream error: {}", e);
                    break;
                }
            };

            buffer.push_str(&String::from_utf8_lossy(&chunk));

            // 解析 SSE 事件
            while let Some(sep_idx) = buffer.find("\n\n").or_else(|| buffer.find("\r\n\r\n")) {
                let sep_len = if buffer[sep_idx..].starts_with("\r\n\r\n") { 4 } else { 2 };
                let raw_event = buffer[..sep_idx].to_string();
                buffer = buffer[sep_idx + sep_len..].to_string();

                if let Some(event) = parse_sse_event(&raw_event) {
                    if let Some(content) = processor.process_event(&event) {
                        processor.full_response.push_str(&content);
                        yield processor.make_chunk(&content);
                    }
                }
            }
        }

        // 处理剩余 buffer
        if !buffer.trim().is_empty() {
            if let Some(event) = parse_sse_event(buffer.trim()) {
                if let Some(content) = processor.process_event(&event) {
                    processor.full_response.push_str(&content);
                    yield processor.make_chunk(&content);
                }
            }
        }

        // 发送结束标记
        yield processor.make_done_chunk();
    };

    Box::pin(stream)
}

/// 非流式调用（收集所有流式输出）
pub async fn non_stream_chat_completion(messages: Vec<ChatMessage>) -> String {
    use futures::StreamExt;
    
    let mut full_content = String::new();
    let mut stream = stream_chat_completion(messages).await;

    while let Some(chunk_str) = stream.next().await {
        if chunk_str.starts_with("data: ") && !chunk_str.starts_with("data: [DONE]") {
            if let Ok(chunk_data) = serde_json::from_str::<serde_json::Value>(&chunk_str[6..]) {
                if let Some(content) = chunk_data
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|c| c.get("delta"))
                    .and_then(|d| d.get("content"))
                    .and_then(|c| c.as_str())
                {
                    full_content.push_str(content);
                }
            }
        }
    }

    full_content
}
