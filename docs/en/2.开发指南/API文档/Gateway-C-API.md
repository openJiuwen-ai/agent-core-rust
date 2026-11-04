# Gateway C API and C++ Host

The optional facade lives in `crates/ffi/capi/src/gateway.rs`. Include `capi_include/openjiuwen/gateway.h` for standalone C ABI use, or `GatewayHost.hpp` for the merged TV C++ shim. Existing Agent ABI/default features are unchanged.

## Build

From the repository root:

```sh
cargo build --locked -p openjiuwen-capi --features gateway-wechat,gateway-sqlite
cargo test --locked -p openjiuwen-capi --features gateway-wechat,gateway-sqlite --lib -- --test-threads=1
```

`gateway` enables assembly, scheduling, policy and queries; `gateway-wechat` adds personal WeChat iLink; `gateway-sqlite` adds durable Core sessions. Select an existing model provider through Core features or the existing C model-provider registration. No new third-party package is introduced.

For OHOS set OHOS_LLVM, OHOS_NDK, JIUWEN_CORE_TREE, SHIM_OUT and SHIM_FEATURES=gateway-wechat,gateway-sqlite explicitly. The static C API stays hidden inside one libjiuwen_core.z.so; GatewayHost is the added C++ export surface. Do not load a second C API shared library.

## Configuration

```json
{"schema_version":1,"root":"/absolute/private/writable/gateway","owner":"local-owner","instance_id":"wechat-tv","session_store":"sqlite","agent":{},"model_client":{"client_provider":"OpenAI","api_key":"CONFIGURE_AT_DEPLOYMENT","api_base":"https://MODEL_HOST/v1"},"model_request":{"model_name":"MODEL_NAME","max_tokens":512},"runtime":{"max_iterations":8,"capacity":1}}
```

Host supplies paths and credentials. model_client defaults: client_id=gateway-host, api_key empty, verify_ssl=true; other connection/provider extensions follow ModelClientConfig. model_request follows ModelRequestConfig including request extensions. Construction checks provider initialization without invoking inference.

agent accepts custom_headers, prompt_template_name, prompt_template, prompt_mode, sys_operation_id, context_engine_config, context_processors, workspace. Configure model and iteration limits at the top level rather than duplicating them in agent. Unknown facade/agent/context/runtime/cron/wechat keys are rejected. enable_tiktoken_counter=true is rejected because Core does not implement that counter.

runtime uses ReactRuntimeConfig defaults: streaming=false, context_processing=true, max_iterations=30, max_model_retries=2, lease_ttl_ms=30000, context_tokens=128000, output_tokens=4096; capacity defaults to 1 (1..1024). Budget includes tool schemas; the default counter is a byte estimate. cron accepts tick_interval_ms=1000 and misfire_grace_secs=60. wechat accepts api_base and the native poll_timeout_secs/context_max_age_secs/delivery_ttl_secs/messages_per_inbound settings.

root contains gateway.json (jobs/work/deliveries), core_sessions.db (SQLite execution snapshots), and wechat/ (credentials/bindings). session_store=memory keeps Gateway records but loses Core sessions on restart. Board filesystem locks, atomic replacement, free space, permissions and power-loss recovery need device validation.

## ABI and lifetime

Serialize control calls on one Host thread. Do not reenter from callbacks or Tokio workers. Zero-initialize output/error; free them with existing owned_json_free/error_free helpers. struct_size accepts the known callback prefix with an optional future tail.

| Function | Contract |
|---|---|
| gateway_create | Construct; authorize is mandatory. userdata transfers only on success |
| gateway_command | Synchronous JSON management/query, schema below |
| gateway_start | Start paired Channel and Cron; reject duplicate start or active setup; roll back startup failure |
| gateway_shutdown | Stop ingress/triggers/claiming and drain under one deadline (0..300000 ms); run every cleanup step |
| gateway_free | Call after shutdown; abort fallback is not successful drain evidence |
| gateway_wechat_begin | {kind:login} or {kind:pair}, before start; one active operation per Gateway |
| gateway_operation_poll | Nonblocking snapshot: pending/waiting_scan/waiting_pair/completed/failed/cancelled |
| gateway_operation_cancel/free | Cancel/free without racing poll; operation retains adapter/runtime |

Additional status codes: -20 Conflict, -21 Denied, -22 Storage, -23 Service; -1 denotes invalid input. Poll success means snapshot retrieval, not operation success: inspect terminal code/error. status exposes a background service_error when available.

## Commands

| op | Fields beyond op | Result |
|---|---|---|
| job_create | spec,binding,key | Native Job, idempotent key |
| job_list | none | Jobs for configured owner |
| job_get | id | Job |
| job_update | id,expected_revision,spec | Updated Job |
| job_set_enabled | id,expected_revision,enabled | Updated Job |
| job_delete | id,expected_revision | {deleted:true} |
| send | binding,key,text | {delivery_id}; durable acceptance only |
| capabilities | none | Feature/backend/rule support and limitations |
| status | none | Service lifecycle/error, counts, WeChat account/bindings; no token |
| work_list/delivery_list | optional offset=0,limit=100 (1..1000) | {total,items}, read-only projections |

binding={owner,target:{instance_id,tenant_id,conversation_id,thread_id}} must be trusted Host input. For WeChat, account.bot_id is the tenant and bindings keys are conversations. Host authorization still checks returned records. Version one supports one owner, one WeChat instance and a shared Chat/Cron model configuration.

spec={schedule,prompt}. Native at (RFC3339 at or delay_seconds, exactly one), every (every_seconds) and cron (five/six-field expression, IANA timezone) semantics are preserved. Mutation requires expected_revision. Disabling/deleting changes future triggering and retains historical work. All six schedule_* tools are available only in Chat and remain subject to Host tool authorization.

## Callbacks and UI

Thread-safe authorize receives {action:binding,binding} or {action:tool,context,call}; 0 grants access. Return promptly. tools uses native ToolInfo (name/description/parameters).

invoke_tool runs on a blocking worker with {tool_name,context} and arguments. context includes trusted binding/run_kind/identity/workspace/allowed_tools/deadline_remaining_ms/cancelled. Strip Core's trusted _ojw_host_tool_call_id metadata before strict business argument parsing. Bound callback duration: this version has no async complete protocol or forced termination of C++ effects. Allocate results through owned_json_clone, or GatewayHost::JsonOutput when consuming the merged shim. destroy runs once after the final callback, potentially after free; keep callback code loaded until then.

C++ flow: Create → WechatBegin(login) → poll/display qr_svg → completed → WechatCancel (release operation) → WechatBegin(pair) → display pairing_code/send it in the bot private chat → completed → release operation → Start → Command → Shutdown. qr_svg is generated by the existing QR library; frontend only displays SVG. qr_content is also available. Terminal snapshots remove setup payloads and never expose bot tokens. TV must route AgentManager methods through its own IPC/UI; the existing IPC protocol is not changed.

Not exposed in v1: per-work cancel/retry/manual NeedsReview resolution, custom adapters/stores/factories, hot configuration, or multi-owner administration. Filesystem and mock protocol tests are distinct from real account/device acceptance.

Compilable interactive sample: crates/ffi/capi/examples/cpp/gateway_host.cpp. Set OPENJIUWEN_BUILD_GATEWAY_EXAMPLE=ON in CMake and provide the built C API library. login writes a temporary SVG, pair displays the one-time authorization code, start/stop control services; other lines are management JSON. The SVG is removed after login. The sample does not register business tools.
