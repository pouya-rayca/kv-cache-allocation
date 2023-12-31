"""Translate a per-device byte allowance to a local KV page budget."""

import argparse
import json
from dataclasses import asdict, dataclass


@dataclass(frozen=True)
class Layout:
    local_layers: int
    local_kv_heads: int
    head_dim: int
    dtype_bits: int
    width: int
    alignment_bytes: int = 256
    page_metadata_bytes: int = 0

    def aligned(self, n: int) -> int:
        a = self.alignment_bytes
        return (n + a - 1) // a * a

    def estimate(self, total_bytes: int, other_bytes: int):
        positive = [
            self.local_layers,
            self.local_kv_heads,
            self.head_dim,
            self.width,
            self.alignment_bytes,
            total_bytes,
        ]
        if (
            min(positive) <= 0
            or min(self.page_metadata_bytes, other_bytes) < 0
            or not other_bytes < total_bytes
        ):
            raise ValueError("invalid shape or device budget")
        if self.dtype_bits not in (4, 8, 16, 32):
            raise ValueError("dtype must be 4, 8, 16 or 32 bits")
        buffer_bits = self.local_kv_heads * self.head_dim * self.width * self.dtype_bits
        # K and V are independently aligned once per layer per page.
        single = (buffer_bits + 7) // 8
        kv = 2 * self.local_layers * self.aligned(single)
        physical = self.aligned(kv + self.page_metadata_bytes)
        usable = total_bytes - other_bytes
        pages, remainder = divmod(usable, physical)
        if pages == 0:
            raise ValueError("insufficient space for one page")
        return {
            "layout": asdict(self),
            "available_bytes": usable,
            "physical_page_bytes": physical,
            "alignment_and_metadata_bytes": physical - 2 * self.local_layers * single,
            "pages": pages,
            "token_slots": pages * self.width,
            "stranded_bytes": remainder,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in (
        "local-layers",
        "local-kv-heads",
        "head-dim",
        "dtype-bits",
        "width",
        "total-bytes",
        "other-bytes",
    ):
        parser.add_argument("--" + name, required=True, type=int)
    parser.add_argument("--alignment-bytes", type=int, default=256)
    parser.add_argument("--page-metadata-bytes", type=int, default=0)
    args = vars(parser.parse_args())
    total = args.pop("total_bytes")
    other = args.pop("other_bytes")
    try:
        print(json.dumps(Layout(**args).estimate(total, other), indent=2))
    except ValueError as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
