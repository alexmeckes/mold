"""Compatibility alias for :mod:`mold.mcp_client`."""
import sys
import mold.mcp_client as _impl

sys.modules[__name__] = _impl
