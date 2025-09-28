"""Streaming attention and calibration of isolated page replacement errors."""

from collections.abc import Iterable
from dataclasses import dataclass

import numpy as np

from .codec import Mode, unpack


@dataclass(frozen=True)
class Summary:
    """Per query, retain a log partition and the normalized value vector."""

    log_mass: np.ndarray
    output: np.ndarray

    def merge(self, other):
        total = np.logaddexp(self.log_mass, other.log_mass)
        left = np.exp(self.log_mass - total)
        right = np.exp(other.log_mass - total)
        return Summary(total, left * self.output + right * other.output)


def attend(queries, keys, values):
    """Attend to all supplied tokens. Queries follow the complete prefix."""
    q, k, v = [np.asarray(x, dtype=float) for x in (queries, keys, values)]
    if (
        q.ndim != 2
        or k.ndim != 2
        or k.shape != v.shape
        or not k.size
        or not len(q)
        or q.shape[1] != k.shape[1]
    ):
        raise ValueError("incompatible attention dimensions")
    if any(not np.isfinite(x).all() for x in (q, k, v)):
        raise ValueError("nonfinite vectors")
    with np.errstate(over="raise", invalid="raise"):
        logits = q @ k.T / np.sqrt(k.shape[1])
        peak = logits.max(axis=1, keepdims=True)
        weights = np.exp(logits - peak)
        mass = weights.sum(axis=1, keepdims=True)
        return Summary(peak + np.log(mass), (weights / mass) @ v)


def _join(a, b):
    if a is None:
        return b
    if b is None:
        return a
    return a.merge(b)


def decode_attention(queries, pages: Iterable[bytes]):
    """Stream encoded blocks without materializing a dense prefix attention matrix."""
    summary = None
    for page in pages:
        _, k, v = unpack(page)
        summary = _join(summary, attend(queries, k, v))
    if summary is None:
        raise ValueError("at least one page required")
    return summary.output


def _exclusions(summaries):
    """Build attention over all *other* blocks with no near-equal subtraction."""
    result = []
    left = right = None
    for block in summaries:
        result.append(left)
        left = _join(left, block)
    for i in reversed(range(len(summaries))):
        result[i] = _join(result[i], right)
        right = _join(summaries[i], right)
    return result, left.output


@dataclass(frozen=True)
class Choice:
    mode: Mode
    size: int
    penalty: float


def partition(keys, values, page_size):
    if type(page_size) is not int or page_size < 1:
        raise ValueError("page_size must be a positive integer")
    if len(keys) != len(values) or not len(keys):
        raise ValueError("nonempty aligned keys and values required")
    return [
        (keys[i : i + page_size], values[i : i + page_size])
        for i in range(0, len(keys), page_size)
    ]


def calibrate(queries, blocks, modes):
    """Measure each page's exact isolated effect on calibration output MSE."""
    modes = tuple(sorted(set(modes)))
    if not modes or not blocks:
        raise ValueError("modes and blocks must be nonempty")
    others, baseline = _exclusions([attend(queries, *b) for b in blocks])
    costs = []
    for block, complement in zip(blocks, others, strict=True):
        options = []
        for mode in modes:
            encoded = mode.pack(*block)
            _, k, v = unpack(encoded)
            trial = _join(complement, attend(queries, k, v))
            loss = float(np.mean((trial.output - baseline) ** 2))
            options.append(Choice(mode, len(encoded), loss))
        costs.append(tuple(options))
    return costs


def encode(blocks, modes):
    return [mode.pack(*block) for block, mode in zip(blocks, modes, strict=True)]
