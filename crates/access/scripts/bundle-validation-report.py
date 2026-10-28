"""Bundle only explicitly referenced, local validation evidence; never config/state backups."""
import argparse
from copy import deepcopy
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import zipfile


def bundle(manifest_path: Path, destination: Path) -> None:
    # Each export is immutable so an older review package remains reproducible.
    if destination.exists():
        raise SystemExit("Choose a new destination; existing bundles are not overwritten.")
    original = json.loads(manifest_path.read_text(encoding="utf-8-sig"))
    data = deepcopy(original)
    permitted_root = manifest_path.parent.parent.resolve()
    selected = {}
    for item in data["scenarios"] + data.get("checks", []):
        rewritten = []
        for entry in item.get("evidence", []):
            source = (manifest_path.parent / entry).resolve()
            if not source.is_relative_to(permitted_root) or not source.is_file():
                raise SystemExit("Evidence must be an existing file inside the outputs tree.")
            digest = hashlib.sha256(source.read_bytes()).hexdigest()
            name = f"{digest[:10]}-{source.name}"
            selected[name] = (source, digest)
            rewritten.append(f"evidence/{name}")
        item["evidence"] = rewritten
    destination.mkdir(parents=True)
    (destination / "evidence").mkdir()
    for name, (source, _) in selected.items():
        shutil.copy2(source, destination / "evidence" / name)
    copied_manifest = destination / "manifest.json"
    copied_manifest.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    spec = importlib.util.spec_from_file_location("validation_renderer", Path(__file__).with_name("render-validation-report.py"))
    renderer = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(renderer)
    html = destination / "Jiuwen Core 验证汇报：Channel、Cron 与故障恢复.html"
    renderer.render(copied_manifest, html)
    doc = Path(__file__).resolve().parent.parent / "VALIDATION_SCENARIOS.md"
    shutil.copy2(doc, destination / "复现步骤.md")
    (destination / "README.txt").write_text(
        "离线验证证据包\n\n解压后打开 HTML，可直接点击 evidence/ 内的证据。无需网络或前端服务。\n"
        "manifest.json 保留本次观察时点、范围、限制和 Git 提交；复现步骤.md 的命令在对应 Git 版本的仓库根目录运行。\n"
        "模型与飞书配置需要自行在仓库外填写，本包不含 config.json、用户授权、运行状态或数据库备份。\n"
        "原始日志可能包含本机源码路径；本地测试、真实模型、真实飞书出站与用户入站按 HTML 中标注分别解读。\n"
        "SHA256SUMS.json 可用于核对包内文件完整性。\n", encoding="utf-8")
    hashes = {str(p.relative_to(destination)).replace("\\", "/"): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in sorted(destination.rglob("*")) if p.is_file()}
    (destination / "SHA256SUMS.json").write_text(json.dumps(hashes, ensure_ascii=False, indent=2), encoding="utf-8")
    archive = destination.with_name(destination.name + ".zip")
    if archive.exists():
        raise SystemExit("Archive already exists; the directory was retained.")
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for path in sorted(destination.rglob("*")):
            if path.is_file():
                z.write(path, path.relative_to(destination.parent))
    print(f"Portable bundle exported: {len(selected)} evidence files.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--destination", type=Path, required=True)
    args = parser.parse_args()
    bundle(args.manifest.resolve(), args.destination.resolve())
