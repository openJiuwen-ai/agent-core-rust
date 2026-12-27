package com.openjiuwen.core.duplexagent.sessionloop;

/** 只观察同一代际的邮箱调度状态。所有调度决策由 Rust 的邮箱作出。 */
final class SessionMailbox {
    enum Status { RUNNING, SCHEDULED, IDLE, CLOSED }

    // 宿主探针按字段名监听每次状态写入，以区分等待 I/O 和本轮已静默。
    private Status status = Status.IDLE;

    void transition(String next) {
        status = Status.valueOf(next);
    }

    Status status() {
        return status;
    }
}
