package com.openjiuwen.core.duplexagent.sessionloop;

/** 只观察同一代际的邮箱调度状态。所有调度决策由 Rust 的邮箱作出。 */
final class SessionMailbox {
    private enum Status { RUNNING, SCHEDULED, IDLE, CLOSED }
    private Status status;

    boolean transition(String next) {
        status = Status.valueOf(next);
        return status == Status.CLOSED;
    }
}
