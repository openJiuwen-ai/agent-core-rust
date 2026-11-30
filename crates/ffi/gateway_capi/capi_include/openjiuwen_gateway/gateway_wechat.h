/*
 * openjiuwen_gateway - WeChat channel C ABI.
 *
 * ⚠️ 本头文件与 crates/ffi/gateway_capi（Rust）一一对应；abi 结构体与
 * openjiuwen-capi 的 abi.rs 保持字节一致，可与 libopenjiuwen_capi 同链接。
 *
 * 入口覆盖「微信输入命令操控 Agent」链路（cron / feishu / TaskService 均不封），
 * 另有 logout 供「断开连接、换绑新用户」使用。关键约束（违者会导致会话堵死或
 * 线程占死）：
 *
 *  1. 登录 / 配对 / 入站三者互斥（内部 receive_guard）。Running 状态下调
 *     login_wait / pair_wait / logout 返回 STATUS_CONFLICT(-7)。登录失效与
 *     登出流程必须 stop → login_begin/wait 或 logout → start。
 *  2. start 最长阻塞 poll_timeout+10 s（ready 在首次长轮询成功后才发信号）。
 *     必须 timeout_ms = 0 异步启动，然后轮询 status；异步失败原因在
 *     status.lastError。
 *  3. start 前置条件：已登录（status.account != null）且 bindings 非空，
 *     否则 run() 直接 Denied，start 只报笼统错误。
 *  4. 配对期间正常入站消息会被丢弃并标记 seen——不能在 Running 状态下配对。
 *  5. messages_per_inbound 上限 10（gateway 硬校验，0 表示默认 10）。
 *  6. 主动推送受微信 context_token 约束：无用户近期消息时 Deferred 30 s
 *     重试，消息排队而非失败——send_text 语义是「排队」不是「发送成功」。
 *  7. 同会话串行：有 Running / NeedsReview 工作时 poll_inbound 跳过该会话。
 *     fail_inbound 的 needs_review 必须恒传 0，否则该会话永久堵死。
 *  8. fail_inbound 不产生任何回复，属预期行为；不要改用 send_text 补话术
 *     （WorkItem 停在 Running，会话永久堵死）。
 *  9. state_dir 必须绝对路径；store_path 独占锁（.json.lock），重复 create
 *     第二个实例会失败。
 * 10. poll_inbound 不 start 也能调（返回 []）；判「是否运行」只看
 *     status.running。
 * 11. complete_inbound 的文本必须是清洗后的人话，不能传 Agent 原始 output。
 * 12. 每条 poll_inbound 出来的工作必须最终落到 complete_inbound 或
 *     fail_inbound 之一，漏一条永久堵死该会话及其后续消息。
 */
#ifndef OPENJIUWEN_GATEWAY_WECHAT_H
#define OPENJIUWEN_GATEWAY_WECHAT_H

#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ── 错误码（与 openjiuwen-capi 对齐，新增 3 个） ─────────────────── */
#define OJ_GW_STATUS_OK               0
#define OJ_GW_STATUS_TIMEOUT          1   /* 切片超时（pending，可重入） */
#define OJ_GW_STATUS_CLOSED           2
#define OJ_GW_STATUS_INVALID_ARGUMENT (-1)
#define OJ_GW_STATUS_INVALID_JSON     (-2)
#define OJ_GW_STATUS_NOT_FOUND        (-3)
#define OJ_GW_STATUS_INTERNAL_ERROR   (-4)
#define OJ_GW_STATUS_CALLBACK_ERROR   (-5)
#define OJ_GW_STATUS_CANCELLED        (-6)
#define OJ_GW_STATUS_CONFLICT         (-7) /* 已 start 又 login、重复领取等 */
#define OJ_GW_STATUS_DENIED           (-8) /* 未授权目标、策略拒绝 */
#define OJ_GW_STATUS_LOGIN_REQUIRED   (-9) /* 需重新扫码（含二维码/配对码过期） */

/* ── ABI 结构（与 openjiuwen-capi abi.rs 字节一致） ───────────────── */
typedef struct OJ_GW_StringView {
    const uint8_t *data;
    size_t size;
} OJ_GW_StringView;

typedef struct OJ_GW_OwnedString {
    uint8_t *data;
    size_t size;
    size_t capacity;
} OJ_GW_OwnedString;

typedef struct OJ_GW_OwnedJson {
    uint8_t *data;
    size_t size;
    size_t capacity;
} OJ_GW_OwnedJson;

typedef struct OJ_GW_Error {
    int32_t code;
    OJ_GW_OwnedString message;
    OJ_GW_OwnedJson details;
} OJ_GW_Error;

/* ── 不透明句柄 ──────────────────────────────────────────────────── */
typedef struct OpenJiuwenWechat OpenJiuwenWechat;          /* 实例：adapter + store + service */
typedef struct OpenJiuwenWechatLogin OpenJiuwenWechatLogin;   /* = Box<WechatLoginQr> */
typedef struct OpenJiuwenWechatPairing OpenJiuwenWechatPairing; /* = Box<WechatPairing> */

typedef struct OpenJiuwenWechatOptions {
    uint32_t struct_size;              /* 必须 = sizeof(OpenJiuwenWechatOptions) */
    OJ_GW_StringView state_dir;        /* 必填，绝对路径，设备私有目录 */
    OJ_GW_StringView instance_id;      /* 可空 → "wechat" */
    OJ_GW_StringView store_path;       /* 必填，gateway 状态 JSON 路径 */
    OJ_GW_StringView api_base;         /* 可空 → https://ilinkai.weixin.qq.com */
    uint32_t poll_timeout_secs;        /* 0 → 45；合法 1..=120 */
    uint32_t context_max_age_secs;     /* 0 → 86400；合法 1..=604800 */
    uint32_t delivery_ttl_secs;        /* 0 → 86400；合法 1..=604800 */
    uint32_t messages_per_inbound;     /* 0 → 10；合法 1..=10（上限不可调大） */
} OpenJiuwenWechatOptions;

/* ── 内存释放（分配器是 Rust 的 Vec，C 侧不得直接 free()） ───────── */
/* 释放 out 参数返回的 OwnedJson；置零，空指针安全，不得重复释放。 */
void openjiuwen_gateway_wechat_free_json(OJ_GW_OwnedJson *json);
/* 释放 OJ_GW_Error.message；置零，空指针安全。整包 error 用完后调用。 */
void openjiuwen_gateway_wechat_free_string(OJ_GW_OwnedString *string);

/* ── 装配 / 销毁 ─────────────────────────────────────────────────── */
int32_t openjiuwen_gateway_wechat_create(const OpenJiuwenWechatOptions *options,
                                         OpenJiuwenWechat **out, OJ_GW_Error *error);
void openjiuwen_gateway_wechat_destroy(OpenJiuwenWechat *handle);

/* ── 生命周期。timeout_ms==0 → 异步（立即返回，轮询 status）；>0 → 阻塞等待 ── */
int32_t openjiuwen_gateway_wechat_start(OpenJiuwenWechat *handle, uint32_t timeout_ms,
                                        OJ_GW_Error *error);
int32_t openjiuwen_gateway_wechat_stop(OpenJiuwenWechat *handle, uint32_t grace_ms,
                                       OJ_GW_Error *error);

/* ── 状态（合并 subscribe_status + account_info） ────────────────── */
/* out: {"status":"ready","running":true,"lastError":null,
 *       "account":{"botId":"...","needsLogin":false}}
 * status 取值：logged_out | awaiting_authorization | connecting | ready
 *              | reconnecting | login_required | stopped */
int32_t openjiuwen_gateway_wechat_status(OpenJiuwenWechat *handle,
                                         OJ_GW_OwnedJson *out, OJ_GW_Error *error);

/* ── 扫码登录 ────────────────────────────────────────────────────── */
/* info: {"display":"https://...","expiresInSecs":300}
 * display 建议用系统 QRCode 组件从该字符串重新生成，不要跨端传 SVG。 */
int32_t openjiuwen_gateway_wechat_login_begin(OpenJiuwenWechat *handle,
                                              OpenJiuwenWechatLogin **out,
                                              OJ_GW_OwnedJson *info, OJ_GW_Error *error);
/* out: {"state":"confirmed","botId":"..."} | {"state":"pending"}
 *      | {"state":"expired"}（配 STATUS_LOGIN_REQUIRED） */
int32_t openjiuwen_gateway_wechat_login_wait(OpenJiuwenWechat *handle,
                                             const OpenJiuwenWechatLogin *qr,
                                             uint32_t timeout_ms,
                                             OJ_GW_OwnedJson *out, OJ_GW_Error *error);
/* 空指针安全，可重复调用。 */
void openjiuwen_gateway_wechat_login_free(OpenJiuwenWechatLogin *qr);

/* ── 私聊授权（配对窗口内正常消息被丢弃，只能在未 start 状态下进行） ── */
/* info: {"code":"JIUWEN-...","expiresInSecs":300} */
int32_t openjiuwen_gateway_wechat_pair_begin(OpenJiuwenWechat *handle,
                                             OJ_GW_StringView owner,
                                             OpenJiuwenWechatPairing **out,
                                             OJ_GW_OwnedJson *info, OJ_GW_Error *error);
/* out: {"state":"paired","bindings":{"wxid":"owner"}} | {"state":"pending"}
 *      | {"state":"expired"}（配 STATUS_LOGIN_REQUIRED） */
int32_t openjiuwen_gateway_wechat_pair_wait(OpenJiuwenWechat *handle,
                                            const OpenJiuwenWechatPairing *pairing,
                                            uint32_t timeout_ms,
                                            OJ_GW_OwnedJson *out, OJ_GW_Error *error);
/* 空指针安全，可重复调用。 */
void openjiuwen_gateway_wechat_pair_free(OpenJiuwenWechatPairing *pairing);

/* ── 已授权用户：out = {"wxid":"owner", ...} ─────────────────────── */
int32_t openjiuwen_gateway_wechat_bindings(OpenJiuwenWechat *handle,
                                           OJ_GW_OwnedJson *out, OJ_GW_Error *error);

/* ── 登出 / 解除授权 ────────────────────────────────────────────── */
/* 清除本地保存的账号（token / bot_id / base_url）与全部授权绑定，
 * 回到首次接入流程（login_begin → pair_begin）。成功后：
 *   - status 变为 "logged_out"，bindings 变为空；
 *   - 游标 / context 凭据 / 去重历史 / 投递进度一并清空，
 *     避免新绑定的账号继承上一账号的偏移量与配额。
 * 只改本地状态文件，不通知微信服务端（旧 token 由服务端自然过期）。
 * 与登录 / 配对 / 入站互斥：Running 状态下返回 STATUS_CONFLICT(-7)，
 * 必须先 stop。未登录时调用是幂等的（仍返回 STATUS_OK）。 */
int32_t openjiuwen_gateway_wechat_logout(OpenJiuwenWechat *handle,
                                         OJ_GW_Error *error);

/* ── 入站工作 ────────────────────────────────────────────────────── */
/* out: [{"workId":"...","conversationId":"wxid","owner":"...","prompt":"...",
 *        "createdAt":1763000000}] */
int32_t openjiuwen_gateway_wechat_poll_inbound(OpenJiuwenWechat *handle, uint32_t limit,
                                               OJ_GW_OwnedJson *out, OJ_GW_Error *error);
/* reply 必须是清洗后的人话。WorkItem → Completed → outbox 入队投递。 */
int32_t openjiuwen_gateway_wechat_complete_inbound(OpenJiuwenWechat *handle,
                                                   OJ_GW_StringView work_id,
                                                   OJ_GW_StringView reply,
                                                   OJ_GW_Error *error);
/* needs_review 恒传 0（传 1 会永久堵死该会话）。 */
int32_t openjiuwen_gateway_wechat_fail_inbound(OpenJiuwenWechat *handle,
                                               OJ_GW_StringView work_id,
                                               OJ_GW_StringView error_text,
                                               int32_t needs_review,
                                               OJ_GW_Error *error);

/* ── 主动排队一条文本（本期微信链路无调用点） ────────────────────── */
/* key 是调用方生成的幂等键，同 key 不同内容返回 STATUS_CONFLICT。 */
int32_t openjiuwen_gateway_wechat_send_text(OpenJiuwenWechat *handle,
                                            OJ_GW_StringView conversation_id,
                                            OJ_GW_StringView key,
                                            OJ_GW_StringView text,
                                            OJ_GW_Error *error);

/* ── 便捷 inline：字符串视图构造与 error 整包释放 ────────────────── */
static inline OJ_GW_StringView oj_gw_str(const char *s) {
    OJ_GW_StringView v;
    v.data = (const uint8_t *)(s ? s : "");
    v.size = s ? strlen(s) : 0;
    return v;
}
static inline void oj_gw_free_error(OJ_GW_Error *e) {
    if (e) { openjiuwen_gateway_wechat_free_string(&e->message); openjiuwen_gateway_wechat_free_json(&e->details); e->code = 0; }
}

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* OPENJIUWEN_GATEWAY_WECHAT_H */
