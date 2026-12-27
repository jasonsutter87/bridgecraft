#!/usr/bin/env python3
"""Makes the two model files that BridgeCraft uses from Google's SigLIP 2 at full size.
  sight/model.py FOLDER     needs 2 GB of room, and: pip install onnx==1.24.0 onnxruntime==1.32.0
Nobody needs it to build BridgeCraft. It is here so that anyone can make the same files and compare.

The numbers are rounded to 8 bits, which makes the files four times smaller and the work faster. In each
half one layer has a few numbers that are far larger than all others, and rounding spoils it. Ready-made
files round it as well, and then photos come out only 0.80 alike with the full model. Without rounding
that one layer, it is 0.99.

Only 7 of the 8 bits are used. Older Intel processors, such as those of most Intel Macs, add up these numbers in
a way that overflows with 8."""
import hashlib, pathlib, sys, urllib.request

FROM = "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad/"
WORDS = ("tokenizer.model", "61a7b147390c64585d6c3543dd6fc636906c9af3865a5548f27f31aee1d4c8e2")
# What it is made from, what it becomes, what is rounded, and the layer that isn't.
HALVES = [
    ("onnx/vision_model.onnx", "c0573e3f4140c3a7c4e9cc5912bd6b26a033b46a6a8e8af26cbea262b163bcad",
     "photos.onnx", "25075fd4b3a1fc318ed49b202de9d64d79661b800be433265786e992a568a24e", ["MatMul"], "/vision_model/encoder/layers.5/mlp/fc2/MatMul"),
    ("onnx/text_model.onnx", "baf12d941beabafafb14f7b4adb38dc15be18681b964a84410ec53d9d65e6293",
     "texts.onnx", "b543112f854682bfcb636f727bda79c8dab5332b03c8c01d1e86a9315c89d071", ["MatMul", "Gather"], "/text_model/encoder/layers.0/mlp/fc2/MatMul"),
]


def sha256(file):
    with open(file, "rb") as f: return hashlib.file_digest(f, "sha256").hexdigest()


def right(file, want):
    if (is_ := sha256(file)) != want: sys.exit(f"{file.name} isn't the right file: its SHA-256 is {is_}")
    print(f"ok: {file.name}", flush=True)


def fetch(name, want, folder):
    file = folder / pathlib.Path(name).name
    if not file.exists(): urllib.request.urlretrieve(FROM + name, file)
    right(file, want)
    return file


def main(folder):
    from onnxruntime.quantization import QuantType, quantize_dynamic
    folder.mkdir(exist_ok=True)
    fetch(*WORDS, folder)
    for name, was, small, becomes, kinds, layer in HALVES:
        full = fetch(name, was, folder)
        quantize_dynamic(full, folder / small, per_channel=True, reduce_range=True, weight_type=QuantType.QInt8, op_types_to_quantize=kinds, nodes_to_exclude=[layer])
        right(folder / small, becomes)


if len(sys.argv) != 2: sys.exit("usage: model.py FOLDER")
main(pathlib.Path(sys.argv[1]))
