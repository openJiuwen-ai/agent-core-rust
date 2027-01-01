import com.openjiuwen.core.duplexagent.sessionadapter.RpcTransport;

/** 只装入隔离的媒体金标包。沿用原执行器的轮询屏障，不接管协议或修改回执。 */
public final class CatalogPollObserver implements RpcTransport.Observer {
    @Override public void beforeExchange(String sessionId, String tool, String method) {
        if (Boolean.getBoolean("openjiuwen.catalog.poll") && catalog.Probe.pollEnabled(tool, method)) {
            catalog.Probe.poll(sessionId);
        }
    }
}
