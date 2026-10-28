"""Render a standalone, offline Chinese report from explicit validation evidence."""
import argparse
from collections import Counter
from datetime import datetime
from html import escape
import json
from os.path import relpath
from pathlib import Path
from urllib.parse import quote


def render(manifest_path: Path, output: Path) -> None:
    data = json.loads(manifest_path.read_text(encoding="utf-8-sig"))
    cases = data["scenarios"]
    labels = {"passed": "通过", "partial": "部分通过", "pending": "待验证", "blocked": "条件不足", "failed": "失败"}
    counts = Counter(case["status"] for case in cases)
    esc = lambda value: escape(str(value))

    def badge(status):
        return f'<span class="badge {esc(status)}">{esc(labels.get(status, status))}</span>'

    def links(paths):
        result = []
        for name in paths:
            path = Path(name)
            if not path.is_absolute():
                path = manifest_path.parent / path
            try:
                href = quote(Path(relpath(path.resolve(), output.parent.resolve())).as_posix(), safe="/")
            except ValueError:  # Windows paths on different drives cannot be relative.
                href = path.resolve().as_uri()
            result.append(f'<a href="{escape(href, quote=True)}">{esc(path.name)}</a>')
            if path.suffix.lower() == ".png":
                result[-1] += f'<br><img src="{escape(href, quote=True)}" alt="{esc(path.stem)}" loading="lazy" style="display:block;max-width:760px;width:100%;height:auto;margin:16px 0;border:1px solid #dbe6e8;border-radius:10px">'
        return " · ".join(result)

    rows, details = [], []
    for case in cases:
        rows.append(f'<tr data-status="{esc(case["status"])}"><td><a href="#{esc(case["id"])}">{esc(case["id"])}</a></td>'
                    f'<td>{esc(case["name"])}</td><td>{badge(case["status"])}</td>'
                    f'<td>{esc(case.get("local", "待验证"))}</td><td>{esc(case.get("real", "待验证"))}</td>'
                    f'<td>{esc(case.get("process", "—"))}</td></tr>')
        steps = "".join(f"<li>{esc(step)}</li>" for step in case.get("steps", []))
        details.append(f'<article id="{esc(case["id"])}"><div class="articlehead"><h3>{esc(case["id"])} · {esc(case["name"])}</h3>{badge(case["status"])}</div>'
                       f'<p><b>通过标准：</b>{esc(case["expected"])}</p><ol>{steps}</ol>'
                       f'<div class="observed"><b>观察结果</b><p>{esc(case.get("observed", "执行中，尚未形成结论。"))}</p></div>'
                       f'<p class="evidence">证据：{links(case.get("evidence", [])) or "尚未记录"}</p></article>')
    findings = "".join(f"<li>{esc(item)}</li>" for item in data.get("findings", []))
    limits = "".join(f"<li>{esc(item)}</li>" for item in data.get("limitations", []))
    changes = "".join(f'<tr><td><code>{esc(item["commit"])}</code></td><td>{esc(item["description"])}</td></tr>' for item in data.get("commits", []))
    checks = "".join(f'<tr><td>{esc(item["name"])}</td><td>{esc(item["result"])}</td><td>{links(item.get("evidence", []))}</td></tr>' for item in data.get("checks", []))
    resource_rows = "".join(f'<tr><td>{esc(item["name"])}</td><td>{esc(item["value"])}</td><td>{esc(item.get("note", ""))}</td></tr>' for item in data.get("resources", []))
    resources = (f'<section><h2>真实 Host 资源观察</h2><p>以下为当前采样窗口，包含空闲和实际操作时段；短时稳定不代表长期或设备验收。</p><div class="wrap"><table><thead><tr><th>指标</th><th>观测值</th><th>含义 / 限制</th></tr></thead><tbody>{resource_rows}</tbody></table></div></section>' if resource_rows else "")
    milestones = "".join(f'<tr><td>{esc(item["time"])}</td><td>{esc(item["action"])}</td><td>{esc(item["proof"])}</td></tr>' for item in data.get("milestones", []))
    timeline = (f'<section><h2>真实联网链路：本次实际发生了什么</h2><p>消息由已授权的当前账号在飞书桌面发送。表中结论核对持久化工作、Core 工具记录与投递回执；示例日报未连接生产业务。</p><div class="wrap"><table><thead><tr><th>本地时间</th><th>操作 / 触发</th><th>证据结论</th></tr></thead><tbody>{milestones}</tbody></table></div></section>' if milestones else "")
    css = """
    :root{--ink:#18383f;--muted:#61747a;--line:#dbe6e8;--teal:#11787b}*{box-sizing:border-box}
    body{margin:0;background:#f3f6f7;color:var(--ink);font:15px/1.8 'Segoe UI','Microsoft YaHei',sans-serif}
    header,main{max-width:1260px;margin:auto;padding:35px}header{padding-bottom:15px}h1{font-size:36px;line-height:1.4;margin:12px 0}
    h2{font-size:24px;margin:0 0 18px}h3{font-size:19px;margin:0}.eyebrow{letter-spacing:2px;color:var(--teal);font-size:12px;font-weight:bold}
    p{margin:10px 0 16px}.muted,.evidence{color:var(--muted)}.meta{display:flex;gap:12px;flex-wrap:wrap;font-size:13px}
    .meta span{padding:4px 12px;background:#e4eeef;border-radius:20px}.cards{display:grid;grid-template-columns:repeat(4,1fr);gap:16px;margin-bottom:25px}
    .card{background:white;border:1px solid var(--line);padding:20px;border-radius:15px}.number{font-size:34px;line-height:1.3;display:block;color:var(--teal)}
    section,article{background:white;border:1px solid var(--line);border-radius:16px;padding:26px;margin-bottom:22px;scroll-margin-top:20px}
    table{border-collapse:collapse;width:100%;font-size:14px}th,td{text-align:left;padding:12px;border-bottom:1px solid var(--line);vertical-align:top}th{background:#eef4f4}
    a{color:#0c737b;text-underline-offset:3px}code{font-family:Consolas,monospace;word-break:break-word}.badge{display:inline-block;padding:3px 10px;border-radius:15px;font-size:12px;white-space:nowrap}
    .passed{background:#def3e7;color:#17663b}.pending{background:#eaf0f4;color:#4c6577}.partial{background:#fff0cf;color:#8a5b03}.blocked{background:#f1e9fa;color:#6c438c}.failed{background:#ffe2df;color:#9b3028}
    .articlehead{display:flex;justify-content:space-between;gap:15px}.observed{background:#f2f7f7;border-left:3px solid #64a7a9;padding:14px 18px}.observed p{margin:5px 0;white-space:pre-line}
    .legend{display:grid;grid-template-columns:repeat(3,1fr);gap:20px}.legend b{display:block}button{border:1px solid #afc8cc;border-radius:8px;background:#fff;padding:8px 13px;cursor:pointer;color:var(--ink);margin:0 8px 15px 0}
    button[aria-pressed=true]{background:var(--teal);color:white}.wrap{overflow:auto}li{margin:8px 0}.flow{display:flex;gap:12px;flex-wrap:wrap;align-items:center}.flow b{background:#e9f4f1;border-radius:10px;padding:12px}
    footer{color:var(--muted);font-size:12px;padding:0 35px 35px;max-width:1260px;margin:auto}@media(max-width:760px){header,main{padding:20px}.cards{grid-template-columns:repeat(2,1fr)}.legend{grid-template-columns:1fr}h1{font-size:27px}}
    @media print{body{background:white}button{display:none}header,main{padding:15px}section,article{break-inside:avoid}a{color:inherit}}
    """
    updated = data.get("updated_at", datetime.now().astimezone().isoformat(timespec="seconds"))
    html = f"""<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
    <title>Jiuwen Core 验证汇报：Channel、Cron 与故障恢复</title><style>{css}</style></head><body>
    <header><div class="eyebrow">JIUWEN CORE / VALIDATION REPORT</div><h1>Channel、Cron 与故障恢复<br>从功能跑通到场景验收</h1>
    <p>{esc(data["summary"])}</p><div class="meta"><span>{esc(data["phase"])}</span><span>预算 4 小时 · 18:03—22:03</span><span>分支 feat/channel-cron</span><span>更新 {esc(updated)}</span></div></header>
    <main><div class="cards"><div class="card"><span class="number">{len(cases)}</span>验收场景</div><div class="card"><span class="number">{counts['passed']}</span>达到本轮验收目标</div><div class="card"><span class="number">{counts['partial']}</span>仍有范围缺口</div><div class="card"><span class="number">{counts['pending']+counts['blocked']+counts['failed']}</span>待验证 / 条件不足 / 失败</div></div>
    <section><h2>证据分层与架构边界</h2><div class="legend"><div><b>本地集成</b>可控协议 / 模型，运行真实 Channel、Cron、Core 与磁盘 Store。</div><div><b>真实平台</b>真实飞书事件 / API 与真实模型；Host 注入输入另行标明。</div><div><b>独立进程</b>实际终止、重启 OS 进程；不以编辑状态文件替代崩溃。</div></div>
    <div class="flow"><b>Feishu WS / Webhook</b> → <b>Channel 入站 / Core</b> → <b>Outbox / Feishu API</b><br><b>Cron scheduler</b> → <b>独立 Core Run</b> → <b>同一 Outbox</b></div>
    <p class="muted">Host 决定生命周期。计划创建、业务执行与结果投递分别记账；发送重试不重跑业务；不确定副作用保留待核查。</p></section>
    {timeline}<section><h2>场景矩阵</h2><div><button data-filter="all" aria-pressed="true">全部</button><button data-filter="passed" aria-pressed="false">通过</button><button data-filter="open" aria-pressed="false">查看缺口</button></div>
    <div class="wrap"><table><thead><tr><th>ID</th><th>场景</th><th>结论</th><th>本地集成</th><th>真实平台</th><th>独立进程</th></tr></thead><tbody>{''.join(rows)}</tbody></table></div></section>
    <section><h2>本轮发现与修改</h2><ul>{findings}</ul><table><thead><tr><th>Git 提交</th><th>内容</th></tr></thead><tbody>{changes}</tbody></table></section>
    <section><h2>构建与回归</h2><div class="wrap"><table><thead><tr><th>检查</th><th>结果</th><th>证据</th></tr></thead><tbody>{checks}</tbody></table></div></section>
    {resources}{''.join(details)}<section><h2>限制与后续</h2><ul>{limits}</ul></section></main>
    <footer>凭据与用户身份保存在仓库外；本页不包含密钥。证据链接指向本机文件。失败和待验证项不计入通过。</footer>
    <script>document.querySelectorAll('[data-filter]').forEach(b=>b.addEventListener('click',()=>{{document.querySelectorAll('[data-filter]').forEach(x=>x.setAttribute('aria-pressed',String(x===b)));document.querySelectorAll('tr[data-status]').forEach(r=>{{r.hidden=b.dataset.filter==='open'?r.dataset.status==='passed':b.dataset.filter!=='all'&&r.dataset.status!==b.dataset.filter}})}}));</script></body></html>"""
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(html, encoding="utf-8")
    print("Validation HTML generated.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    render(args.manifest.resolve(), args.output.resolve())
