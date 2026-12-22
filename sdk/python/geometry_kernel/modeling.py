"""Compatibility alias for :mod:`mold.modeling`."""
import sys
import mold.modeling as _impl

sys.modules[__name__] = _impl
