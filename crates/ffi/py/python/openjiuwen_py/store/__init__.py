"""`openjiuwen.core.foundation.store` query DSL and registry bindings."""

import json as _json

from .. import _rust
from .._rust import (
    BaseDbStore,
    BaseKVStore,
    BaseMemoryIndex,
    BaseVectorStore,
    SimpleMemoryIndex,
    StorageCodec,
)

__all__ = [
    "BaseDbStore",
    "BaseKVStore",
    "BaseMemoryIndex",
    "BaseVectorStore",
    "QueryExpr",
    "SimpleMemoryIndex",
    "StorageCodec",
    "array_index",
    "chain_filters",
    "checkpoint_get_default",
    "create_vector_store",
    "eq",
    "filter_user",
    "gt",
    "gte",
    "in_list",
    "is_not_null",
    "is_null",
    "json_key",
    "lt",
    "lte",
    "ne",
    "register_database_query_language",
    "register_milvus_support",
    "register_vector_store",
    "wildcard_match",
]


class QueryExpr:
    """Operator-overloaded wrapper over the Rust query AST."""

    __slots__ = ("_expr",)

    def __init__(self, expr: str) -> None:
        self._expr = expr

    def __and__(self, other: "QueryExpr") -> "QueryExpr":
        return QueryExpr(_rust.chain_filters([self._expr, other._expr]))

    def __or__(self, other: "QueryExpr") -> "QueryExpr":
        return QueryExpr(
            _json.dumps(
                {
                    "operator": "or",
                    "filters": [_json.loads(self._expr), _json.loads(other._expr)],
                }
            )
        )

    def __invert__(self) -> "QueryExpr":
        return QueryExpr(
            _json.dumps({"operator": "not", "filters": [_json.loads(self._expr)]})
        )

    def to_expr(self, database: str = "sql"):  # noqa: ARG002 - database kept for parity
        return _json.loads(self._expr)

    def to_json(self) -> str:
        return self._expr

    def __repr__(self) -> str:
        return f"QueryExpr({self._expr})"


def _value(value) -> str:
    return _json.dumps(value)


def eq(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.eq(field, _value(value)))


def ne(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.ne(field, _value(value)))


def gt(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.gt(field, _value(value)))


def gte(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.gte(field, _value(value)))


def lt(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.lt(field, _value(value)))


def lte(field: str, value) -> QueryExpr:
    return QueryExpr(_rust.lte(field, _value(value)))


def in_list(field: str, values) -> QueryExpr:
    return QueryExpr(_rust.in_list(field, _value(list(values))))


def is_null(field: str) -> QueryExpr:
    return QueryExpr(_rust.is_null(field))


def is_not_null(field: str) -> QueryExpr:
    return QueryExpr(_rust.is_not_null(field))


def json_key(field: str, key: str) -> QueryExpr:
    return QueryExpr(_rust.json_key(field, key))


def array_index(field: str, index: int) -> QueryExpr:
    return QueryExpr(_rust.array_index(field, index))


def filter_user(user_ids) -> QueryExpr:
    return QueryExpr(_rust.filter_user(_value(list(user_ids))))


def wildcard_match(field: str, pattern: str) -> QueryExpr:
    return QueryExpr(_rust.wildcard_match(field, pattern))


def chain_filters(*filters: QueryExpr) -> QueryExpr:
    return QueryExpr(_rust.chain_filters([f._expr for f in filters]))


def checkpoint_get_default() -> str:
    return _rust.checkpoint_get_default()


# ---------------------------------------------------------------- registries
_VECTOR_STORES: dict[str, object] = {}
_QUERY_LANGUAGES: dict[str, object] = {}
_MILVUS_SUPPORT = False


def register_vector_store(name: str, factory) -> None:
    """Register a vector-store backend at runtime."""
    _VECTOR_STORES[str(name)] = factory


def create_vector_store(config=None, **kwargs):
    """Create a vector store from a registered backend."""
    if isinstance(config, str):
        name = config
    elif isinstance(config, dict):
        name = config.get("store_type") or config.get("type") or config.get("name") or ""
        kwargs = {**config, **kwargs}
    else:
        name = kwargs.pop("store_type", kwargs.pop("type", kwargs.pop("name", "")))
    factory = _VECTOR_STORES.get(str(name))
    if factory is None:
        raise KeyError(f"vector store backend not registered: {name!r}")
    return factory(**kwargs) if callable(factory) else factory


def register_milvus_support() -> None:
    """Mark Milvus support as registered (idempotent)."""
    global _MILVUS_SUPPORT
    _MILVUS_SUPPORT = True


def register_database_query_language(name: str, definition) -> None:
    """Register a database query-language definition."""
    _QUERY_LANGUAGES[str(name)] = definition
