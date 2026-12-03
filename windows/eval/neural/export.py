"""Merge verified Qwen3-8B PEFT adapter on CPU RAM and export Q4_K_M to Ollama (or llama.cpp GGUF)."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.request

from bench import HERE, write
from train import sha


def query_ollama_base_modelfile(base_model="qwen3:8b"):
    req = urllib.request.Request(
        "http://127.0.0.1:11434/api/show",
        data=json.dumps({"model": base_model}).encode(),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=10) as resp:
        data = json.load(resp)
    return data.get("template", ""), data.get("parameters", "")


def build_modelfile(merged_dir, template, parameters):
    lines = [f"FROM {merged_dir.resolve()}"]
    if template:
        lines.append(f'TEMPLATE """{template}"""')
    for line in (parameters or "").splitlines():
        clean = line.strip()
        if not clean:
            continue
        parts = clean.split(None, 1)
        if len(parts) == 2:
            lines.append(f"PARAMETER {parts[0]} {parts[1]}")
    return "\n".join(lines) + "\n"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--run", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--backend", choices=["ollama", "llama-cpp"], default="ollama")
    p.add_argument("--model-name", default="coucou-qwen3-8b-agent-v1")
    p.add_argument("--quantize", default="q4_K_M")
    p.add_argument("--llama-cpp", type=Path)
    p.add_argument("--cleanup-merged", action="store_true")
    a = p.parse_args()

    audit = json.loads((HERE / "results" / "hardware.json").read_text(encoding="utf-8-sig"))
    run = json.loads((a.run / "run.json").read_text(encoding="utf-8"))
    proof = json.loads((a.run / "optimization.json").read_text(encoding="utf-8"))
    adapter = a.run / "adapter"

    if run["revision"] != audit["trainingRevision"] or proof["optimizerSteps"] < 1 or proof["changedTensors"] < 1:
        raise ValueError("missing optimization evidence for the approved base")
    if sha(adapter / "adapter_model.safetensors") != proof["adapterSha256"]:
        raise ValueError("adapter checksum differs from training output")
    for shard in audit["shards"]:
        if sha(a.base / shard["file"]) != shard["sha256"]:
            raise ValueError(f"training base checksum mismatch: {shard['file']}")

    min_free = int(2.5 * audit["trainingWeightBytes"])
    if a.out.exists() or shutil.disk_usage(a.out.resolve().parent).free < min_free:
        raise ValueError("choose a fresh export directory with sufficient space for merge and quantization")

    import psutil
    commit_avail = psutil.virtual_memory().available + psutil.swap_memory().free
    if commit_avail < audit["trainingWeightBytes"] * 1.1:
        raise ValueError("insufficient available RAM + pagefile for CPU BF16 merge")

    import torch
    from peft import PeftModel
    from transformers import AutoModelForCausalLM, AutoTokenizer

    a.out.mkdir(parents=True)
    merged = a.out / "merged"
    model = AutoModelForCausalLM.from_pretrained(
        a.base, local_files_only=True, dtype=torch.bfloat16, low_cpu_mem_usage=True, device_map={"": "cpu"}
    )
    model = PeftModel.from_pretrained(model, adapter, local_files_only=True).merge_and_unload(safe_merge=True)
    model.save_pretrained(merged, safe_serialization=True, max_shard_size="4GB")
    AutoTokenizer.from_pretrained(adapter, local_files_only=True).save_pretrained(merged)
    del model

    template, params = query_ollama_base_modelfile("qwen3:8b")
    modelfile_path = a.out / "Modelfile"
    write(modelfile_path, build_modelfile(merged, template, params))

    export_meta = dict(
        edition="Qwen3-8B Coucou Edition",
        modelName=a.model_name,
        baseModel="qwen3:8b",
        baseRevision=run["revision"],
        adapterSha256=proof["adapterSha256"],
        optimizerSteps=proof["optimizerSteps"],
        changedTensors=proof["changedTensors"],
        quantization=a.quantize.upper(),
        dataset=run["dataset"],
        backend=a.backend,
        rollbackNote="Original qwen3:8b preserved untouched; switch back anytime in Coucou Settings -> OK Coucou -> Selected model.",
    )

    if a.backend == "ollama":
        subprocess.run(
            ["ollama", "create", a.model_name, "--quantize", a.quantize, "-f", str(modelfile_path)],
            check=True,
        )
        req = urllib.request.Request(
            "http://127.0.0.1:11434/api/show",
            data=json.dumps({"model": a.model_name}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=10) as resp:
            shown = json.load(resp)
        export_meta["ollamaCapabilities"] = shown.get("capabilities", [])
        export_meta["ollamaDetails"] = shown.get("details", {})
        if a.cleanup_merged and merged.exists():
            shutil.rmtree(merged)
        export_meta["status"] = "deployed_to_ollama_awaiting_verification"
    else:
        if not a.llama_cpp:
            raise ValueError("--llama-cpp required for llama-cpp backend")
        full = a.out / "merged-bf16.gguf"
        final = a.out / f"{a.model_name}.Q4_K_M.gguf"
        subprocess.run(
            [sys.executable, str(a.llama_cpp / "convert_hf_to_gguf.py"), str(merged), "--outtype", "bf16", "--outfile", str(full)],
            check=True,
        )
        subprocess.run(["llama-quantize", str(full), str(final), "Q4_K_M"], check=True)
        export_meta["ggufSha256"] = sha(final)
        export_meta["status"] = "gguf_ready_awaiting_import"

    write(a.out / "export.json", json.dumps(export_meta, indent=2) + "\n")
    write(a.out / "model_metadata.json", json.dumps(export_meta, indent=2) + "\n")
    print(json.dumps(export_meta, indent=2))


if __name__ == "__main__":
    main()
