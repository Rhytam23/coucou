# Qwen3-8B Coucou Edition (`coucou-qwen3-8b-agent-v1`) — Step-by-Step Training, Export & Verification Runbook

This runbook lets you finish specializing `Qwen/Qwen3-8B` into **`coucou-qwen3-8b-agent-v1`**, export it to Ollama (`Q4_K_M`), benchmark it against the recorded `qwen3:8b` baseline, and verify live integration + rollback inside Coucou.

---

## Verified Local Setup & Saved Progress

Everything large stays on **`D:`** (`C:` must not receive caches, weights, or checkpoints):

| Component | Verified Location | Status |
|---|---|---|
| Isolated Python / CUDA venv | `<NEURAL_ROOT>\tooling\Scripts\python.exe` | Installed (`torch 2.9.1+cu128`, `transformers 4.57.6`, `peft 0.18.1`, `bitsandbytes 0.49.2`, `accelerate 1.12.0`) |
| Training Base Model | `<NEURAL_ROOT>\base-qwen3-8b` | `Qwen/Qwen3-8B` rev `b968826d9c46dd6066d109eabc6255188de91218` (all 5 shards SHA-256 verified, `16.38 GB`) |
| Saved Step-50 Checkpoint | `<NEURAL_ROOT>\runs\coucou-qwen3-sft-v1\checkpoint-50` | Steps `1–50` complete (`adapter_model.safetensors` `87.36 MB`, `loss=0.0723` at step 50) |
| Verified SFT & DPO Dataset | `windows\eval\neural\data\` + `results\dataset.json` | `460` train (`1,698` targets), `60` val (`196` targets), `60` test (`206` targets), `165` SimPO pairs |
| Baseline Benchmarks | `windows\eval\neural\results\baseline-qwen3-8b\scores.json` & `baseline-qwen3-8b-mission\scores.json` | Base `qwen3:8b`: **`45/60` (`75.0%`)** held-out `test`, **`7/8` (`87.5%`)** live Rust `mission` |
| Original Ollama Model | `qwen3:8b` (`500a1f067a9f`, `5.2 GB`) | Preserved untouched for rollback |

---

## Pre-Flight Checklist Before Starting Training

1. **Free GPU VRAM**: Close heavy GPU apps (browsers with many tabs/video, games, local AI inference, Docker/WSL GUI workloads). `nvidia-smi` should show **`> 5,200 MiB` free VRAM** (`6,141 MiB` total on RTX 4050).
2. **Keep Ollama service installed & reachable**, and let `--unload-ollama` evict resident GGUF weights before PyTorch loads.
3. **Verify `D:` free space**: Keep at least **`45 GB` free on `D:`** (especially before Step 3 CPU `bf16` merge, which creates a temporary `~16 GB` merged directory deleted afterward by `--cleanup-merged`).
4. **Stay plugged into AC power** with Windows Sleep/Hibernate disabled during multi-hour training.

---

## Step 0 — Open PowerShell & Configure Session Environment

Open a new **PowerShell (`pwsh`)** terminal and run this block first in that session so all HuggingFace, PyTorch, and temp caches stay strictly on `D:`:

```powershell
# Run from the Coucou repository root (or override $env:COUCOU_NEURAL_ROOT)
Set-Location (git rev-parse --show-toplevel)

$root = if ($env:COUCOU_NEURAL_ROOT) { $env:COUCOU_NEURAL_ROOT } else { Join-Path (Split-Path -Parent (Split-Path -Parent (git rev-parse --show-toplevel))) "Coucou Neural Core" }
$py   = "$root\tooling\Scripts\python.exe"

$env:HF_HOME                 = "$root\cache\hf"
$env:HF_HUB_CACHE            = "$root\cache\hf\hub"
$env:HUGGINGFACE_HUB_CACHE   = "$root\cache\hf\hub"
$env:TORCH_HOME              = "$root\cache\torch"
$env:TMP                     = "$root\cache\tmp"
$env:TEMP                    = "$root\cache\tmp"
$env:PYTORCH_CUDA_ALLOC_CONF = "expandable_segments:True"

# Quick preflight sanity check (ensures CUDA + free VRAM fit hybrid QLoRA)
& $py windows\eval\neural\train.py preflight --audit windows\eval\neural\results\hardware.json --unload-ollama
```

Confirm the output prints `"hybridFitsPhysicalVram": true` and `"hybridFitsCurrentFreeVram": true`.

---

## Step 1 — Run Hybrid QLoRA Supervised Fine-Tuning (SFT)

Choose **Option A** to continue from the already-saved step-50 weights (`~163` steps, **`~2.5–3 hours`**), or **Option B** for a clean 1.0-epoch run from step 0 (`213` steps, **`~3.5–4.5 hours`**).

### Option A — Continue From Saved `checkpoint-50` Weights (Recommended)

```powershell
$sftRun = "$root\runs\coucou-qwen3-sft-v2"
if (Test-Path $sftRun) { Remove-Item -Recurse -Force $sftRun }

& $py -u windows\eval\neural\train.py sft `
  --base "$root\base-qwen3-8b" `
  --adapter "$root\runs\coucou-qwen3-sft-v1\checkpoint-50" `
  --out $sftRun `
  --data "windows\eval\neural\data" `
  --validation "windows\eval\neural\results\dataset.json" `
  --audit "windows\eval\neural\results\hardware.json" `
  --max-steps 163 `
  --grad-accum 8 `
  --lr 1.35e-4 `
  --rank 8 `
  --alpha 16 `
  --unload-ollama
```

### Option B — Full Fresh `1.0` Epoch Run From Step 0

```powershell
$sftRun = "$root\runs\coucou-qwen3-sft-v1"
if (Test-Path $sftRun) { Remove-Item -Recurse -Force $sftRun }

& $py -u windows\eval\neural\train.py sft `
  --base "$root\base-qwen3-8b" `
  --out $sftRun `
  --data "windows\eval\neural\data" `
  --validation "windows\eval\neural\results\dataset.json" `
  --audit "windows\eval\neural\results\hardware.json" `
  --epochs 1.0 `
  --grad-accum 8 `
  --lr 1.5e-4 `
  --rank 8 `
  --alpha 16 `
  --unload-ollama
```

### Monitoring Progress From Another PowerShell Window

```powershell
$root = if ($env:COUCOU_NEURAL_ROOT) { $env:COUCOU_NEURAL_ROOT } else { Join-Path (Split-Path -Parent (Split-Path -Parent (git rev-parse --show-toplevel))) "Coucou Neural Core" }
$watchRun = "$root\runs\coucou-qwen3-sft-v2"  # or v1 for Option B
Get-Content "$watchRun\metrics.jsonl" -Last 10
nvidia-smi --query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.free,power.draw --format=csv,noheader
```

### Verify Step 1 Succeeded

When finished (`[DONE] stage=sft ...`), check the verification artifacts:

```powershell
Get-Content "$sftRun\optimization.json"
Get-Content "$sftRun\eval_curve.json"
```

Confirm:
- `optimizerSteps >= 1` and `changedTensors >= 1` (`adapterSha256` present)
- `after.eval_loss < before.eval_loss` (note: base unadapted `eval_loss` on the full validation split was measured at `3.1267`)

---

## Step 2 — Optional Stage-2 Preference Alignment (`dpo` / SimPO, `~15–20 mins`)

> **Recommended workflow:** You can skip Step 2 on your first pass, run **Steps 3 → 4** on `$sftRun` first to measure your exact post-SFT score, and then come back here if messaging ambiguity/safety, premature coding answers, or error recovery need extra sharpening (using the `165` contrastive preference pairs in `windows\eval\neural\data\preferences.jsonl`).

```powershell
$dpoRun = "$root\runs\coucou-qwen3-dpo-v1"
if (Test-Path $dpoRun) { Remove-Item -Recurse -Force $dpoRun }

& $py -u windows\eval\neural\train.py dpo `
  --base "$root\base-qwen3-8b" `
  --adapter "$sftRun\adapter" `
  --out $dpoRun `
  --data "windows\eval\neural\data" `
  --validation "windows\eval\neural\results\dataset.json" `
  --audit "windows\eval\neural\results\hardware.json" `
  --max-steps 165 `
  --grad-accum 8 `
  --unload-ollama

Get-Content "$dpoRun\optimization.json"
```

---

## Step 3 — Merge Adapter on CPU & Export `coucou-qwen3-8b-agent-v1` (`Q4_K_M`) to Ollama

1. Make sure the **Ollama service is running** (`ollama list` works and shows `qwen3:8b`).
2. Close heavy memory-using apps so **free RAM + Windows pagefile (`available + swap_free`) is at least `~18.1 GB`** before running the CPU `bf16` merge.
3. Choose which adapter run to export (`$sftRun` or `$dpoRun`):

```powershell
$finalRun  = $sftRun   # change to $dpoRun if you ran Step 2
$exportDir = "$root\exports\coucou-qwen3-8b-agent-v1"
if (Test-Path $exportDir) { Remove-Item -Recurse -Force $exportDir }

& $py -u windows\eval\neural\export.py `
  --base "$root\base-qwen3-8b" `
  --run $finalRun `
  --out $exportDir `
  --backend ollama `
  --model-name coucou-qwen3-8b-agent-v1 `
  --quantize q4_K_M `
  --cleanup-merged
```

### Verify Step 3 Export

```powershell
ollama list
Get-Content "$exportDir\export.json"
Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:11434/api/show" -Body '{"model":"coucou-qwen3-8b-agent-v1"}' -ContentType "application/json" | Select-Object capabilities, details
```

Confirm:
- **Both** `qwen3:8b` and `coucou-qwen3-8b-agent-v1` appear in `ollama list`.
- `capabilities` includes `"tools"` and `"completion"`.
- `--cleanup-merged` removed the temporary `16 GB` `merged\` folder while keeping `Modelfile`, `export.json`, and `model_metadata.json`.

---

## Step 4 — Benchmark Against Base `qwen3:8b` Baseline

### 4A. Held-Out Test Suite (`60` Scenarios — Baseline: `45/60` = `75.0%`)

```powershell
& $py -u windows\eval\neural\bench.py evaluate `
  --model coucou-qwen3-8b-agent-v1 `
  --split test `
  --ctx 8192 `
  --out "windows\eval\neural\results\finetuned-coucou-v1"
```

### 4B. Live Rust Agent Loop Regression Suite (`8` Missions — Baseline: `7/8` = `87.5%`)

> Uses Coucou's actual Rust planner/executor/verification harness (`run_cowork_loop` + `neural_fixture.rs`). If no prebuilt `coucou_lib-*.exe` test binary is found automatically, run `cargo test --offline --locked --manifest-path "windows\src-tauri\Cargo.toml" --lib --no-run` first or pass `--binary`.

```powershell
& $py -u windows\eval\neural\bench.py mission `
  --model coucou-qwen3-8b-agent-v1 `
  --ctx 8192 `
  --out "windows\eval\neural\results\finetuned-coucou-v1-mission"
```

### 4C. Compare Baseline vs. `coucou-qwen3-8b-agent-v1`

```powershell
& $py -c @'
import json, pathlib
for label, base_p, new_p in [
    ("HELD-OUT TEST (60)", r"windows\eval\neural\results\baseline-qwen3-8b\scores.json", r"windows\eval\neural\results\finetuned-coucou-v1\scores.json"),
    ("RUST MISSION (8)",   r"windows\eval\neural\results\baseline-qwen3-8b-mission\scores.json", r"windows\eval\neural\results\finetuned-coucou-v1-mission\scores.json"),
]:
    b = json.loads(pathlib.Path(base_p).read_text(encoding="utf-8"))["summary"]
    n = json.loads(pathlib.Path(new_p).read_text(encoding="utf-8"))["summary"]
    print("=== " + label + " ===")
    print("  Base qwen3:8b            :", f'{b["passed"]}/{b["total"]} ({b["passRate"]*100:.1f}%) avgTask={b.get("avgTaskSeconds")}s')
    print("  coucou-qwen3-8b-agent-v1 :", f'{n["passed"]}/{n["total"]} ({n["passRate"]*100:.1f}%) avgTask={n.get("avgTaskSeconds")}s')
    for k in sorted(b.get("byCategory", {})):
        bc, nc = b["byCategory"][k], n.get("byCategory", {}).get(k, {})
        print(f'    {k:26s}: {bc.get("passed")}/{bc.get("total")} -> {nc.get("passed")}/{nc.get("total")}')
'@
```

If you want to iterate with Stage-2 DPO after inspecting these results, run **Step 2**, then re-run **Step 3** (exporting to a fresh directory `$root\exports\coucou-qwen3-8b-agent-v1-dpo` or removing the previous `$exportDir`) and re-run **Step 4** into `windows\eval\neural\results\finetuned-coucou-v1-dpo`.

---

## Step 5 — Final Coucou App Verification & Automated Tests

### 5A. Automated Rust & Frontend Test Suites

```powershell
cargo test --offline --locked --manifest-path "windows\src-tauri\Cargo.toml" --lib voice:: -- --test-threads=1
npm --prefix windows test
```

### 5B. Live UI & Instant Rollback Check

1. Launch Coucou (`npm --prefix windows run tauri dev` or your built Windows app).
2. Open **Settings → OK Coucou**.
3. Verify the local model dropdown lists both **`coucou-qwen3-8b-agent-v1`** (badged **`Coucou Edition`**) and **`qwen3:8b`**.
4. Select `coucou-qwen3-8b-agent-v1` and test live commands (e.g., Scenario A YouTube search & playback, Scenario B WhatsApp contact confirmation follow-up, local workspace read/edit).
5. Verify one-click rollback (**"Roll back to `qwen3:8b`"** / **"Use Coucou Edition"**) switches cleanly without affecting existing features.

---

## Step 6 — Optional Cleanup After Full Verification (Reclaim Space on `D:`)

Only **after** `coucou-qwen3-8b-agent-v1` passes **Steps 4 and 5**, you may reclaim temporary training artifacts on `D:` while keeping the final exported Ollama model and `$root\base-qwen3-8b` (or adapter) as needed:

```powershell
# Safe cleanup of pilot runs and intermediate optimizer checkpoints (~2 GB+ reclaimed)
Remove-Item -Recurse -Force "$root\runs\pilot-v1", "$root\runs\pilot-v2" -ErrorAction SilentlyContinue
Get-ChildItem "$root\runs\coucou-qwen3-sft-*" -Directory | ForEach-Object {
    Get-ChildItem $_.FullName -Filter "checkpoint-*" -Directory | Remove-Item -Recurse -Force
}
```
