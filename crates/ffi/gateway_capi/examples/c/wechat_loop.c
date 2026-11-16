/* 登录 → 配对 → 异步 start → poll → complete 全链演示（方案 §7.1）。
 * 编译示例：
 *   cc examples/c/wechat_loop.c -I capi_include -L target/release \
 *      -lopenjiuwen_gateway_capi -o wechat_loop
 */
#include <openjiuwen_gateway/gateway_wechat.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>

static void print_json(const char *tag, const OJ_GW_OwnedJson *j) {
    if (j && j->data) {
        printf("%s: %.*s\n", tag, (int)j->size, (const char *)j->data);
    }
}

int main(void) {
    OJ_GW_Error err;
    memset(&err, 0, sizeof(err));
    OJ_GW_OwnedJson json = {0};

    OpenJiuwenWechatOptions opts;
    memset(&opts, 0, sizeof(opts));
    opts.struct_size = (uint32_t)sizeof(OpenJiuwenWechatOptions);
    opts.state_dir = oj_gw_str("/data/service/el1/public/jiuwen/wechat"); /* 设备私有绝对路径 */
    opts.instance_id = oj_gw_str("wechat");
    opts.store_path = oj_gw_str("/data/service/el1/public/jiuwen/wechat/gateway.json");
    /* 其余字段 0 → gateway 默认值 */

    OpenJiuwenWechat *wx = NULL;
    int32_t rc = openjiuwen_gateway_wechat_create(&opts, &wx, &err);
    if (rc != OJ_GW_STATUS_OK) {
        printf("create failed: %d\n", rc);
        return 1;
    }

    /* 1) 扫码登录（切片等待，每次 ≤3 s，不占死线程） */
    OJ_GW_OwnedJson status = {0};
    openjiuwen_gateway_wechat_status(wx, &status, &err);
    print_json("status", &status);
    oj_gw_free_json(&status);

    OpenJiuwenWechatLogin *qr = NULL;
    OJ_GW_OwnedJson info = {0};
    if (openjiuwen_gateway_wechat_login_begin(wx, &qr, &info, &err) == OJ_GW_STATUS_OK) {
        print_json("qr", &info);
        oj_gw_free_json(&info);
        OJ_GW_OwnedJson out = {0};
        while ((rc = openjiuwen_gateway_wechat_login_wait(wx, qr, 3000, &out, &err))
               == OJ_GW_STATUS_TIMEOUT) {
            printf("login pending...\n");
        }
        print_json("login", &out);
        oj_gw_free_json(&out);
    }
    openjiuwen_gateway_wechat_login_free(qr);

    /* 2) 私聊配对（未 start 状态下进行） */
    if (openjiuwen_gateway_wechat_bindings(wx, &json, &err) == OJ_GW_STATUS_OK) {
        int empty = (json.size <= 2);
        oj_gw_free_json(&json);
        if (empty) {
            OpenJiuwenWechatPairing *pair = NULL;
            if (openjiuwen_gateway_wechat_pair_begin(wx, oj_gw_str("local"), &pair, &info, &err)
                == OJ_GW_STATUS_OK) {
                print_json("pair code", &info);
                oj_gw_free_json(&info);
                OJ_GW_OwnedJson out = {0};
                while ((rc = openjiuwen_gateway_wechat_pair_wait(wx, pair, 5000, &out, &err))
                       == OJ_GW_STATUS_TIMEOUT) {
                    printf("pairing pending... (在微信私聊发送配对码)\n");
                }
                print_json("pair", &out);
                oj_gw_free_json(&out);
            }
            openjiuwen_gateway_wechat_pair_free(pair);
        }
    }

    /* 3) 异步 start：timeout_ms=0 立即返回，就绪靠 status 轮询 */
    rc = openjiuwen_gateway_wechat_start(wx, 0, &err);
    printf("async start rc=%d\n", rc);
    do {
        sleep(1);
        oj_gw_free_json(&status);
        openjiuwen_gateway_wechat_status(wx, &status, &err);
    } while (status.size > 0 && !memmem(status.data, status.size, "\"running\":true", 14) &&
             !memmem(status.data, status.size, "login_required", 14));
    print_json("status", &status);
    oj_gw_free_json(&status);

    /* 4) 常态轮询（真实 SA 在 worker 线程做；这里演示一次取一条） */
    if (openjiuwen_gateway_wechat_poll_inbound(wx, 1, &json, &err) == OJ_GW_STATUS_OK) {
        print_json("inbound", &json);
        oj_gw_free_json(&json);
        /* 演示：直接回执失败（真实链路由 HAP 清洗后 replyInbound）。 */
        /* openjiuwen_gateway_wechat_complete_inbound(wx, oj_gw_str(workId), oj_gw_str(reply), &err); */
    }

    /* 5) 收尾 */
    openjiuwen_gateway_wechat_stop(wx, 3000, &err);
    openjiuwen_gateway_wechat_destroy(wx);
    oj_gw_free_error(&err);
    return 0;
}
