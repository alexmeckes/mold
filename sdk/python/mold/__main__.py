"""CLI entry point for ``python -m mold`` and ``mold-sdk``."""
from ._legacy.mesh_solid_cli import main


if __name__ == "__main__":
    raise SystemExit(main())
