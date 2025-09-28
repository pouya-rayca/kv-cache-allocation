"""Self-describing binary pages with independently chosen key and value precision."""

import struct
from dataclasses import dataclass

import numpy as np

_HEADER = struct.Struct("<IIBBxx")
BITS = (2, 4, 8, 16)


def _encode(matrix, bits, axis):
    if bits == 16:
        if np.max(np.abs(matrix)) > np.finfo(np.float16).max:
            raise ValueError("outside float16 range")
        return matrix.astype("<f2").tobytes()
    # Reserve one code so the two endpoints have equal magnitudes.
    qmax = (1 << (bits - 1)) - 1
    scale = np.max(np.abs(matrix), axis=axis, keepdims=True) / qmax
    scale = np.where(scale == 0, 1, scale).astype("<f4")
    if not np.all(np.isfinite(scale)) or np.any(scale <= 0):
        raise ValueError("scale outside positive float32 range")
    quantized = np.clip(np.rint(matrix / scale), -qmax, qmax)
    codes = (quantized + qmax).astype(np.uint8).ravel()
    per_byte = 8 // bits
    if len(codes) % per_byte:
        codes = np.pad(codes, (0, -len(codes) % per_byte))
    offsets = np.arange(per_byte, dtype=np.uint8) * bits
    packed = np.bitwise_or.reduce(codes.reshape(-1, per_byte) << offsets, axis=1)
    return scale.tobytes() + packed.tobytes()


def _size(rows, width, bits, axis):
    if bits == 16:
        return rows * width * 2
    return (rows * width * bits + 7) // 8 + 4 * (width if axis == 0 else rows)


def _decode(raw, rows, width, bits, axis):
    if bits == 16:
        x = np.frombuffer(raw, dtype="<f2").reshape(rows, width)
        if not np.isfinite(x).all():
            raise ValueError("nonfinite float16 page")
        return x.astype(float)
    n = width if axis == 0 else rows
    scale = np.frombuffer(raw, dtype="<f4", count=n).astype(float)
    if not np.isfinite(scale).all() or np.any(scale <= 0):
        raise ValueError("invalid scales")
    packed = np.frombuffer(raw, dtype=np.uint8, offset=4 * n)
    mask = (1 << bits) - 1
    shifts = np.arange(0, 8, bits, dtype=np.uint8)
    codes = ((packed[:, None] >> shifts) & mask).ravel()
    count = rows * width
    if np.any(codes[count:]) or np.any(codes[:count] == mask):
        raise ValueError("noncanonical code or padding")
    signed = codes[:count].reshape(rows, width).astype(float) - (mask // 2)
    return signed * (scale if axis == 0 else scale[:, None])


@dataclass(frozen=True, order=True)
class Mode:
    """Bits allocated to one key component and one value component."""

    key: int
    value: int

    def __post_init__(self):
        if any(type(x) is not int or x not in BITS for x in (self.key, self.value)):
            raise ValueError(f"bit widths must be chosen from {BITS}")

    def pack(self, keys, values):
        k, v = (np.asarray(x, dtype=float) for x in (keys, values))
        if k.ndim != 2 or k.shape != v.shape or not k.size:
            raise ValueError("expected matching, nonempty [token, channel] matrices")
        if not np.isfinite(k).all() or not np.isfinite(v).all():
            raise ValueError("nonfinite input")
        return (
            _HEADER.pack(*k.shape, self.key, self.value)
            + _encode(k, self.key, axis=0)
            + _encode(v, self.value, axis=1)
        )


def unpack(blob):
    """Return mode and float64 reconstructions, rejecting truncated or invalid pages."""
    if len(blob) < _HEADER.size:
        raise ValueError("truncated header")
    rows, width, kb, vb = _HEADER.unpack_from(blob)
    mode = Mode(kb, vb)
    if not rows or not width or blob[10:12] != bytes(2):
        raise ValueError("bad shape or reserved bytes")
    cut = _HEADER.size + _size(rows, width, kb, 0)
    if len(blob) != cut + _size(rows, width, vb, 1):
        raise ValueError("page length disagrees with header")
    raw = memoryview(blob)
    keys = _decode(raw[_HEADER.size : cut], rows, width, kb, 0)
    values = _decode(raw[cut:], rows, width, vb, 1)
    return mode, keys, values
