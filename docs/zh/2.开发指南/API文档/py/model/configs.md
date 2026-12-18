# 配置类型

[模块总览](../model.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/types.py`。

## ModelClientConfig

```python
ModelClientConfig(
    client_id=None,          # 缺省 32 位 hex
    client_provider="",
    api_key="",
    api_base="",
    timeout=360.0,
    stream_first_chunk_timeout=300.0,
    stream_idle_timeout=60.0,
    max_retries=1,
    use_shared_llm_http_client=True,
    verify_ssl=True,
    ssl_cert=None,
    custom_headers=None,
    **extra,
)
```

- 默认值取 Python openjiuwen（`360.0` / `1` / `True`），与 core 默认（`60.0` / `3` / `false`）不同，因此 `to_wire()` 总是显式写出。
- core 的 `client_id` / `client_provider` / `api_key` / `api_base` 没有 `#[serde(default)]`，`None` 归一为 `""`。
- `client_id` 只在构造时生成一次：显式传 `None` / `""` 也会归一为稳定 id，`to_wire()` 不会每次产生新 UUID。
- `custom_headers` → wire 的 `headers`；`use_shared_llm_http_client`、`stream_first_chunk_timeout`、`stream_idle_timeout` 均直接写入 core `ModelClientConfig` 顶层字段（供 core 共享 HTTP 连接池与首包/空闲流式超时执行）；未知键拍平到 wire 顶层（core `extra_fields` 是 `#[serde(flatten)]`）。
- Python 默认显式传入 `use_shared_llm_http_client=True`。设为 `False` 可关闭进程内共享。配置 `ssl_cert` 时 Core 始终为新建的 HTTP 客户端使用独立连接池，更换证书后需重新创建客户端。
- OpenAI、InferenceAffinity 和自定义模型的流式调用都按秒限制等待首个模型分片和后续各分片的时间。将 `stream_first_chunk_timeout` 或 `stream_idle_timeout` 设为 `None` 可关闭对应时限。HTTP 客户端的首片时限覆盖建连、重试和等待响应头。SSE 注释和未组成分片的字节不会重置计时。HTTP 请求总超时 `timeout` 仍然生效。分片超时会抛出 `BaseError` 并请求取消在途调用。

## ModelRequestConfig

```python
ModelRequestConfig(model_name="", temperature=0.95, top_p=0.1, max_tokens=None, stop=None, **extra)
```

- `stop` 必须是 `str` 或 `None`（core 是 `Option<String>`），传 list 会抛 `ValueError`。
- 未知键（如 `extra_request_kwargs`）拍平到 wire 顶层，由 core 透传给 provider。

两者都提供 `to_wire()` / `from_wire()` / `model_dump()` / `to_dict()`，并支持 `extra` 键的属性访问（对齐 pydantic `extra="allow"`）。
