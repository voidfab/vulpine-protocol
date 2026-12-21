"""Regenerate the request bodies of the third-party decision.v1 conformance set
(README.md beside this file). Run from the repo root:
python3 benchmarks/fixtures/decision.v1/third-party/make_requests.py

- front-door.request.json: tools/verbs/questions_check.request_of over
  benchmarks/verbs/questions-v2.json for one state, only the front door
  (is_command, complete) and the cascade root (family), in the builder's key
  order (the order every receipt asked in), model `local` as the pack says.
- golden-*.request.json: the typesafe-ai golden request with its `model`
  swapped (`local`, the served name, a name the server does not serve), key
  order kept.
- wide-25.request.json: one choice of 25 options, one past Tev1's cap.
"""

import json
import os
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
OUT = REPO / "benchmarks/fixtures/decision.v1/third-party"


def write(name: str, body: dict, out_dir: Path = OUT) -> Path:
    if not name or Path(name).name != name or name in (".", "..") or "/" in name or "\\" in name:
        raise ValueError(f"unsafe output filename: {name!r}")
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / name
    payload = json.dumps(body, indent=1) + "\n"
    fd, tmp_name = tempfile.mkstemp(dir=out_dir, prefix=f".{name}.", suffix=".tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(payload)
        os.replace(tmp_name, target)
    except BaseException:
        os.unlink(tmp_name)
        raise
    return target


def main() -> None:
    tools_verbs = str(REPO / "tools/verbs")
    if tools_verbs not in sys.path:
        sys.path.insert(0, tools_verbs)
    import questions_check as qc  # noqa: PLC0415

    with open(REPO / "benchmarks/verbs/questions-v2.json", encoding="utf-8") as fh:
        pack = json.load(fh)
    state = qc.state_of({"utterance": "turn the office light off"})
    write(
        "front-door.request.json",
        qc.request_of(pack, {"utterance": state["utterance"]}, state=state, only=["is_command", "complete", "family"]),
    )

    with open(REPO / "benchmarks/fixtures/decision.v1/golden/systemone-request.json", encoding="utf-8") as fh:
        golden = json.load(fh)
    for name, model in [("golden-local", "local"), ("golden-tev1-named", "tev1:0.8b"), ("golden-misnamed", "other-model")]:
        write(f"{name}.request.json", {**golden, "model": model})

    options = {f"option_{i:02d}": f"Option number {i}" for i in range(1, 26)}
    write(
        "wide-25.request.json",
        {
            "model": "local",
            "state": "A synthetic state for the option cap.",
            "questions": {"pick": {"type": "choice", "instructions": "Which option fits?", "criteria": options}},
        },
    )


if __name__ == "__main__":
    main()
