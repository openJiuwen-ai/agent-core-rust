package com.openjiuwen.core.duplexagent.sessionloop;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertSame;

class SessionMailboxTest {
    @Test
    void preservesTheStatusFieldObservedByTheHost() throws NoSuchFieldException {
        assertSame(SessionMailbox.Status.class, SessionMailbox.class.getDeclaredField("status").getType());
        var mailbox = new SessionMailbox();
        assertEquals(SessionMailbox.Status.IDLE, mailbox.status());
        for (String next : new String[] {"RUNNING", "SCHEDULED", "RUNNING", "IDLE", "RUNNING", "CLOSED"}) {
            mailbox.transition(next);
            assertEquals(next, mailbox.status().name());
        }
    }
}
