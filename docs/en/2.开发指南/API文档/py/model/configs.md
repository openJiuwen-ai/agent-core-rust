# Config types

[Module overview](../model.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/types.py`.

## ModelClientConfig

```python
ModelClientConfig(
    client_id=None,          # defaults to a 32-char hex id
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

- Defaults follow Python openjiuwen (`360.0` / `1` / `True`), which differ from the core defaults (`60.0` / `3` / `false`), so `to_wire()` always writes them explicitly.
- core's `client_id` / `client_provider` / `api_key` / `api_base` have no `#[serde(default)]`; `None` is normalised to `""`.
- `client_id` is generated once at construction: an explicit `None` / `""` is normalised to a stable id, so `to_wire()` never produces a new UUID per call.
- `custom_headers` maps to the wire `headers`; `use_shared_llm_http_client`, `stream_first_chunk_timeout`, and `stream_idle_timeout` are serialized directly to core `ModelClientConfig` fields (driving core's shared HTTP client pool and first-chunk / idle stream timeouts); unknown keys are flattened to the top level (core `extra_fields` is `#[serde(flatten)]`).
- Python explicitly passes `use_shared_llm_http_client=True` by default. Set it to `False` to disable process-wide sharing. A configured `ssl_cert` always gives each new HTTP client its own pool. Recreate the client after rotating the certificate.
- OpenAI, InferenceAffinity and custom model streams apply `stream_first_chunk_timeout` to the first model chunk and `stream_idle_timeout` to each subsequent wait. Both limits use seconds. Set either to `None` to disable that limit. For HTTP clients the first limit includes connection setup, retries and response headers. SSE comments and partial bytes do not reset these timers. The overall HTTP request `timeout` still applies. A chunk timeout raises `BaseError` and requests cancellation of the in-flight call.

## ModelRequestConfig

```python
ModelRequestConfig(model_name="", temperature=0.95, top_p=0.1, max_tokens=None, stop=None, **extra)
```

- `stop` must be a `str` or `None` (core is `Option<String>`); passing a list raises `ValueError`.
- Unknown keys (e.g. `extra_request_kwargs`) are flattened to the top level and forwarded to the provider by core.

Both provide `to_wire()` / `from_wire()` / `model_dump()` / `to_dict()` and expose `extra` keys as attributes (matching pydantic `extra="allow"`).
