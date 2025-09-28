"""Known bit patterns, independent dense attention and bounded search checks."""

import itertools
import struct

import numpy as np
import pytest

from precision.allocation import enumerate_plans, frontier
from precision.attention import Choice, attend, calibrate, decode_attention, partition
from precision.codec import BITS, Mode, unpack
from precision.study import MODES, paired_summary, tiny_oracle, trial


@pytest.mark.parametrize("kb,vb", list(itertools.product(BITS, BITS)))
def test_roundtrip(kb, vb):
    key = np.arange(-7.0, 8.0).reshape(3, 5)
    key[:, 2] = 0
    value = key[::-1].copy()
    value[0] = 0
    m = Mode(kb, vb)
    raw = m.pack(key, value)
    n = 12 + sum(
        (15 * b + 7) // 8 + (0 if b == 16 else 4 * s) for b, s in ((kb, 5), (vb, 3))
    )
    assert len(raw) == n
    mode, k, v = unpack(raw)
    assert mode == m
    for b, x, y, axis in [(kb, key, k, 0), (vb, value, v, 1)]:
        if b == 16:
            np.testing.assert_array_equal(x, y)
        else:
            bound = np.abs(x).max(axis=axis, keepdims=True) / (2 * ((1 << (b - 1)) - 1))
            assert np.all(np.abs(x - y) <= bound + 1e-6)


def test_two_bit_layout():
    # Key scales = [1,1,1], value scale = [1]. Codes 0,1,2 in little-endian lanes.
    x = np.array([[-1.0, 0.0, 1.0]])
    page = Mode(2, 2).pack(x, x)
    assert page == struct.pack("<IIBBxxfffBfB", 1, 3, 2, 2, 1.0, 1.0, 1.0, 36, 1.0, 36)


def test_malformed_page():
    x = np.ones((1, 1))
    raw = Mode(2, 2).pack(x, x)
    for malformed in [
        b"",
        raw[:-1],
        raw + b"x",
        raw[:-1] + bytes([3]),
        raw[:-1] + bytes([128]),
        raw[:12] + bytes(4) + raw[16:],
    ]:
        with pytest.raises(ValueError):
            unpack(malformed)
    with pytest.raises(ValueError):
        Mode(8, 16).pack(x, np.array([[1e6]]))


def dense(q, k, v):
    """Independent full-matrix reference, normalized query by query."""
    out = []
    for query in q:
        s = k @ query / np.sqrt(k.shape[1])
        out.append(np.average(v, axis=0, weights=np.exp(s - np.max(s))))
    return np.array(out)


@pytest.mark.parametrize("size", [1, 6, 19, 32])
def test_one_block_at_a_time(size):
    rng = np.random.default_rng(42)
    q = rng.normal(size=(5, 7))
    k = rng.normal(size=(19, 7))
    v = rng.normal(size=(19, 7))
    blocks = partition(k, v, size)
    reference = dense(q, k, v)
    costs = calibrate(q, blocks, [Mode(4, 8)])
    blobs = []
    for i, (block, row) in enumerate(zip(blocks, costs, strict=True)):
        blobs.append(row[0].mode.pack(*block))
        _, k1, v1 = unpack(blobs[-1])
        kt, vt = k.copy(), v.copy()
        kt[i * size : (i + 1) * size] = k1
        vt[i * size : (i + 1) * size] = v1
        expected = np.mean((dense(q, kt, vt) - reference) ** 2)
        assert row[0].penalty == pytest.approx(expected, abs=1e-13)
    rebuilt = np.concatenate([np.stack(unpack(b)[1:]) for b in blobs], axis=1)
    np.testing.assert_allclose(
        decode_attention(q, blobs), dense(q, *rebuilt), atol=1e-12
    )


def test_extreme_logits():
    q = np.array([[1000.0], [-1000.0]])
    k = np.array([[-100.0], [100.0]])
    v = np.array([[3.0], [9.0]])
    np.testing.assert_allclose(attend(q, k, v).output, [[9.0], [3.0]])
    costs = calibrate(q, partition(k, v, 1), MODES)
    assert all(c.penalty < 1e-10 for row in costs for c in row)


def test_enumerated_objective():
    rng = np.random.default_rng(709)
    for _ in range(50):
        menu = [
            tuple(
                Choice(m, int(rng.integers(1, 8)), float(rng.integers(0, 8)))
                for m in MODES[:3]
            )
            for _ in range(4)
        ]
        cap = sum(min(c.size for c in row) for row in menu) + 6
        curve = frontier(menu, cap)
        feasible = list(enumerate_plans(menu, cap))
        assert curve[-1] == min(feasible, key=lambda p: (p.penalty, p.nbytes, p.modes))
        for a, b in itertools.pairwise(curve):
            assert a.nbytes < b.nbytes and a.penalty > b.penalty
        for plan in feasible:
            assert any(
                p.nbytes <= plan.nbytes and p.penalty <= plan.penalty for p in curve
            )


def test_cannot_afford():
    row = tuple(Choice(m, 100, 1.0) for m in MODES)
    with pytest.raises(ValueError, match="minimum"):
        frontier([row], 99)
    with pytest.raises(ValueError, match="limit"):
        list(enumerate_plans([row] * 9, 1000))


def test_joint_counterexample():
    result = tiny_oracle(22)
    assert result["feasible_plans"] == 235
    assert result["joint_regret"] > 0.0002


def test_seeds_are_paired():
    row = trial(2, 37, 8, 7, 5)
    assert row["mixed_bytes"] <= row["uniform_bytes"]
    stats = paired_summary([row, row], 42, 30)
    for regime in stats.values():
        for metric in regime.values():
            assert metric["paired_interval"] == pytest.approx([metric["delta"]] * 2)
