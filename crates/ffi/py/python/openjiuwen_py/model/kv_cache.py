"""按会话解析 KV Cache 亲和关系，具体模型参数由支持该协议的客户端生成。"""

from __future__ import annotations

from collections.abc import Mapping

KV_CACHE_AFFINITY_SESSION_ID_ENV = "kv_cache_affinity_session_id"
KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV = "kv_cache_affinity_parent_session_id"


def _normalize_id(value) -> str | None:
    return (value.strip() or None) if isinstance(value, str) else None


def _session_lineage(session) -> tuple[str | None, str | None]:
    get_identity = getattr(session, "get_cache_identity", None)
    if callable(get_identity):
        identity = get_identity()
        cache_id = _normalize_id(getattr(identity, "cache_id", None))
        if cache_id:
            return cache_id, _normalize_id(getattr(identity, "parent_cache_id", None)) or cache_id

    session_id = _normalize_id(session.get_env(KV_CACHE_AFFINITY_SESSION_ID_ENV))
    session_id = session_id or _normalize_id(session.get_session_id())
    get_parent = getattr(session, "get_parent_session_id", None)
    parent_id = _normalize_id(get_parent()) if callable(get_parent) else None
    parent_id = parent_id or _normalize_id(session.get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV))
    return session_id, parent_id or session_id


def _affinity_kwargs(client, agent, session) -> dict:
    config = getattr(getattr(agent, "config", None), "kv_cache_affinity_config", None)
    if isinstance(config, Mapping):
        enabled = config.get("enable_kv_cache_affinity")
    else:
        enabled = getattr(config, "enable_kv_cache_affinity", False)
    if enabled is not True:
        return {}

    # 实例覆写 invoke/stream 时桥接对象是 Model 本身，能力仍可能由底层客户端提供。
    supports = getattr(client, "supports_kv_cache_affinity", None)
    if not callable(supports):
        client = getattr(client, "_client", None)
        supports = getattr(client, "supports_kv_cache_affinity", None)
    if not callable(supports) or not supports():
        return {}
    build = getattr(client, "build_kv_cache_affinity_invoke_kwargs", None)
    if not callable(build):
        return {}

    session_id, parent_session_id = _session_lineage(session)
    extra = build(
        session=session,
        session_id=session_id,
        parent_session_id=parent_session_id,
        enable_kv_cache_affinity=True,
    )
    # 保留桥接层的参数语义，不允许提供方覆盖位置参数或在本轮插入额外工具。
    reserved = {"messages", "tools", "model", "timeout", "output_parser"}
    return {key: value for key, value in extra.items() if key not in reserved}
