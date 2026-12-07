"""PyInstaller entry point (absolute import, so the package's relative imports work)."""

import multiprocessing
import sys

from sarphat.__main__ import main

if __name__ == "__main__":
    multiprocessing.freeze_support()
    sys.exit(main())
