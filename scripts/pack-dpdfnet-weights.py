#!/usr/bin/env python3
"""
Convert fast-dpdfnet's quantized ONNX model (`dpdfnet_baseline_bt_t10_qint8.onnx`)
into a verified, zlib-compressed binary weight pack (`DPDF0001`) for CompressO's
pure-Rust CPU inference engine.

Usage:
  python3 scripts/pack-dpdfnet-weights.py \
    --input /path/to/dpdfnet_baseline_bt_t10_qint8.onnx \
    --output gpui-app/dpdfnet/src/dpdfnet_baseline_qint8.dpdf
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import struct
import zlib
from pathlib import Path

import numpy as np
import onnx
from onnx import numpy_helper

MAGIC = b"DPDF0001"
DTYPE_F32 = 0
DTYPE_I8 = 1


def _pack_tensor(name: str, arr: np.ndarray) -> bytes:
    if arr.dtype == np.float32:
        dtype = DTYPE_F32
        arr_le = np.ascontiguousarray(arr, dtype="<f4")
    elif arr.dtype == np.int8:
        dtype = DTYPE_I8
        arr_le = np.ascontiguousarray(arr, dtype="i1")
    else:
        raise ValueError(f"Unsupported dtype {arr.dtype} for tensor {name}")

    raw = arr_le.tobytes()
    name_bytes = name.encode("utf-8")
    header = bytearray()
    header += struct.pack("<H", len(name_bytes))
    header += name_bytes
    header += struct.pack("<BB", dtype, arr.ndim)
    for dim in arr.shape:
        header += struct.pack("<I", dim)
    header += struct.pack("<I", len(raw))
    return bytes(header) + raw


def pack_weights(onnx_path: Path, out_path: Path) -> None:
    model = onnx.load(str(onnx_path))
    meta = {p.key: p.value for p in model.metadata_props}
    if meta.get("fast_dpdfnet_format") != "seq_bt_v1":
        raise ValueError(f"Unexpected fast_dpdfnet_format: {meta.get('fast_dpdfnet_format')}")

    inits = {init.name: numpy_helper.to_array(init) for init in model.graph.initializer}

    tensors: list[tuple[str, np.ndarray]] = []

    erb_fb = np.frombuffer(base64.b64decode(meta["erb_fb_f32_b64"]), dtype="<f4").reshape(161, 32).copy()
    erb_norm_init = np.array([float(x) for x in meta["erb_norm_init"].split(",")], dtype=np.float32)
    spec_norm_init = np.array([float(x) for x in meta["spec_norm_init"].split(",")], dtype=np.float32)
    assert erb_norm_init.shape == (32,)
    assert spec_norm_init.shape == (96,)

    tensors.append(("erb_fb", erb_fb))
    tensors.append(("erb_inv_fb", inits["erb_inv_fb"].astype(np.float32)))
    tensors.append(("erb_norm_init", erb_norm_init))
    tensors.append(("spec_norm_init", spec_norm_init))

    # Strip the 8-lane AVX2 zero-padding on df_convp1/2 (rows/cols 5..8 and 13..16)
    wp1_padded = inits["df_convp1.weight"].astype(np.float32)
    wp2_padded = inits["df_convp2.weight"].astype(np.float32)
    bp2_padded = inits["df_convp2.bias"].astype(np.float32)
    assert wp1_padded.shape == (16, 32, 5, 1)
    assert np.all(wp1_padded[5:8] == 0) and np.all(wp1_padded[13:16] == 0)
    assert np.all(wp2_padded[10:] == 0) and np.all(wp2_padded[:, 5:8] == 0) and np.all(wp2_padded[:, 13:16] == 0)
    assert np.all(bp2_padded[10:] == 0)

    wp1 = np.concatenate([wp1_padded[0:5], wp1_padded[8:13]], axis=0)  # (10, 32, 5, 1)
    wp2 = np.concatenate([wp2_padded[:10, 0:5], wp2_padded[:10, 8:13]], axis=1)  # (10, 10, 1, 1)
    bp2 = bp2_padded[:10]  # (10,)
    tensors.append(("df_convp1.weight", wp1))
    tensors.append(("df_convp2.weight", wp2))
    tensors.append(("df_convp2.bias", bp2))

    # All remaining float32 initializers
    skip_exact = {"erb_inv_fb", "df_convp1.weight", "df_convp2.weight", "df_convp2.bias"}
    for name, arr in inits.items():
        if name in skip_exact:
            continue
        if name.endswith(".zero_point"):
            assert np.all(arr == 0), f"Non-zero zero_point in {name}"
            continue
        if name.endswith(".mm_T_quantized"):
            tensors.append((name, arr.astype(np.int8)))
        elif name.endswith(".mm_T_scale"):
            tensors.append((name, arr.astype(np.float32)))
        else:
            tensors.append((name, arr.astype(np.float32)))

    payload = bytearray(struct.pack("<I", len(tensors)))
    for name, arr in tensors:
        payload += _pack_tensor(name, arr)

    payload_bytes = bytes(payload)
    digest = hashlib.sha256(payload_bytes).digest()
    compressed = zlib.compress(payload_bytes, level=9)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    blob = MAGIC + struct.pack("<I", len(payload_bytes)) + digest + compressed
    out_path.write_bytes(blob)

    print(
        f"Packed {len(tensors)} tensors: {len(payload_bytes)} B raw -> {len(blob)} B compressed "
        f"({len(blob)/1048576:.2f} MiB), sha256={digest.hex()}"
    )


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    pack_weights(args.input, args.output)


if __name__ == "__main__":
    main()
