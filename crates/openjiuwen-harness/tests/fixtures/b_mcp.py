"""No account/network MCP stdio fixture."""
import json, sys, time, os
for line in sys.stdin:
    m = json.loads(line)
    method = m.get("method")
    if "id" not in m: continue
    if method == "initialize":
        result = {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "b-fixture", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "echo", "description": "echo or delay", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}]}
    elif method == "tools/call":
        text = m["params"].get("arguments", {}).get("text", "")
        if text == "slow": time.sleep(60)
        result = {"content": [{"type": "text", "text": os.getcwd() + ":" + text}], "isError": text == "error"}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": result}), flush=True)
