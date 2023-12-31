# Converting bytes into pages

Start with a per-device budget after accounting for model weights, runtime buffers and a safety allowance. Use the actual number of layers and KV heads resident on that device. Under grouped-query attention the number of query heads may exceed the number of KV heads.

```sh
python analysis/memory.py --local-layers 32 --local-kv-heads 8 \
  --head-dim 128 --dtype-bits 16 --width 16 \
  --total-bytes 1073741824 --other-bytes 0
```

This example treats the entire 1 GiB as available KV memory. Each K or V buffer has 16 × 8 × 128 elements at two bytes each. Two buffers per layer and 32 layers require 2 MiB per physical page. A 1 GiB allocation therefore holds 512 pages or 8,192 reserved token positions before accounting for partial final pages.

The calculator rounds bit-packed K and V buffers to whole bytes, aligns each buffer separately, adds page metadata and rounds the final page size again. Pass `--page-metadata-bytes` for measured overhead. Scale tensors, allocator fragmentation and replicated heads must be reflected in the supplied layout or overhead.

Use the returned page count with `--pages` and the same token width with `--width`. When varying width, recompute page count from the same byte allowance. Holding the page count constant while doubling width also increases the modeled memory budget.
