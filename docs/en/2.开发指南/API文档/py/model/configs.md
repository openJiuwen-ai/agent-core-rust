# Config types

[Module overview](../model.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/types.py`.

## ModelClientConfig

```python
ModelClientConfig(
    client_id=None,          # defaults to a UUID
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

- Defaults follow `openjiuwen 0.1.23`. Each client receives a UUID once, at construction. A provider, key or base address supplied as `None` maps to an empty string in Core.
- `custom_headers` maps to `headers`. The FFI translates the three Python transport options to [ModelTransportOptions](../../core/models/model.md) and preserves provider-specific extras separately.
- `verify_ssl` and `use_shared_llm_http_client` accept booleans and common boolean strings. The string `"false"` maps to `False`. Unknown values raise `ValueError`.
- Set `use_shared_llm_http_client=False` to disable process-wide sharing. A configured `ssl_cert` always selects a private pool. Recreate the client after rotating the certificate.
- `timeout` and enabled stream limits must be finite positive numbers of seconds. Set either stream limit to `None` to disable it. OpenAI, InferenceAffinity and custom streams reset the clock only for text, reasoning, tool names or argument fragments. The first HTTP deadline includes connection setup, retries and response headers. The total HTTP request timeout still applies. A stream timeout raises `BaseError` and requests cancellation of the in-flight call.

`client_provider` accepts `ProviderType` or a string. Built-in names and enum values match case insensitively. When no base URL is supplied, `endpoint_profile="ollama"` or `"lmstudio"` fills in the corresponding local endpoint. Configuration types include `LLMApiMode`, `LLMAuthMode` and `LLMExtensionsConfig` with `KVCacheExtensionConfig` and `ResponsesExtensionConfig`. The selected client determines protocol and authentication support. Accepting a configuration does not guarantee native Rust provider support.

## ModelRequestConfig

```python
ModelRequestConfig(
    model_name="", temperature=None, top_p=None, max_tokens=None, stop=None,
    context_window=None, reasoning=None, **extra,
)
```

- `model` is an alias for `model_name`. Unspecified `temperature` and `top_p` remain `None`. Providers receive explicit values including `0.0`.
- `stop` must be a `str` or `None` (core is `Option<String>`); passing a list raises `ValueError`.
- Unknown keys (e.g. `extra_request_kwargs`) are flattened to the top level and forwarded to the provider by core.

Both provide `to_wire()` / `from_wire()` / `model_dump()` / `to_dict()` and expose `extra` keys as attributes (matching pydantic `extra="allow"`).
