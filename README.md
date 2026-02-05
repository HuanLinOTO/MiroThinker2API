# MiroThinker

OpenAI 兼容的 MiroMind.ai API 代理服务器，使用 Rust 编写。

## 功能

- ✅ OpenAI 兼容的 `/v1/chat/completions` 端点
- ✅ 流式 (SSE) 和非流式响应
- ✅ 多轮对话支持（自动拼接历史）
- ✅ 工具调用 HTML 渲染
- ✅ `<think>` 标签处理

## 快速开始

### 使用 Docker

```bash
docker run -d -p 8001:8001 ghcr.io/yourusername/miro-thinker:latest
```

### 使用预编译二进制

从 [Releases](https://github.com/yourusername/miro-thinker/releases) 下载对应平台的二进制文件：

- `miro-thinker-linux-amd64` - Linux x64
- `miro-thinker-darwin-amd64` - macOS Intel
- `miro-thinker-darwin-arm64` - macOS Apple Silicon
- `miro-thinker-windows-amd64.exe` - Windows x64

```bash
# Linux/macOS
chmod +x miro-thinker-*
./miro-thinker-linux-amd64

# Windows
miro-thinker-windows-amd64.exe
```

### 从源码构建

```bash
# 安装 Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 构建
cargo build --release

# 运行
./target/release/miro-thinker
```

## 配置

环境变量：

| 变量 | 默认值 | 说明 |
|------|--------|------|
| `PORT` | `8001` | 服务器端口 |
| `RUST_LOG` | `info` | 日志级别 |

## API 端点

### GET /v1/models

获取可用模型列表。

### POST /v1/chat/completions

OpenAI 兼容的聊天补全接口。

```bash
curl -X POST http://localhost:8001/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "miromind",
    "messages": [{"role": "user", "content": "Hello!"}],
    "stream": true
  }'
```

### GET /health

健康检查端点。

## 开发

```bash
# 运行（开发模式）
cargo run

# 运行测试
cargo test

# 格式化代码
cargo fmt

# 检查代码
cargo clippy
```

## License

MIT
