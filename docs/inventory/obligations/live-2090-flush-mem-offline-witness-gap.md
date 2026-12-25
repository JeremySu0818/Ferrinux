# Memory offline sweep witness

The original LIFO corpus could skip sheafless caches undetected. The paired
`fl-sheafless-control` and `fl-sheafless-offline` cases use SLAB_NOLEAKTRACE
and free allocation zero after 60 allocations. Shrink promotes the fuller
partial from second to first. Skipping the cache now fails the [comparison](../../evidence/repair/README.md).
Runtime hotplug and worker execution remain open.
