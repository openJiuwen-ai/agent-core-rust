//! Migrated from Java
//! `extension-contract/.../store/kv/InMemoryKvStoreFunctionalTest.java`.
//!
//! Rust differences:
//! - The Java standalone/cluster/pipeline classes are unified into
//!   `InProcessRedisClient` (implements both `RedisClient` and `BaseKVStore`);
//!   cluster mode is an `as_cluster()` marker.
//! - `RedisClientFactory` exposes `create_in_process_client`,
//!   `create_in_memory_client` and `create_standalone_client` (returns
//!   `Unsupported`); there is no `createClient(Map)`/URL-validation surface.
//! - `RedisKvTextUtil.decodeUtf8Text(Object)` becomes
//!   `decode_utf8_text(RedisValue)`.

use openjiuwen_core::store::kv::redis_client_factory::{
    create_in_memory_client, create_in_process_client, create_standalone_client,
};
use openjiuwen_core::store::kv::redis_kv_text_util::decode_utf8_text;
use openjiuwen_core::store::kv::{BaseKVStore, RedisClient, RedisValue};

fn text(s: &str) -> RedisValue {
    RedisValue::String(s.to_string())
}

fn as_list(value: RedisValue) -> Vec<RedisValue> {
    match value {
        RedisValue::List(list) => list,
        other => panic!("expected list, got {other:?}"),
    }
}

#[test]
fn in_memory_client_should_support_set_nx_expiry_delete_mget_and_scan() {
    let client = create_in_process_client();

    BaseKVStore::set(&client, "user:2", &text("bob")).unwrap();
    BaseKVStore::set(&client, "user:1", &text("alice")).unwrap();
    BaseKVStore::set(&client, "order:1", &text("o1")).unwrap();
    assert!(
        BaseKVStore::exclusive_set(&client, "user:3", &text("carol"), None).unwrap()
    );
    assert!(
        !BaseKVStore::exclusive_set(&client, "user:3", &text("overwrite"), None).unwrap()
    );
    assert_eq!(
        BaseKVStore::get(&client, "user:3").unwrap(),
        text("carol")
    );

    assert!(BaseKVStore::is_exists(&client, "user:1").unwrap());
    assert!(!BaseKVStore::is_exists(&client, "missing").unwrap());
    assert_eq!(
        RedisClient::delete_many(&client, &["user:1", "missing"]).unwrap(),
        Some(RedisValue::Long(1))
    );
    assert_eq!(
        BaseKVStore::get(&client, "user:1").unwrap(),
        RedisValue::Null
    );

    assert_eq!(
        BaseKVStore::mget(&client, &["user:2", "order:1", "missing"]).unwrap(),
        vec![text("bob"), text("o1"), RedisValue::Null]
    );
    assert_eq!(
        as_list(RedisClient::scan(&client, "*").unwrap().unwrap()),
        vec![text("order:1"), text("user:2"), text("user:3")]
    );
    assert_eq!(
        as_list(RedisClient::scan(&client, "user:*").unwrap().unwrap()),
        vec![text("user:2"), text("user:3")]
    );
    assert_eq!(
        as_list(RedisClient::scan(&client, "order:*").unwrap().unwrap()),
        vec![text("order:1")]
    );

    assert_eq!(
        RedisClient::expire(&client, "user:3", 0).unwrap(),
        Some(RedisValue::Bool(true))
    );
    assert!(!BaseKVStore::is_exists(&client, "user:3").unwrap());
    assert_eq!(
        RedisClient::expire(&client, "user:3", 10).unwrap(),
        Some(RedisValue::Bool(false))
    );

    let (timed, clock) = openjiuwen_core::store::kv::InProcessRedisClient::with_manual_clock(100);
    assert!(
        BaseKVStore::exclusive_set(&timed, "temp", &text("value"), Some(1)).unwrap()
    );
    assert_eq!(BaseKVStore::get(&timed, "temp").unwrap(), text("value"));
    BaseKVStore::set(&timed, "temp", &text("replacement")).unwrap();
    clock.advance_to(200);
    assert_eq!(
        BaseKVStore::get(&timed, "temp").unwrap(),
        text("replacement")
    );
}

#[test]
fn pipeline_should_run_expire_operations_once_and_cluster_client_should_share_semantics() {
    let client = create_in_process_client();
    BaseKVStore::set(&client, "k1", &text("v1")).unwrap();
    BaseKVStore::set(&client, "k2", &text("v2")).unwrap();

    let mut pipeline = RedisClient::pipeline(&client).unwrap().expect("pipeline");
    assert!(pipeline.expire("k1", 0));
    assert!(pipeline.expire("missing", 0));
    assert!(pipeline.expire("k2", 30));
    assert!(pipeline.execute());
    assert!(!BaseKVStore::is_exists(&client, "k1").unwrap());
    assert_eq!(BaseKVStore::get(&client, "k2").unwrap(), text("v2"));

    let mut second = RedisClient::pipeline(&client).unwrap().expect("pipeline");
    assert!(second.expire("k2", 0));
    assert!(second.execute());
    assert!(!BaseKVStore::is_exists(&client, "k2").unwrap());

    let cluster = create_in_memory_client();
    assert!(cluster.is_cluster());
    BaseKVStore::set(&cluster, "ck", &text("cv")).unwrap();
    assert_eq!(BaseKVStore::get(&cluster, "ck").unwrap(), text("cv"));
    assert!(BaseKVStore::is_exists(&cluster, "ck").unwrap());
    assert_eq!(
        RedisClient::delete_many(&cluster, &["ck"]).unwrap(),
        Some(RedisValue::Long(1))
    );
}

#[test]
fn factory_should_select_in_memory_clients_and_reject_unsupported_urls() {
    let injected = create_in_process_client();
    BaseKVStore::set(&injected, "k", &text("v")).unwrap();
    assert_eq!(BaseKVStore::get(&injected, "k").unwrap(), text("v"));

    let cluster = create_in_memory_client();
    assert!(cluster.is_cluster());
    assert!(!injected.is_cluster());

    assert!(create_standalone_client("http://127.0.0.1:6379").is_err());
    assert!(create_standalone_client("redis:///missing-host").is_err());
}

#[test]
fn decode_utf8_text_should_handle_bytes_strings_numbers_booleans_and_null() {
    assert_eq!(decode_utf8_text(RedisValue::Null), None);
    assert_eq!(
        decode_utf8_text(RedisValue::Bytes("hello-中文".as_bytes().to_vec())),
        Some("hello-中文".to_string())
    );
    assert_eq!(decode_utf8_text(text("text")), Some("text".to_string()));
    assert_eq!(decode_utf8_text(RedisValue::Int(42)), Some("42".to_string()));
    assert_eq!(
        decode_utf8_text(RedisValue::Bool(true)),
        Some("true".to_string())
    );
}
