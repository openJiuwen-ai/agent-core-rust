# 配置类型

[模块总览](../model.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/types.py`。

## ModelClientConfig

```python
ModelClientConfig(
    client_id=None,          # 缺省生成 UUID
    client_provider="",
    api_key="",
    api_base="",
    timeout=360.0,
    stream_first_chunk_timeout=300.0,
    stream_idle_timeout=180.0,
    max_retries=0,
    use_shared_llm_http_client=True,
    verify_ssl=True,
    ssl_cert=None,
    custom_headers=None,
    api_mode=None,
    auth_mode="api_key",
    endpoint_profile=None,
    extensions={},
    legacy_client_provider=None,
    intelli_router=None,
    **extra,
)
```

- 默认值按 `openjiuwen 0.1.23` 设置。客户端只在初始化时分配一次 UUID。提供方、密钥、地址的 `None` 在进入 Core 时会转为空字符串。
- `custom_headers` 映射到 `headers`。Python 侧保留连接池和两个流式时限参数，FFI 显式转换为 [ModelTransportOptions](../../core/models/model.md)。提供方扩展参数独立保留。
- `verify_ssl` 和 `use_shared_llm_http_client` 接受布尔值与常见的布尔字符串。字符串 `"false"` 按 `False` 处理，无法识别的值会抛出 `ValueError`。
- `use_shared_llm_http_client=False` 关闭进程内共享。指定 `ssl_cert` 始终使用独立连接池，更换证书后需重新创建客户端。
- `timeout` 和启用的流式时限均为有限正数，单位为秒。设为 `None` 可分别关闭首片或片间时限。OpenAI、InferenceAffinity 和自定义客户端仅在正文、推理文本、工具名称或参数片段出现时重置计时。HTTP 首片时限包括建连、重试和等待响应头。HTTP 请求总时限仍有效。流式超时会抛出 `BaseError` 并请求取消在途调用。

`client_provider` 接受 `ProviderType` 或字符串。内置名称和枚举值按大小写无关方式匹配。若省略地址，`endpoint_profile="ollama"` 和 `"lmstudio"` 可填入对应的本地端点。配置对象提供 `LLMApiMode`、`LLMAuthMode` 和 `LLMExtensionsConfig`，包括 `KVCacheExtensionConfig` 与 `ResponsesExtensionConfig`。协议和认证能力由实际客户端决定。可构造对应配置并不保证 Rust 内置提供方支持该协议。

## ModelRequestConfig

```python
ModelRequestConfig(
    model_name="", temperature=None, top_p=None, max_tokens=None, stop=None,
    context_window=None, reasoning=None, **extra,
)
```

- 可用 `model` 作为 `model_name` 的别名。未指定的 `temperature` 和 `top_p` 保持 `None`，显式给出的 `0.0` 会传递给提供方。
- `stop` 必须是 `str` 或 `None`（core 是 `Option<String>`），传 list 会抛 `ValueError`。
- 未知键（如 `extra_request_kwargs`）拍平到 wire 顶层，由 core 透传给 provider。

两者都提供 `to_wire()` / `from_wire()` / `model_dump()` / `to_dict()`，并支持 `extra` 键的属性访问（对齐 pydantic `extra="allow"`）。
