# Build stage
FROM rust:1.75-alpine AS builder

RUN apk add --no-cache musl-dev openssl-dev openssl-libs-static pkgconf

WORKDIR /app

# 复制 Cargo 文件用于缓存依赖
COPY Cargo.toml Cargo.lock* ./

# 创建虚拟 src 用于缓存依赖构建
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release || true
RUN rm -rf src

# 复制实际源码并构建
COPY src ./src
RUN touch src/main.rs && cargo build --release

# Runtime stage
FROM alpine:3.19

RUN apk add --no-cache ca-certificates

WORKDIR /app

COPY --from=builder /app/target/release/miro-thinker /app/miro-thinker

ENV PORT=8001
ENV RUST_LOG=info

EXPOSE 8001

CMD ["/app/miro-thinker"]
