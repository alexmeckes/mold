"""Lazy visual review exports; avoids importing numpy or Pillow eagerly."""

__all__ = ["review_preview", "review_views"]


def __getattr__(name):
    if name in ("review_preview", "review_views"):
        from mold._legacy import mesh_visual_review

        return getattr(mesh_visual_review, name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


def __dir__():
    return sorted(set(globals()) | set(__all__))
