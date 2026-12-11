# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# logging: a root level, named loggers in a hierarchy with their own
# levels, a format, extra context, and a lazy %-style message.

import logging
import sys

logging.basicConfig(stream=sys.stdout, level=logging.WARNING, format="%(levelname)s %(name)s: %(message)s")
logging.info("not shown")
logging.warning("disk low: %d GB free", 12)
orders = logging.getLogger("orders")
orders.setLevel(logging.DEBUG)
orders.debug("order %s placed, total %.2f", 42, 9.5)
db = logging.getLogger("orders.db")
db.setLevel(logging.ERROR)
db.warning("not shown")
db.error("connection lost")
print(orders.isEnabledFor(logging.DEBUG), logging.getLogger("shipping").isEnabledFor(logging.INFO))
try:
    1 / 0
except ZeroDivisionError:
    orders.error("could not split the bill")
