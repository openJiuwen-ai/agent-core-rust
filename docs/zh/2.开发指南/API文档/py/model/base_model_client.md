# openjiuwen_py.model.BaseModelClient

[模块总览](../model.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/base.py`（Rust：`crates/ffi/py/src/model_bridge.rs`）。

## 签名

```python
class BaseModelClient(abc.ABC):
    __client_name__: str = ""
    __client_type__: str = "llm"

    def __init__(self, model_config=None, model_client_config=None, **kwargs) -> None: ...
    def get_client_name(self) -> str: ...

    @abc.abstractmethod
    async def invoke(
        self,
        messages,
        *,
        tools=None,
        temperature=None,
        top_p=None,
        model=None,
        max_tokens=None,
        stop=None,
        output_parser=None,
        timeout=None,
        **kwargs,
    ) -> AssistantMessage: ...

    async def stream(self, messages, **kwargs) -> AsyncIterator[AssistantMessageChunk]: ...
```

**自动注册**：子类设置 `__client_name__` / `__client_type__` 后，定义类时自动注册 `llm_<name>`（handler key）与 `<name>`（provider 别名），并把 `llm_<name>` 同步进 `openjiuwen_py.common.get_client_registry()`（满足 `get_client_registry().list_clients()` 断言）。

注册类时，首次调用或访问 `Model._client` 会按 `inspect.signature` 选择构造方式，依次尝试绑定两个位置参数、两个关键字参数或无参。签名不可内省时使用两个位置参数。每次初始化只调用一次构造器，缺失的 `model_config` 传入 `None`。并发调用等待同一次初始化并共享成功创建的实例。构造失败后可重试。同一线程在构造器中递归访问该模型的 `_client` 会抛出 `RuntimeError`。

**取消**：`submit` 会把在途 `call_id` 登记到 abort handle 表；`cancel(call_id)` 命中时 `abort()` 后台任务并返回 `CancelOutcome::Accepted`（未命中返回 `NotFound`），联动 `CancelOnDrop` 取消在途 Python future。登记与 `spawn` 在**同一把锁内**完成（先拿锁再 `spawn` + `insert`），保证任务内 `InFlightGuard::drop` 一定排在 `insert` 之后，极快结束的任务不会让 `call_id` 永久滞留在表里。调用方提前中断 `Model.stream(...)` 时，包装层 `finally` 会 `close()` 底层流（`close()` 不阻塞调用线程，见 `Model.stream` 的取消语义），触发 core `CallGuard::drop` → `cancel`，后台任务不再继续拉流。

**handler 隔离**：handler 按**该 Model 自己的 `client_id` 瞬时注册**（`Model::new` 同步创建 `FunctionModelClient` 并直接持有 `Arc<dyn CustomModelHandler>`，随后 RAII 守卫立即从 core 全局表注销）。因此同一 provider 的多个 Model 各自独立实例化、互不覆盖，也没有「先注销再注册」的竞态窗口；显式传入重复 `client_id` 时退到临时唯一槽位键。类注册时用 `(model_config, model_client_config)` 实例化（签名不兼容时回退无参构造），实例注册直接复用。

自定义客户端的 `invoke` 和 `stream` 在调用方 `contextvars.Context` 的独立副本中运行。生成器在同一次调用的各分片间复用该副本。非流式结果会保留 JSON 结构的 `content`、`metadata` 和 `parser_content`，流式分片的 `content` 仍为文本。Core 合并分片时会忽略 `logprobs`。

**默认 `stream`**：把 `invoke` 结果作为单个分片产出；需要真流时覆写。

## 注册函数

```python
from openjiuwen_py.model import (
    register_model_client,   # (name, client, aliases=None) -> key
    unregister_model_client, # (name) -> bool
    clear_model_clients,     # () -> int（pytest 隔离）
    list_model_clients,      # () -> list[str]
    resolve_model_client,    # (provider) -> key | None
)
```

同名注册替换原条目。共享别名归最后注册者，别名覆盖其他主名会抛出 `ValueError`。`unregister_model_client(name)` 按主名或当前别名删除对应路由。`clear_model_clients()` 清空模型路由并返回删除的主名数量。两者都保留已有 `Model` 实例和公共 HTTP 客户端。

`invoke` 和 `stream` 均转发合并后的 `seed`、`user` 与提供商扩展字段。扩展字段不能覆盖 `messages`、`model`、`tools`、`timeout` 或 `output_parser`。

## 示例

```python
class MockModelClient(BaseModelClient):
    __client_name__ = "mock"
    __client_type__ = "llm"

    async def invoke(self, messages, **kwargs) -> AssistantMessage:
        return AssistantMessage(content="mock reply")

model = Model(
    model_client_config=ModelClientConfig(client_provider="mock", api_key="mock", api_base="mock"),
    model_config=ModelRequestConfig(model_name="mock"),
)
```
