//! HTTP 请求处理器

use axum::{
    body::Body,
    http::StatusCode,
    response::{IntoResponse, Json, Response},
};
use futures::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

use crate::models::{
    ChatCompletion, ChatCompletionRequest, Choice, MessageContent, ModelInfo, ModelList, Usage,
};
use crate::upstream::{non_stream_chat_completion, stream_chat_completion};
use crate::MODEL_NAME;

/// 根路径
pub async fn root() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "name": "MiroThinker OpenAI Compatible Server",
        "version": "1.0.0",
        "endpoints": [
            "/v1/models",
            "/v1/chat/completions",
            "/health"
        ]
    }))
}

/// 健康检查
pub async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "timestamp": chrono::Utc::now().timestamp()
    }))
}

/// 模型列表
pub async fn list_models() -> Json<ModelList> {
    Json(ModelList {
        object: "list".to_string(),
        data: vec![ModelInfo {
            id: MODEL_NAME.to_string(),
            object: "model".to_string(),
            created: chrono::Utc::now().timestamp(),
            owned_by: "miromind".to_string(),
        }],
    })
}

/// 聊天补全
pub async fn chat_completions(
    Json(request): Json<ChatCompletionRequest>,
) -> Result<Response, (StatusCode, String)> {
    if request.messages.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "messages cannot be empty".to_string(),
        ));
    }

    if request.stream {
        // 流式响应
        let stream = stream_chat_completion(request.messages).await;
        
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, std::io::Error>>(100);
        
        tokio::spawn(async move {
            let mut stream = stream;
            while let Some(chunk) = stream.next().await {
                if tx.send(Ok(chunk)).await.is_err() {
                    break;
                }
            }
        });

        let body = Body::from_stream(ReceiverStream::new(rx));

        Ok(Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-cache")
            .header("connection", "keep-alive")
            .header("x-accel-buffering", "no")
            .body(body)
            .unwrap())
    } else {
        // 非流式响应
        let content = non_stream_chat_completion(request.messages.clone()).await;

        let prompt_tokens: u32 = request
            .messages
            .iter()
            .map(|m| m.content.len() as u32)
            .sum();
        let completion_tokens = content.len() as u32;

        let response = ChatCompletion {
            id: format!("chatcmpl-{}", &uuid::Uuid::new_v4().to_string()[..8]),
            object: "chat.completion".to_string(),
            created: chrono::Utc::now().timestamp(),
            model: MODEL_NAME.to_string(),
            choices: vec![Choice {
                index: 0,
                delta: None,
                message: Some(MessageContent {
                    role: "assistant".to_string(),
                    content,
                }),
                finish_reason: Some("stop".to_string()),
            }],
            usage: Some(Usage {
                prompt_tokens,
                completion_tokens,
                total_tokens: prompt_tokens + completion_tokens,
            }),
        };

        Ok(Json(response).into_response())
    }
}
