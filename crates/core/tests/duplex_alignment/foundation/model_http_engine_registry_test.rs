use super::http::*;
use openjiuwen_core::models::ModelClientConfig;
use std::sync::Arc;

struct Empty;
impl ModelHttpEngineProvider for Empty {
    fn create(&self, _: &ModelClientConfig) -> Option<Arc<dyn ModelHttpEngine>> {
        None
    }
}
struct Broken;
impl ModelHttpEngineProvider for Broken {
    fn create(&self, _: &ModelClientConfig) -> Option<Arc<dyn ModelHttpEngine>> {
        panic!("broken test provider")
    }
}
#[tokio::test]
async fn creation_falls_back_and_stale_unregister_cannot_clear_replacement() {
    let _guard = super::REGISTRY.lock().await;
    clear();
    let mut cfg = super::config();
    let built_in = create(&cfg).unwrap();
    let a: Arc<dyn ModelHttpEngineProvider> = Arc::new(super::Provider(built_in.clone()));
    register(a.clone());
    assert!(has_external(""));
    assert!(!has_external("DefAUlt"));
    assert!(Arc::ptr_eq(&current().unwrap(), &a));
    assert!(Arc::ptr_eq(&create(&cfg).unwrap(), &built_in));
    cfg.extra_fields = Some(serde_json::json!({(PROVIDER_PROPERTY):"default"}));
    assert!(!Arc::ptr_eq(&create(&cfg).unwrap(), &built_in));
    cfg.extra_fields = None;
    let b: Arc<dyn ModelHttpEngineProvider> = Arc::new(Empty);
    register(b.clone());
    assert!(!clear_if_current(&a));
    assert!(create(&cfg).is_ok());
    assert!(clear_if_current(&b));
    assert!(!has_external(""));
    register(Arc::new(Broken));
    assert!(create(&cfg).is_ok());
    clear();
}
