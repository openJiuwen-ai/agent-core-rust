/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.jni;

/**
 * JNI bridge for gated-tool barge-cancel. All behaviour lives in the Rust core
 * (`GatedToolCallRegistry` + `ua_commit_helper`); this class only carries data
 * across the boundary.
 */
public final class JniGatedBargeCancel {

    private JniGatedBargeCancel() {
    }

    // ---- GatedToolCallRegistry ----
    public static native void nativeGatedPark(String sessionId, String callJson);
    public static native void nativeGatedApprove(String sessionId, String callId);
    public static native void nativeGatedMarkBackground(String sessionId, String callId);
    public static native void nativeGatedComplete(String sessionId, String callId);
    public static native String nativeGatedGet(String sessionId, String callId);
    public static native String nativeGatedListResumable(String sessionId);
    public static native boolean nativeGatedIsGated(String sessionId, String callId);
    public static native boolean nativeGatedIsWaiting(String sessionId, String callId);
    public static native boolean nativeGatedIsApproved(String sessionId, String callId);
    public static native boolean nativeGatedMayExecute(String sessionId, String callId);
    public static native boolean nativeGatedHasWaitingForHost(String sessionId, String hostTaskId);
    public static native String nativeGatedListWaitingForHost(String sessionId, String hostTaskId);
    public static native String nativeGatedListApprovedForHost(String sessionId, String hostTaskId);
    public static native void nativeGatedClearSession(String sessionId);

    // ---- Barge-cancel orchestration ----
    public static native boolean nativeGatedHasToolResponse(String contextHandle, String callId);
    public static native String nativeGatedDefaultCancelText(
            String toolName, String parkedUserQuery, boolean delegate);
    public static native String nativeRemoteDelegationProgressQuery(
            String toolName, String message, String stage, String mcpTaskId);
    public static native String nativeMcpAsyncTaskProgressQuery(
            String message, String stage, String mcpTaskId);
    public static native boolean nativeGatedCloseCallWithCancelMock(
            String contextHandle,
            String sessionId,
            String callId,
            String toolName,
            String hostTaskId,
            String parkedUserQuery,
            boolean delegate,
            String toolContent,
            String assistantContent);
}
