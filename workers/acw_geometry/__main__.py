"""`python -I -m acw_geometry`: run the worker on standard input and output."""

import sys

from acw_geometry.server import main

sys.exit(main())
