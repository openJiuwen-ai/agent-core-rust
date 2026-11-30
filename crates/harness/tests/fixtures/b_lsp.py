"""Deterministic protocol fixture, not a substitute for a language server."""
import json, sys, time, os

def send(value):
    data = json.dumps(dict(jsonrpc="2.0", **value)).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    sys.stdout.buffer.flush()

while True:
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line: sys.exit(0)
        if line == b"\r\n": break
        k, v = line.decode().split(":", 1)
        headers[k.lower()] = v.strip()
    msg = json.loads(sys.stdin.buffer.read(int(headers["content-length"])))
    method = msg.get("method", "")
    p = msg.get("params", {})
    if method == "initialize":
        send({"id": msg["id"], "result": {"capabilities": {"positionEncoding": "utf-16", "textDocumentSync": 1, "hoverProvider": True, "definitionProvider": True, "referencesProvider": True, "documentSymbolProvider": True}}})
    elif method == "initialized":
        send({"id": "configuration", "method": "workspace/configuration", "params": {"items": [{}]}})
    elif method in ["textDocument/didOpen", "textDocument/didChange"]:
        d = p["textDocument"]
        for version in [d["version"] - 1, d["version"]]:
            send({"method": "textDocument/publishDiagnostics", "params": {"uri": d["uri"], "version": version, "diagnostics": [{"message": f"version {version}", "range": {"start": {"line": 0,"character":0}, "end":{"line":0,"character":1}}, "severity": 1}]}})
    elif method == "fixture/crash":
        os._exit(3)
    elif method == "fixture/slow":
        time.sleep(60)
    elif method == "textDocument/hover":
        send({"id": msg["id"], "result": {"contents": "fixture hover"}})
    elif method == "textDocument/definition":
        send({"id": msg["id"], "result": {"uri": p["textDocument"]["uri"], "range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}}}})
    elif method == "shutdown":
        send({"id": msg["id"], "result": None})
    elif method == "exit":
        sys.exit(0)
    elif "id" in msg and method:
        send({"id": msg["id"], "result": []})
