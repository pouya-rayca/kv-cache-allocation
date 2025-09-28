"""Pareto dynamic programming and a small exhaustive cross-check."""

import functools
import itertools
import math
import operator
from dataclasses import dataclass

import numpy as np

from .attention import Choice, attend, decode_attention, encode
from .codec import Mode


@dataclass(frozen=True)
class Schedule:
    modes: tuple[Mode, ...]
    nbytes: int
    penalty: float


def _check(menu, budget):
    if type(budget) is not int or budget <= 0 or not menu:
        raise ValueError("positive byte budget and pages required")
    minimum = 0
    for row in menu:
        if not row:
            raise ValueError("no feasible mode for page")
        if len({c.mode for c in row}) != len(row):
            raise ValueError("duplicate page mode")
        for c in row:
            if type(c.size) is not int or c.size < 1:
                raise ValueError("nonpositive or fractional page size")
            if not math.isfinite(c.penalty) or c.penalty < 0:
                raise ValueError("invalid calibration penalty")
        minimum += min(c.size for c in row)
    if minimum > budget:
        raise ValueError(f"budget below minimum encoded size of {minimum} bytes")


def frontier(menu: list[tuple[Choice, ...]], budget: int) -> list[Schedule]:
    """Return all undominated additive solutions through the given budget.

    At equal size, minimize error then prefer lexicographically smaller modes.
    At equal error, prefer fewer bytes. The last solution is the optimum.
    """
    _check(menu, budget)
    remaining = sum(min(c.size for c in row) for row in menu)
    active = [Schedule((), 0, 0.0)]
    for row in menu:
        remaining -= min(c.size for c in row)
        layer = {}
        for plan in active:
            for option in row:
                used = plan.nbytes + option.size
                if used + remaining > budget:
                    continue
                candidate = (plan.penalty + option.penalty, plan.modes + (option.mode,))
                if used not in layer or candidate < layer[used]:
                    layer[used] = candidate
        active = []
        for used, (loss, modes) in sorted(layer.items()):
            if not active or loss < active[-1].penalty:
                active.append(Schedule(modes, used, loss))
    return active


def enumerate_plans(menu, budget, limit=50000):
    """Enumerate feasible schedules only when the full Cartesian space is small."""
    _check(menu, budget)
    if math.prod(len(row) for row in menu) > limit:
        raise ValueError("exhaustive search limit exceeded")
    for group in itertools.product(*menu):
        used = sum(c.size for c in group)
        if used <= budget:
            yield Schedule(
                tuple(c.mode for c in group),
                used,
                functools.reduce(operator.add, (c.penalty for c in group), 0.0),
            )


def exact_comparison(queries, blocks, menu, budget):
    """Separate optimization error from the cost of the additive approximation.

    Both optima here use calibration queries. Independent evaluation is performed
    by the main study, where the full search would be computationally infeasible.
    """
    k, v = (np.concatenate(columns) for columns in zip(*blocks, strict=True))
    reference = attend(queries, k, v).output
    dynamic = frontier(menu, budget)[-1]
    direct = actual = None
    count = 0
    for plan in enumerate_plans(menu, budget):
        pages = encode(blocks, plan.modes)
        if sum(map(len, pages)) != plan.nbytes:
            raise ValueError("calibrated sizes do not match page lengths")
        estimate = decode_attention(queries, pages)
        mse = float(np.mean((estimate - reference) ** 2))
        criterion = (plan.penalty, plan.nbytes, plan.modes)
        score = (mse, plan.nbytes, plan.modes)
        if direct is None or criterion < direct:
            direct = criterion
        if actual is None or score < actual:
            actual = score
        if plan == dynamic:
            selected_loss = mse
        count += 1
    if direct != (dynamic.penalty, dynamic.nbytes, dynamic.modes):
        raise AssertionError("frontier and enumeration disagree")
    return {
        "feasible_plans": count,
        "additive_optimum": dynamic.penalty,
        "selected_mse": selected_loss,
        "joint_optimum_mse": actual[0],
        "joint_regret": selected_loss - actual[0],
        "same_assignment": actual[2] == dynamic.modes,
    }
